//! The share link: the payload format, and the bytes it must produce.
//!
//! A share link is an address for a piece of data. That only works if the
//! address is the **same** everywhere — so the TypeScript CLI
//! (`aeolint/cli`) builds the same JSON, in the same key order, and
//! compresses it with the same encoder.
//!
//! The expectations live in **one** file: `aeolint/sdk/fixtures/share-vector.json`.
//! It used to be pinned twice — once in this test, once in the TypeScript
//! one — and two copies of a string drift silently: change one side, the
//! other still passes its own test, and the link stops opening. Now the
//! shared file is the only place the bytes are written down, and both
//! engines measure themselves against it (the Rust side reads it from the
//! sibling `aeolint/sdk` checkout, the same way it reads the rule corpus).

use std::path::PathBuf;

use aeolint::page::PageInfo;
use aeolint::report::{JsonReport, ResponseInfo};
use aeolint::share::{build_share_link, build_share_payload, payload_json};
use aeolint::{Finding, Score, Severity};

/// The shared fixture: `aeolint/sdk/fixtures/share-vector.json`.
fn vector_path() -> Option<PathBuf> {
    let p =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../sdk/fixtures/share-vector.json");
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

#[derive(serde::Deserialize)]
struct Vector {
    report: VectorReport,
    #[serde(rename = "payloadJson")]
    payload_json: String,
    payload: String,
}

#[derive(serde::Deserialize)]
struct VectorReport {
    target: String,
    preset: String,
    score: u8,
    grade: String,
    counts: VectorCounts,
    #[serde(rename = "rulesTotal")]
    rules_total: usize,
    #[serde(rename = "rulesChecked")]
    rules_checked: usize,
    findings: Vec<VectorFinding>,
}

#[derive(serde::Deserialize)]
struct VectorCounts {
    error: usize,
    warning: usize,
    info: usize,
}

#[derive(serde::Deserialize)]
struct VectorFinding {
    rule_id: String,
    rule_family: String,
    severity: String,
    message: String,
    suggestion: String,
    example: Option<String>,
    location: Option<String>,
}

fn severity_of(s: &str) -> Severity {
    match s {
        "error" => Severity::Error,
        "warning" => Severity::Warning,
        _ => Severity::Info,
    }
}

/// The grade as the report wants it: a `&'static str`.
///
/// The report's grade is a fixed set of letters, so the shared fixture's
/// string maps onto them here.
fn grade_of(s: &str) -> &'static str {
    match s {
        "A" => "A",
        "B" => "B",
        "C" => "C",
        "D" => "D",
        _ => "F",
    }
}

/// The report the fixture is built from.
///
/// The findings come from the shared fixture; the parts of a report that the
/// payload does not carry (the response, the page facts) are fixed here —
/// they do not travel, so they cannot drift the format.
fn report_from(vector: &VectorReport) -> JsonReport {
    let findings: Vec<Finding> = vector
        .findings
        .iter()
        .map(|f| {
            let mut finding = Finding::new(
                f.rule_id.clone(),
                f.rule_family.clone(),
                severity_of(&f.severity),
                f.message.clone(),
                f.suggestion.clone(),
            );
            if let Some(example) = &f.example {
                finding = finding.with_example(example.clone());
            }
            if let Some(location) = &f.location {
                finding = finding.with_location(location.clone());
            }
            finding
        })
        .collect();

    let score = Score {
        value: vector.score,
        grade: grade_of(&vector.grade),
        errors: vector.counts.error,
        warnings: vector.counts.warning,
        infos: vector.counts.info,
    };

    JsonReport::new(
        vector.target.clone(),
        &vector.preset,
        &score,
        vector.rules_total as usize,
        vector.rules_checked as usize,
        ResponseInfo {
            status: 200,
            headers: Default::default(),
        },
        PageInfo {
            url: vector.target.clone(),
            status: 200,
            title: Some("Example page".to_string()),
            description: None,
            canonical: None,
            h1: vec!["Example heading".to_string()],
            lang: None,
            site_name: None,
            robots_meta: None,
            indexable: true,
            content_type: None,
            og_title: None,
            og_description: None,
            og_image: None,
            twitter_card: None,
            hreflang: Vec::new(),
            words: 42,
        },
        findings,
    )
}

/// Read the shared fixture, or skip the test when the sibling repo is absent.
fn load_vector() -> Option<Vector> {
    let path = vector_path()?;
    let raw = std::fs::read_to_string(&path).expect("读共享 fixture");
    Some(serde_json::from_str(&raw).expect("解析共享 fixture"))
}

/// The payload JSON is exactly what the format says it is.
#[test]
fn the_payload_json_has_the_pinned_key_order() {
    let Some(vector) = load_vector() else {
        eprintln!("跳过：找不到兄弟仓 aeolint/sdk 的 share-vector.json");
        return;
    };
    let report = report_from(&vector.report);
    let payload =
        build_share_payload(&report, vector.report.rules_total, vector.report.rules_checked);
    let json = payload_json(&payload).expect("the payload serializes");
    assert_eq!(json, vector.payload_json);
}

/// The payload string is exactly what the TypeScript CLI produces.
#[test]
fn the_payload_matches_the_typescript_cli() {
    let Some(vector) = load_vector() else {
        eprintln!("跳过：找不到兄弟仓 aeolint/sdk 的 share-vector.json");
        return;
    };
    let report = report_from(&vector.report);
    let link = build_share_link(&report, vector.report.rules_total, vector.report.rules_checked)
        .expect("the share link builds");
    assert_eq!(link.payload, vector.payload);
    assert_eq!(link.json, vector.payload_json);
}

/// The link is the base URL with the payload in it.
#[test]
fn the_link_carries_the_payload() {
    let Some(vector) = load_vector() else {
        eprintln!("跳过：找不到兄弟仓 aeolint/sdk 的 share-vector.json");
        return;
    };
    let report = report_from(&vector.report);
    let link = build_share_link(&report, vector.report.rules_total, vector.report.rules_checked)
        .expect("the share link builds");
    assert_eq!(
        link.url,
        format!("https://www.x-cmd.com/aeolint/report/?r={}", vector.payload)
    );
    assert_eq!(link.length, link.url.chars().count());
}

/// A report with no findings still produces a link.
#[test]
fn an_empty_report_still_shares() {
    let score = Score {
        value: 100,
        grade: "A",
        errors: 0,
        warnings: 0,
        infos: 0,
    };

    let report = JsonReport::new(
        "https://example.com/".to_string(),
        "recommended",
        &score,
        39,
        39,
        ResponseInfo {
            status: 200,
            headers: Default::default(),
        },
        PageInfo {
            url: "https://example.com/".to_string(),
            status: 200,
            title: Some("Example page".to_string()),
            description: None,
            canonical: None,
            h1: vec!["Example heading".to_string()],
            lang: None,
            site_name: None,
            robots_meta: None,
            indexable: true,
            content_type: None,
            og_title: None,
            og_description: None,
            og_image: None,
            twitter_card: None,
            hreflang: Vec::new(),
            words: 42,
        },
        Vec::new(),
    );

    let link = build_share_link(&report, 39, 39).expect("the share link builds");
    assert!(link.url.starts_with("https://www.x-cmd.com/aeolint/report/?r="));
    assert!(link.length <= aeolint::share::MAX_LINK_LENGTH);
}
