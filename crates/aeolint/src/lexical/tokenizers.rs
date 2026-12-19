//! tokenizer 注册：把 lindera 和 tantivy 接起来。
//!
//! 查证结论（2026-12，lindera-tantivy 7.4.2 / tantivy 0.27）：
//! - lindera 现在**不**再直接实现 tantivy 的 `Tokenizer` trait，
//!   而是通过独立的 `tantivy-tokenizer-api` 0.7 crate 提供 trait。
//!   tantivy 0.27 自己也依赖同一个 crate，所以两边能对上，直接 `register()` 即可。
//! - 多语言词典靠 **Cargo feature** 开关：`embed-jieba`(中) / `embed-ipadic`(日) /
//!   `embed-ko-dic`(韩) / `embed-cc-cedict`(中)。不开启 feature 就没法加载对应词典。
//!   我们在 Cargo.toml 里默认开 jieba + cc-cedict + ipadic + ko-dic。

use tantivy::tokenizer::{LowerCaser, RemoveLongFilter, SimpleTokenizer, TextAnalyzer};
use tantivy::Index;

use super::config::TokenizerFamily;

/// 注册所有会用到的 tokenizer。
///
/// 为什么统一加 `LowerCaser` + `RemoveLongFilter`：
/// - 大小写归一必须做，否则 "Webhook" 和 "webhook" 是两个 term，
///   而报告里的「缺失词」是按字面给人看的，不该被大小写骗。
/// - 超长 token（>40 字节）多半是 base64 / 哈希这类噪声，
///   留着会污染 BM25 的文档长度统计。
///
/// lindera 的分词结果已是小写（词典是大小写敏感的，但日/中/韩本来无大小写），
/// 再过一遍 LowerCaser 无害。
///
/// **词典从哪儿来**：缓存目录优先（`aeolint download --zh` 装的那份），
/// 没有就回落内嵌那份（编进了二进制的）。两处都没有的那种语言，
/// 这里就**不注册** —— 注册一个不存在的分词器，只会让后面取它时炸掉。
pub fn register_tokenizers(index: &Index) -> anyhow::Result<()> {
    let manager = index.tokenizers();

    // 拉丁字母：simple + lowercase + 去超长
    manager.register(
        TokenizerFamily::Simple.name(),
        TextAnalyzer::builder(SimpleTokenizer::default())
            .filter(RemoveLongFilter::limit(40))
            .filter(LowerCaser)
            .build(),
    );

    // 各门语言：缓存里有就用缓存的，否则内嵌那份
    for lang in super::store::ALL {
        let Some(uri) = super::store::uri_for(lang) else {
            continue;
        };
        manager.register(
            lang.family.name(),
            lindera_analyzer(&uri)?,
        );
    }

    Ok(())
}

/// 造一个 lindera 的 TextAnalyzer。
fn lindera_analyzer(dictionary_uri: &str) -> anyhow::Result<TextAnalyzer> {
    let dictionary = lindera::dictionary::load_dictionary(dictionary_uri)
        .map_err(|e| anyhow::anyhow!("加载词典 {dictionary_uri} 失败: {e:?}"))?;
    let segmenter = lindera::segmenter::Segmenter::new(lindera::mode::Mode::Normal, dictionary, None);
    let tokenizer = lindera_tantivy::tokenizer::LinderaTokenizer::from_segmenter(segmenter);
    Ok(TextAnalyzer::builder(tokenizer)
        .filter(RemoveLongFilter::limit(40))
        .filter(LowerCaser)
        .build())
}

/// 用一段文本跑一遍某个 tokenizer，返回 token 列表。
///
/// 查询侧要用它把 query 切成 term；建索引侧靠它验证「索引和查询用同一套分词」这个前提。
pub fn tokenize(analyzer: &mut TextAnalyzer, text: &str) -> Vec<String> {
    let mut stream = analyzer.token_stream(text);
    let mut out = Vec::new();
    while let Some(token) = stream.next() {
        out.push(token.text.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_tokenizer_splits_into_words() {
        // 词典不一定在：默认的构建不带内嵌词典，缓存里也可能没装过。
        // 没装就跳过 —— 这条验的是「词典能用」，不是「词典一定在」。
        let Some(uri) = super::super::store::uri_for(&super::super::store::ZH) else {
            eprintln!("跳过：中文词典既没内嵌也没下载");
            return;
        };
        let mut a = lindera_analyzer(&uri).unwrap();
        let toks = tokenize(&mut a, "网络超时重试机制");
        assert!(toks.len() >= 2, "jieba 至少应切出两个词: {toks:?}");
        assert!(toks.iter().any(|t| t.contains("超时")), "{toks:?}");
    }

    #[test]
    fn simple_tokenizer_lowercases() {
        let mut a = TextAnalyzer::builder(SimpleTokenizer::default())
            .filter(RemoveLongFilter::limit(40))
            .filter(LowerCaser)
            .build();
        assert_eq!(tokenize(&mut a, "Webhook Timeout"), vec!["webhook", "timeout"]);
    }
}
