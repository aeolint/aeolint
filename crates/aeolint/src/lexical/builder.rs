//! 全量建索引：扫目录 → 抽字段 → 按语言路由到对应字段 → 写盘。
//!
//! 每次运行都重建，不做增量。理由很直接：这套工具的价值在于「当前这批文档
//! 在当前这批 query 下长什么样」，增量索引会让人分不清结果反映的是哪一次快照。

use std::path::Path;

use anyhow::{Context, Result};
use tantivy::schema::Schema;
use tantivy::{Index, IndexWriter, TantivyDocument};

use super::config::{normalize_lang, LexicalConfig};


use super::extract;
use super::schema::{build_schema, LexicalSchema};
use super::tokenizers::register_tokenizers;

/// 一篇待索引的文档。
pub struct SourceDoc {
    /// 主键：这一页的 URL。
    pub url: String,
    /// 语言码，决定 tokenizer。
    pub lang: String,
    pub title: String,
    pub h1: String,
    pub h2: String,
    pub body: String,
    /// 页面结构的事实（步骤 / 表格 / 对比）—— 覆盖面规则要靠它。
    pub structure: extract::Structure,
}

/// 建索引并写到磁盘。
///
/// 返回打开的 index 与 schema 描述，供后续查询复用同一套字段映射。
pub fn build_index(docs: &[SourceDoc], index_dir: &Path, config: &LexicalConfig) -> Result<(Index, LexicalSchema)> {
    // 每次重建：先清掉旧目录，避免残留 segment 影响结果
    if index_dir.exists() {
        std::fs::remove_dir_all(index_dir)
            .with_context(|| format!("清空旧索引目录失败: {}", index_dir.display()))?;
    }
    std::fs::create_dir_all(index_dir)
        .with_context(|| format!("创建索引目录失败: {}", index_dir.display()))?;

    // 只有词典在的页面才进索引。
    //
    // 为什么：一门语言没有词典，切不出词 —— 让它进索引，query 永远 miss，
    // 报告就会说「站内没有这篇」，而其实有。宁可明说「词典没装」。
    let mut usable: Vec<&SourceDoc> = Vec::new();
    let mut missing: std::collections::BTreeSet<String> = Default::default();
    for d in docs {
        match super::store::dictionary_for(&d.lang) {
            Some(lang) if super::store::uri_for(lang).is_none() => {
                missing.insert(d.lang.clone());
            }
            _ => usable.push(d),
        }
    }
    if !missing.is_empty() {
        eprintln!(
            "aeolint: 这些语言的词典没装，相应的页面不进索引：{} —— 跑 `aeolint download --zh` 装上",
            missing.into_iter().collect::<Vec<_>>().join(", ")
        );
    }
    let docs: Vec<&SourceDoc> = usable;

    // 参与索引的语言集合 = 文档里出现过的语言 ∪ 配置里指定过的语言
    let mut langs: Vec<String> = docs.iter().map(|d| d.lang.clone()).collect();
    langs.sort();
    langs.dedup();
    for l in config.lang_tokenizers.keys() {
        if !langs.contains(l) {
            langs.push(l.clone());
        }
    }
    if langs.is_empty() {
        langs.push(normalize_lang(&config.default_query_lang));
    }

    let hs = build_schema(&langs, &config.lang_tokenizers);
    let index = Index::create_in_dir(index_dir, hs.schema.clone())
        .with_context(|| format!("创建索引失败: {}", index_dir.display()))?;

    register_tokenizers(&index)?;
    write_docs(&index, &hs, &docs)?;

    Ok((index, hs))
}

/// 把文档写进索引。
fn write_docs(index: &Index, hs: &LexicalSchema, docs: &[&SourceDoc]) -> Result<()> {
    let mut writer: IndexWriter = index
        .writer(50_000_000)
        .context("创建 IndexWriter 失败")?;

    for (i, d) in docs.iter().enumerate() {
        let fields = match hs.fields_for(&d.lang) {
            Some(f) => f,
            None => {
                // 理论上不会发生（langs 收集时已含全部文档语言），但不能 panic
                eprintln!("未知语言 {}，跳过页面 {}", d.lang, d.url);
                continue;
            }
        };

        let mut doc = TantivyDocument::default();
        doc.add_field_value(hs.url, &d.url);
        doc.add_field_value(hs.lang, &d.lang);
        doc.add_field_value(fields.title, &d.title);
        doc.add_field_value(fields.h1, &d.h1);
        doc.add_field_value(fields.h2, &d.h2);
        doc.add_field_value(fields.body, &d.body);

        writer.add_document(doc).context("写入文档失败")?;

        if (i + 1) % 5000 == 0 {
            eprintln!("已写入 {} 篇文档", i + 1);
        }
    }

    writer.commit().context("提交索引失败")?;
    writer.wait_merging_threads().context("等待索引合并失败")?;
    eprintln!("索引完成，共 {} 篇文档", docs.len());
    Ok(())
}

/// 打开已有索引（供「只查询不重建」的场景使用）。
pub fn open_index(index_dir: &Path) -> Result<(Index, LexicalSchema)> {
    let index = Index::open_in_dir(index_dir)
        .with_context(|| format!("打开索引失败: {}", index_dir.display()))?;
    let schema: Schema = index.schema();
    let hs = super::schema::describe_schema(&schema);
    register_tokenizers(&index)?;
    Ok((index, hs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_schema_has_one_field_set_per_lang() {
        let langs = vec!["en".to_string(), "zh".to_string()];
        let hs = build_schema(&langs, &Default::default());
        assert_eq!(hs.langs.len(), 2);
        assert!(hs.schema.get_field("title@zh").is_ok());
    }
}
