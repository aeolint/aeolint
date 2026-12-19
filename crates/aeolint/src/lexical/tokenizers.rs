//! tokenizer 注册：把 lindera 和 tantivy 接起来。
//!
//! 查证结论（2026-12，lindera-tantivy 7.4.2 / tantivy 0.27）：
//! - lindera 现在**不**再直接实现 tantivy 的 `Tokenizer` trait，
//!   而是通过独立的 `tantivy-tokenizer-api` 0.7 crate 提供 trait。
//!   tantivy 0.27 自己也依赖同一个 crate，所以两边能对上，直接 `register()` 即可。
//! - 多语言词典靠 **Cargo feature** 开关：`embed-jieba`(中) / `embed-ipadic`(日) /
//!   `embed-ko-dic`(韩) / `embed-cc-cedict`(中)。不开启 feature 就没法加载对应词典。
//!   我们在 Cargo.toml 里默认开 jieba + cc-cedict + ipadic + ko-dic。

use tantivy::tokenizer::{
    Language, LowerCaser, RemoveLongFilter, SimpleTokenizer, Stemmer, TextAnalyzer,
};
use tantivy::Index;

use super::config::TokenizerFamily;

/// 一个词的两副面孔。
///
/// **词干（stem）**是分词器吐出来的那个词形 —— 拉丁字母那条链上已经做过词干化，
/// 拿去跟索引里的 term 对。
/// **词面（surface）**是原文里那一片 —— 报告给人看的是它。
///
/// 为什么非得分成两个：页面上写的是 "timeouts"，用户查的是 "timeout"，
/// 词干化之后两边都是 "timeout"，匹配就成了。
/// 但报告要是也说 "timeout"，用户会以为这工具在胡说 —— 「缺 timeout」，
/// 而他自己写的就是 "timeouts"。所以匹配用词干，报告用词面。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analyzed {
    /// 词干：拿去跟索引里的 term 对。
    pub stem: String,
    /// 词面：原文里那一片，报告里给人看。
    pub surface: String,
}

/// 注册所有会用到的 tokenizer。
///
/// 为什么统一加 `LowerCaser` + `RemoveLongFilter`：
/// - 大小写归一必须做，否则 "Webhook" 和 "webhook" 是两个 term，
///   而报告里的「缺失词」是按字面给人看的，不该被大小写骗。
/// - 超长 token（>40 字节）多半是 base64 / 哈希这类噪声，
///   留着会污染 BM25 的文档长度统计。
///
/// **拉丁字母那条链还要做英文词干化（Snowball）**：
/// 页面上写 "timeouts"、用户查 "timeout"，不词干化这两个就是两个 term，
/// 于是页明明写了这件事，报告却说「站内没有这篇」。
/// 词干化只对拉丁字母做 —— 中文没有屈折变化，词干化中文只会把词切碎
/// （"安装" 与 "安装器" 本来就是两个词，不该被归成一个）。
///
/// 词干化必须排在 `LowerCaser` 之后：stemmer 假定 token 已经是小写。
///
/// lindera 的分词结果已是小写（词典是大小写敏感的，但日/中/韩本来无大小写），
/// 再过一遍 LowerCaser 无害。
///
/// **词典从哪儿来**：缓存目录优先（`aeolint download --zh` 装的那份），
/// 没有就回落内嵌那份（编进了二进制的）。两处都没有的那种语言，
/// 这里就**不注册** —— 注册一个不存在的分词器，只会让后面取它时炸掉。
pub fn register_tokenizers(index: &Index) -> anyhow::Result<()> {
    let manager = index.tokenizers();

    // 拉丁字母：simple + lowercase + 去超长 + 英文词干
    manager.register(
        TokenizerFamily::Simple.name(),
        TextAnalyzer::builder(SimpleTokenizer::default())
            .filter(RemoveLongFilter::limit(40))
            .filter(LowerCaser)
            .filter(Stemmer::new(Language::English))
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

/// 用一段文本跑一遍某个 tokenizer，同时给出词干与词面。
///
/// **词面是怎么找回来的**：tantivy 的 token filter 不许改字节偏移
/// （「Offsets shall not be modified by token filters」）——
/// 词干把 token 换掉了，偏移还指着原文里同一片字。按偏移切回来，
/// 就是作者/用户亲手写的那一串。
///
/// 这条偏移只对**拉丁字母那条链**有意义：simple tokenizer 的切法是
/// 「非字母数字的连续段」，偏移正好框住那一段（"retry-policy" → "retry" + "policy"）。
/// 中日韩那条链（lindera）不做词干化，词干与词面本来就是同一个东西，
/// 直接用 token 本身 —— 不去猜 lindera 的偏移在各种词典下的行为。
///
/// 为什么非要这个区分：报告里的「缺哪个词」是给用户看的，
/// 得是他自己写的那一串，而不是内部的词干。
pub fn analyze(analyzer: &mut TextAnalyzer, text: &str, stems: bool) -> Vec<Analyzed> {
    let mut stream = analyzer.token_stream(text);
    let mut out = Vec::new();
    while let Some(token) = stream.next() {
        let stem = token.text.clone();
        let surface = if stems {
            // 偏移切不出来（理论上不会发生，simple tokenizer 的偏移总是对齐的）
            // 就退回词干 —— 宁可少一层修饰，也不要崩。
            text.get(token.offset_from..token.offset_to)
                .map(|s| s.to_lowercase())
                .unwrap_or_else(|| stem.clone())
        } else {
            stem.clone()
        };
        out.push(Analyzed { stem, surface });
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

    #[test]
    fn the_latin_chain_stems_but_keeps_the_surface_form() {
        let mut a = TextAnalyzer::builder(SimpleTokenizer::default())
            .filter(RemoveLongFilter::limit(40))
            .filter(LowerCaser)
            .filter(Stemmer::new(Language::English))
            .build();
        // 词干用于匹配："timeouts" 与 "timeout" 得对上
        assert_eq!(tokenize(&mut a, "timeouts"), vec!["timeout"]);
        // 词面用于报告：用户写的那一串还在
        let out = analyze(&mut a, "Timeouts", true);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].stem, "timeout");
        assert_eq!(out[0].surface, "timeouts");
    }

    #[test]
    fn an_unstemmed_chain_reports_the_token_as_its_own_surface() {
        // 中日韩那条链不做词干化 —— 词面与词干是同一个东西
        let mut a = TextAnalyzer::builder(SimpleTokenizer::default())
            .filter(RemoveLongFilter::limit(40))
            .filter(LowerCaser)
            .build();
        let out = analyze(&mut a, "Timeouts", false);
        assert_eq!(out[0].stem, "timeouts");
        assert_eq!(out[0].surface, "timeouts");
    }
}
