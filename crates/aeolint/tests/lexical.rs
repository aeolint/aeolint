//! 词面层的集成测试：索引、query、站内共现。
//!
//! 这些测试要索引，所以**要有词典**（中文要 jieba）。默认的构建不带内嵌词典，
//! 词典也没下载过的话，这些用例**跳过** —— 它们验的是「词典能用时行为对不对」，
//! 不是「词典一定在」。
//!
//! 网络那层不进这些测试：抓取有自己的 SSRF 护栏（127.0.0.1 不抓），
//! 而词面层要的是**页面**，不是页面怎么来的。

use aeolint::lexical::builder::SourceDoc;
use aeolint::lexical::extract::Structure;
use aeolint::lexical::{self, LexicalConfig};

/// 词典在不在（中文需要 jieba）。
fn dictionary_ready() -> bool {
    lexical::store::uri_for(&lexical::store::ZH).is_some()
}

/// 一页文档。
fn page(url: &str, title: &str, h1: &str, body: &str) -> SourceDoc {
    SourceDoc {
        url: url.to_string(),
        lang: "zh".to_string(),
        title: title.to_string(),
        h1: h1.to_string(),
        h2: String::new(),
        body: body.to_string(),
        structure: Structure::default(),
    }
}

/// 一个会互相说话的三页站：
///
/// - 安装指南：安装 出现很多，还讲 恢复出厂设置 与 卸载
/// - 配置说明：配置 出现很多，只提一次 安装，但讲 恢复出厂设置 与 卸载
/// - 常见问题：跟安装无关
///
/// query「安装」应该先命中安装指南；站内共现从那两篇里挑出扩展词
/// （恢复出厂设置、卸载），让配置说明往上挪 —— 它也讲这些。
fn sample_site() -> Vec<SourceDoc> {
    vec![
        page(
            "https://example.com/a",
            "安装指南",
            "安装指南",
            "安装 AEOLint 只需要一条命令。安装之后，恢复出厂设置与卸载的步骤也在这一页。安装 安装 安装。",
        ),
        page(
            "https://example.com/b",
            "配置说明",
            "配置说明",
            "配置文件放在项目根目录。配置 配置 配置 配置 配置。安装之后配置项更多。恢复出厂设置与卸载会清掉配置。",
        ),
        page(
            "https://example.com/c",
            "常见问题",
            "常见问题",
            "词典有多大？词典装在缓存目录里。扫描上限默认五十页。",
        ),
    ]
}

#[test]
fn a_query_returns_the_pages_that_mention_it() {
    if !dictionary_ready() {
        eprintln!("跳过：中文词典没装");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let pages = sample_site();
    let outcome = lexical::run(
        &pages,
        &["安装".to_string()],
        tmp.path(),
        &LexicalConfig::default(),
    )
    .unwrap();

    assert_eq!(outcome.pages, 3);
    let q = &outcome.queries[0];
    assert_eq!(q.query, "安装");
    assert!(!q.hits.is_empty(), "{q:?}");
    // 命中的是讲了安装的那两页
    let urls: Vec<&str> = q.hits.iter().map(|h| h.url.as_str()).collect();
    assert!(
        urls.iter().any(|u| u.ends_with("/a")),
        "安装指南应当命中: {urls:?}"
    );
}

#[test]
fn the_in_site_cooccurrence_finds_the_words_this_site_uses() {
    if !dictionary_ready() {
        eprintln!("跳过：中文词典没装");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let pages = sample_site();
    let outcome = lexical::run(
        &pages,
        &["安装".to_string()],
        tmp.path(),
        &LexicalConfig::default(),
    )
    .unwrap();

    let q = &outcome.queries[0];
    assert!(
        !q.expansion.is_empty(),
        "站内共现该挑出扩展词: {q:?}"
    );
    // 扩展词来自这个站的文本 —— 恢复出厂设置 与 卸载 是这两篇共有的说法
    let expansion = q.expansion.join(" ");
    assert!(
        expansion.contains("恢复") || expansion.contains("出厂") || expansion.contains("卸载"),
        "扩展词里应该有站内的说法: {:?}",
        q.expansion
    );
    // 扩展词里不该有 query 自己的词
    assert!(
        !q.expansion.iter().any(|t| t == "安装"),
        "扩展词不该包含 query 的词: {:?}",
        q.expansion
    );
}

#[test]
fn the_expansion_only_moves_pages_it_does_not_change_the_verdict() {
    if !dictionary_ready() {
        eprintln!("跳过：中文词典没装");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let pages = sample_site();
    let outcome = lexical::run(
        &pages,
        &["安装".to_string()],
        tmp.path(),
        &LexicalConfig::default(),
    )
    .unwrap();

    let q = &outcome.queries[0];
    // 判定仍按用户的原词：缺哪些词是「安装」缺了，不是「扩展词缺了」
    for hit in &q.hits {
        assert!(
            hit.missing.iter().all(|m| m != "安装" || hit.matched.contains(&"安装".to_string())),
            "缺词清单只该有 query 的词: {hit:?}"
        );
        assert!(
            hit.matched.iter().all(|m| q.terms.contains(m) || m == "安装"),
            "命中的词只该来自 query（扩展词不参与判定）: {hit:?} / {:?}",
            q.terms
        );
    }
}
