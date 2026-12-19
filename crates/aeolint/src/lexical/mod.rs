//! 词面层：在站点的页面上建 BM25 索引，跑 query，说清谁被检索到、缺哪些词。
//!
//! 这一层是从 hitcheck 搬过来的 —— 那边原本是独立仓、独立命令、独立包。
//! 现在并进 aeolint：索引反正要建（AEOLint 自己也要用词面覆盖与统计），
//! 建一次落盘共享，查询环节与覆盖面规则读的是同一份索引。
//!
//! **边界**：这一层只测**词面**。BM25 排第一不等于真会被选中；
//! 共享的是词，不是意思。语义层是另一个工具的事。
//!
//! **它只在原生 CLI 里**：词典（lindera 的中日韩词典）、线程与 mmap
//! 三样东西都进不了 wasm，所以公开版 wasm 引擎里没有这一层。

pub mod builder;
pub mod config;
pub mod contest;
pub mod download;
pub mod expand;
pub mod extract;
pub mod query;
pub mod ranker;
pub mod rules;
pub mod schema;
pub mod store;
pub mod tokenizers;

use anyhow::Result;

pub use config::LexicalConfig;

use builder::SourceDoc;
use contest::{contenders_of, Contender};
use ranker::Ranker;

/// 一条 query 的命中状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum QueryStatus {
    /// 站里没有任何一页命中。
    Miss,
    /// 命中了，但有词没覆盖到。
    Partial,
    /// 命中的页面把这个 query 的词都覆盖了。
    Full,
}

/// 一篇命中的页面。
#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub rank: usize,
    pub url: String,
    pub score: f32,
    /// 命中的词。
    pub matched: Vec<String>,
    /// 这一页缺的词。
    pub missing: Vec<String>,
    /// 只在正文里出现的词 —— 命中了，但弱。
    pub weak: Vec<String>,
    /// 这一页的结构事实（步骤 / 表格 / 对比）。
    pub structure: extract::Structure,
}

/// 一条 query 的结果。
#[derive(Debug, Clone, Serialize)]
pub struct QueryOutcome {
    pub query: String,
    /// 参与判定的词。
    pub terms: Vec<String>,
    pub status: QueryStatus,
    pub hits: Vec<Hit>,
    /// 整个站里都没出现过的词。
    pub missing_terms: Vec<String>,
    /// 命中了但只在正文里出现的词。
    pub weak_terms: Vec<String>,
    /// 站内共现挑出来的扩展词 —— 只参与排序，不参与判定。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expansion: Vec<String>,
    /// 有没有多篇咬得紧。
    pub contested: bool,
    /// 咬得紧的那些页面。
    pub contenders: Vec<Contender>,
}

/// 这一轮词面检测的结果。
#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    /// 索引里有多少页。
    pub pages: usize,
    /// 每条 query 的结果。
    pub queries: Vec<QueryOutcome>,
    /// 这一轮建索引用的语言。
    pub lang: String,
}

/// 建索引、跑 query。
///
/// 索引只建一次 —— 查询环节与覆盖面规则读的是同一份索引，
/// 这是「建一次落盘共享」那句话的落点。
pub fn run(
    pages: &[SourceDoc],
    queries: &[String],
    index_dir: &std::path::Path,
    config: &LexicalConfig,
) -> Result<Outcome> {
    let (index, hs) = builder::build_index(pages, index_dir, config)?;
    let ranker = Ranker::new(index, hs, config.clone())?;

    // query 用哪套分词：跟着站里最常见的那个语言走。
    //
    // 为什么不用固定值：中文站用英文分词去切 query，term 词形对不上，
    // 于是每一条 query 都 miss —— 报告会说「站内没有这篇」，而其实有。
    let lang = dominant_lang(pages, config);

    // 全站词频：用来把「伪相关集里常见」与「站内到处都常见」分开。
    let global = expand::global_counts(&ranker, pages, &lang);

    let mut outcomes = Vec::with_capacity(queries.len());
    for q in queries {
        // 第一遍：原词
        let first = ranker.search(q, &lang)?;

        // 站内共现：从伪相关集里挑扩展词，再查一遍
        //
        // 扩展词比对的是 query 的**词干** —— 站里的词也是按同一套切法切出来的。
        let expansion = expand::expansion_terms(
            &ranker,
            &first.hits,
            pages,
            &lang,
            &all_query_stems(&first.parsed),
            &global,
        );
        let result = if expansion.is_empty() {
            first
        } else {
            ranker.search_expanded(q, &lang, &expansion, expand::EXPANSION_WEIGHT)?
        };
        let status = if result.hits.is_empty() {
            QueryStatus::Miss
        } else if result.missing_global.is_empty() {
            QueryStatus::Full
        } else {
            QueryStatus::Partial
        };

        let hits: Vec<Hit> = result
            .hits
            .iter()
            .enumerate()
            .map(|(i, h)| Hit {
                rank: i + 1,
                url: h.url.clone(),
                score: h.score,
                matched: h.matched_terms.clone(),
                missing: h.missing_terms.clone(),
                weak: h.weak_terms.clone(),
                structure: pages
                    .iter()
                    .find(|p| p.url == h.url)
                    .map(|p| p.structure)
                    .unwrap_or_default(),
            })
            .collect();

        let contenders = contenders_of(&hits, config.contest_ratio);

        outcomes.push(QueryOutcome {
            query: q.clone(),
            // 报出去的是**词面**：用户自己写的那一串。
            // 用户写 "timeouts"，报告里就该是 "timeouts"，不是内部的词干 "timeout"。
            terms: result
                .parsed
                .terms
                .iter()
                .map(|t| t.surface.clone())
                .collect(),
            status,
            hits,
            missing_terms: result.missing_global.clone(),
            weak_terms: result.weak_global.clone(),
            // 扩展词也报词面 —— 站里本来就在用的那个写法
            expansion: expansion.iter().map(|e| e.surface.clone()).collect(),
            contested: contenders.len() >= 2,
            contenders,
        });
    }

    Ok(Outcome {
        pages: pages.len(),
        queries: outcomes,
        lang,
    })
}

/// query 里所有参与判定的词（普通词 + 强制词 + 短语里的词）的**词干**。
///
/// 要词干不要词面：这一份是拿去跟站里的词比对的，
/// 而站里的词与索引里存的都按同一套切法切过。
fn all_query_stems(parsed: &query::ParsedQuery) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in parsed
        .terms
        .iter()
        .chain(parsed.required.iter())
        .chain(parsed.phrases.iter().flatten())
    {
        if !out.contains(&t.stem) {
            out.push(t.stem.clone());
        }
    }
    out
}

/// 站里最常见的语言。
///
/// 页数一样多时取第一个（按 URL 排序后的第一个），不猜。
fn dominant_lang(pages: &[SourceDoc], config: &LexicalConfig) -> String {
    let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
    for p in pages {
        *counts.entry(p.lang.clone()).or_insert(0) += 1;
    }
    counts
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
        .map(|(lang, _)| lang)
        .unwrap_or_else(|| config.default_query_lang.clone())
}

/// 词面层的规则 id。
///
/// 单独一族，不进 `seo` / `aeo` / `site` 那三族：
/// 这几条规则要索引才能跑，而索引只在原生 CLI 里（词典进不了 wasm）。
/// 混进别的族会让「N 条规则里命中几条」在两套引擎里含义不同。
pub const LEXICAL_RULES: &[(&str, &str)] = &[
    ("lexical/query-uncovered", rules::FAMILY),
    ("lexical/query-contested", rules::FAMILY),
    ("lexical/query-weak-title", rules::FAMILY),
    ("lexical/query-intent-mismatch", rules::FAMILY),
];

/// 词面层有几条规则。
pub fn lexical_rules_count() -> usize {
    LEXICAL_RULES.len()
}

use serde::Serialize;
