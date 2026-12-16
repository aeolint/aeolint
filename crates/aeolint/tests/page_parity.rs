//! The `page` block's reconciliation test.
//!
//! The rule ids are reconciled by `parity.rs`; this test reconciles the
//! **page basics** — the title, the canonical, the site name, the word
//! count. Those are just as much a contract as the rule ids: a report that
//! says the page is called "Example.com" on one engine and "www.example.com"
//! on the other is two products, not one.
//!
//! Rust cannot call TypeScript, and the TypeScript test cannot call Rust.
//! So the expected value is pinned as a **literal** in both engines: the
//! TypeScript engine's output for one corpus case is copied here, and each
//! side asserts it matches. When one side drifts, this test goes red.
//!
//! The case is `clean/page` from `aeolint/sdk/fixtures/corpus.json` — the
//! one corpus case that is a healthy page, so the block is full rather than
//! full of missing fields.
//!
//! The corpus is not in this repo; the test is skipped when it cannot be
//! found, so the CI does not go red over the checkout layout.

use std::collections::BTreeMap;
use std::path::PathBuf;

use aeolint::page::page_info;
use aeolint::rules::common::Doc;
use aeolint::site::{Page, Resources, Site, Target};

/// The URL both engines audit the case at.
///
/// The corpus does not carry a URL of its own, so the test pins one. It has
/// to be the same on both sides — the URL is part of the `page` block.
const URL: &str = "https://example.com/";

/// The `page` block the TypeScript engine produces for `clean/page`.
///
/// Copied verbatim from `aeolint/sdk` — the TS side pins the same literal
/// in `test/page-parity.test.ts`. Field order and values must match
/// exactly; the JSON is compared as parsed values, so key order does not
/// matter, but presence and absence do.
const EXPECTED: &str = r#"{
  "url": "https://example.com/",
  "status": 200,
  "title": "What is AEO (Answer Engine Optimization)?",
  "description": "AEOLint audits your site for SEO, AEO and GEO in a single pass, with actionable fixes for every rule that fires.",
  "canonical": "https://example.com/page",
  "h1": ["What is AEO (Answer Engine Optimization)?"],
  "siteName": "example.com",
  "indexable": true,
  "ogTitle": "OG title",
  "ogDescription": "OG description",
  "ogImage": "https://example.com/og.png",
  "twitterCard": "summary_large_image",
  "hreflang": [],
  "words": 117
}"#;

/// Corpus path: crates/aeolint → aeolint → aeolint/ → aeolint/sdk/fixtures/
fn corpus_path() -> Option<PathBuf> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../sdk/fixtures/corpus.json");
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

#[derive(serde::Deserialize)]
struct Corpus {
    cases: Vec<Case>,
}

#[derive(serde::Deserialize)]
struct Case {
    id: String,
    html: String,
    #[serde(default)]
    status: Option<u16>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
}

#[test]
fn the_page_block_matches_the_typescript_engine() {
    let Some(path) = corpus_path() else {
        eprintln!(
            "跳过：找不到兄弟仓 aeolint/sdk 的 fixture 语料 —— \
             用 x repo 把 aeolint/sdk 克隆到同级目录再跑这个测试"
        );
        return;
    };

    let raw = std::fs::read_to_string(&path).expect("读语料");
    let corpus: Corpus = serde_json::from_str(&raw).expect("解析语料");
    let case = corpus
        .cases
        .iter()
        .find(|c| c.id == "clean/page")
        .expect("语料里有 clean/page 这个用例");

    let site = Site {
        target: Target::Url(URL.into()),
        page: Page {
            url: URL.into(),
            html: case.html.clone(),
            status: case.status.unwrap_or(200),
            headers: case.headers.clone().into_iter().collect(),
        },
        resources: Resources::default(),
        root: None,
    };

    let doc = Doc::new(&site.page.html);
    let got = serde_json::to_value(page_info(&doc, &site)).expect("序列化 page 块");
    let want: serde_json::Value = serde_json::from_str(EXPECTED).expect("解析期望值");

    assert_eq!(
        got,
        want,
        "Rust 的 page 块与 TypeScript 引擎不一致 —— 两套引擎漂了"
    );
}
