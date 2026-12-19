//! 词面层的集成测试：索引、query、站内共现。
//!
//! 这些测试要索引，所以**要有词典**（中文要 jieba）。默认的构建不带内嵌词典，
//! 词典也没下载过的话，这些用例**跳过** —— 它们验的是「词典能用时行为对不对」，
//! 不是「词典一定在」。
//!
//! 网络那层不进这些测试：抓取有自己的 SSRF 护栏（127.0.0.1 不抓），
//! 而词面层要的是**页面**，不是页面怎么来的。
//!
//! **英文那几条不要词典**：拉丁字母那条链是 simple + 词干化，
//! 跟 lindera 无关，所以词典没装也照样跑。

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

/// 一页英文文档。
///
/// 为什么单独一个：拉丁字母那条链带英文词干化，
/// 中文那条链不带 —— 两条链的行为必须分别验。
fn en_page(url: &str, title: &str, h1: &str, body: &str) -> SourceDoc {
    SourceDoc {
        url: url.to_string(),
        lang: "en".to_string(),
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

// ---------------------------------------------------------------------------
// 英文词干化
//
// 这一组验的是同一件事的两面：**匹配按词干**，**报告按词面**。
//
// 少了词干化，页面上写 "timeouts"、用户查 "timeout"，两边对不上 ——
// 报告会说「站内没有这篇」，而其实有；或者更糟，
// 说「缺 timeout」，而那个词用户自己早就写在页面上了。
// ---------------------------------------------------------------------------

/// 一个讲重试的英文站。
///
/// 页面写的是 "timeouts"（复数）与 "retry"（单数）——
/// 报告里出现的必须是用户写的那一串，不是内部的词干。
///
/// 注意标题里用的是单数 "retry"：要是标题也写成 "retries"，
/// 那条查 "retries" 的用例就撞对了字面，验不到词干化。
fn english_site() -> Vec<SourceDoc> {
    vec![en_page(
        "https://example.com/en/retry",
        "Handling a retry",
        "Handling a retry",
        "The request timed out after 30s. We handle timeouts by scheduling a retry. \
         Every retry is idempotent.",
    )]
}

#[test]
fn an_inflected_page_word_still_matches_the_query() {
    let tmp = tempfile::tempdir().unwrap();
    let pages = english_site();
    let outcome = lexical::run(
        &pages,
        &["timeout".to_string()],
        tmp.path(),
        &LexicalConfig::default(),
    )
    .unwrap();

    let q = &outcome.queries[0];
    assert!(
        !q.hits.is_empty(),
        "页面写的是 timeouts，查询 timeout 应当命中: {q:?}"
    );
    assert_eq!(q.status, lexical::QueryStatus::Full);
    // 命中了，就不该报缺
    assert!(
        !q.missing_terms.contains(&"timeout".to_string()),
        "页面已经写了 timeouts，不该说缺 timeout: {q:?}"
    );
    for hit in &q.hits {
        assert!(
            !hit.missing.contains(&"timeout".to_string()),
            "页面已经写了 timeouts，不该说缺 timeout: {hit:?}"
        );
    }
}

#[test]
fn the_word_a_page_already_wrote_is_not_reported_as_missing() {
    // 这就是那个「报告在说谎」的场景：
    // query 两个词，页面只写了其中一个的变形 —— 报告却说另一个也缺。
    let tmp = tempfile::tempdir().unwrap();
    let pages = vec![en_page(
        "https://example.com/en/handling",
        "Handling retries",
        "Handling retries",
        "We handle timeouts by scheduling a retry.",
    )];
    let outcome = lexical::run(
        &pages,
        &["timeout retry".to_string()],
        tmp.path(),
        &LexicalConfig::default(),
    )
    .unwrap();

    let q = &outcome.queries[0];
    assert!(!q.hits.is_empty(), "{q:?}");
    // 两个词页面都写了（timeouts / retry），一个都不该报缺
    assert_eq!(q.status, lexical::QueryStatus::Full);
    assert!(
        q.missing_terms.is_empty(),
        "页面写了 timeouts 与 retry，不该报缺: {q:?}"
    );
    for hit in &q.hits {
        assert!(hit.missing.is_empty(), "{hit:?}");
    }
}

#[test]
fn the_missing_word_is_reported_in_the_words_the_user_typed() {
    let tmp = tempfile::tempdir().unwrap();
    let pages = english_site();
    let outcome = lexical::run(
        &pages,
        &["kubernetes".to_string()],
        tmp.path(),
        &LexicalConfig::default(),
    )
    .unwrap();

    let q = &outcome.queries[0];
    // 真的没有这个词 → 报缺
    assert!(
        q.missing_terms.contains(&"kubernetes".to_string()),
        "页面没有 kubernetes，该报缺: {q:?}"
    );
    // 而且报的是用户写的那一串，不是内部词干
    assert!(
        !q.missing_terms.contains(&"kubernet".to_string()),
        "报告该说用户写的 kubernetes，而不是内部词干: {q:?}"
    );
}

#[test]
fn a_query_written_in_the_plural_matches_a_page_written_in_the_singular() {
    let tmp = tempfile::tempdir().unwrap();
    let pages = english_site();
    // 页面写的是单数 "retry"，查询写的是复数 "retries" —— 同一件事
    let outcome = lexical::run(
        &pages,
        &["retries".to_string()],
        tmp.path(),
        &LexicalConfig::default(),
    )
    .unwrap();

    let q = &outcome.queries[0];
    assert!(
        !q.hits.is_empty(),
        "页面写了 retry，查询 retries 该命中: {q:?}"
    );
    assert_eq!(q.status, lexical::QueryStatus::Full);
    assert!(
        !q.missing_terms.contains(&"retries".to_string()),
        "页面写了 retry，不该说缺 retries: {q:?}"
    );
    for hit in &q.hits {
        assert!(
            !hit.missing.contains(&"retries".to_string()),
            "页面写了 retry，不该说缺 retries: {hit:?}"
        );
    }
}

#[test]
fn a_query_written_in_the_singular_matches_a_page_written_in_the_plural() {
    let tmp = tempfile::tempdir().unwrap();
    let pages = english_site();
    // 反过来：页面写的是复数 "timeouts"，查询写的是单数 "timeout"
    let outcome = lexical::run(
        &pages,
        &["timeout".to_string()],
        tmp.path(),
        &LexicalConfig::default(),
    )
    .unwrap();

    let q = &outcome.queries[0];
    assert!(!q.hits.is_empty(), "{q:?}");
    assert_eq!(q.status, lexical::QueryStatus::Full);
}

#[test]
fn the_report_keeps_the_words_the_user_typed() {
    let tmp = tempfile::tempdir().unwrap();
    let pages = english_site();
    let outcome = lexical::run(
        &pages,
        &["timeouts kubernetes".to_string()],
        tmp.path(),
        &LexicalConfig::default(),
    )
    .unwrap();

    let q = &outcome.queries[0];
    // 判定用的词：用户写的那一串
    assert_eq!(
        q.terms,
        vec!["timeouts".to_string(), "kubernetes".to_string()]
    );
    // 缺的词：也是用户写的那一串
    assert_eq!(q.missing_terms, vec!["kubernetes".to_string()]);
    for hit in &q.hits {
        assert!(
            hit.missing.contains(&"kubernetes".to_string()),
            "缺的那一串该是用户写的写法: {hit:?}"
        );
        assert!(
            !hit.missing.contains(&"kubernet".to_string()),
            "不该把内部词干报给用户: {hit:?}"
        );
    }
}

#[test]
fn a_page_that_covers_the_query_modulo_inflection_does_not_fire_the_rule() {
    let tmp = tempfile::tempdir().unwrap();
    let pages = english_site();
    let outcome = lexical::run(
        &pages,
        &["timeout".to_string()],
        tmp.path(),
        &LexicalConfig::default(),
    )
    .unwrap();

    // 页面写了 timeouts，这条 query 是覆盖了的 —— 不该报「站内没有覆盖」
    let findings = lexical::rules::run(&outcome);
    let uncovered: Vec<_> = findings
        .iter()
        .filter(|f| f.rule_id == "lexical/query-uncovered")
        .collect();
    assert!(
        uncovered.is_empty(),
        "页面写了 timeouts，不该报 query-uncovered: {uncovered:?}"
    );
}

#[test]
fn a_page_that_really_does_not_cover_the_query_still_fires_the_rule() {
    let tmp = tempfile::tempdir().unwrap();
    let pages = english_site();
    // 两个词：页面命中其中一个（BM25 是 OR 语义），另一个真的没有 ——
    // 这正是「命中了，但每一篇都缺词」那种情形，规则才该报。
    let outcome = lexical::run(
        &pages,
        &["retry kubernetes".to_string()],
        tmp.path(),
        &LexicalConfig::default(),
    )
    .unwrap();

    let findings = lexical::rules::run(&outcome);
    let uncovered: Vec<_> = findings
        .iter()
        .filter(|f| f.rule_id == "lexical/query-uncovered")
        .collect();
    assert!(
        !uncovered.is_empty(),
        "站内确实没有 kubernetes，该报 query-uncovered: {findings:?}"
    );
    // 报出来的名字是用户写的那一串
    assert!(
        uncovered[0].message.contains("missing: kubernetes"),
        "该说用户写的 kubernetes: {}",
        uncovered[0].message
    );
    // 而不是内部那个词干（"kubernet" 是 "kubernetes" 的前缀，
    // 所以只能按「缺的是哪一串」来看，不能按子串看）
    assert!(
        !uncovered[0].message.contains("missing: kubernet,")
            && !uncovered[0].message.contains("missing: kubernet."),
        "不该把内部词干报给用户: {}",
        uncovered[0].message
    );
}
