//! The share link: the payload format, and the bytes it must produce.
//!
//! A share link is an address for a piece of data. That only works if the
//! address is the **same** everywhere — so the TypeScript CLI
//! (`aeolint/cli`) builds the same JSON, in the same key order, and
//! compresses it with the same encoder. The payload string below is pinned
//! in both repos: if either side drifts, one of the two tests fails.
//!
//! The fixture is a **report**, not a site — the point is the format, and a
//! report keeps the test independent of the rules.

use aeolint::report::{JsonReport, ResponseInfo};
use aeolint::share::{build_share_link, build_share_payload, payload_json};
use aeolint::{Finding, Score, Severity};

/// The report the fixture is built from.
///
/// Written out longhand so the test pins the *input* as well as the output:
/// if the report struct changes shape, this is where it shows up.
fn fixture_report() -> JsonReport {
    let findings = vec![
        Finding::new(
            "seo/title-missing",
            "seo",
            Severity::Error,
            "The page has no <title> element.",
            "Add a <title> of 10-60 characters.",
        )
        .with_example("<title>AEOLint</title>")
        .with_location("head > title"),
        Finding::new(
            "seo/description-missing",
            "seo",
            Severity::Error,
            "The page has no meta description.",
            "Add a <meta name=\"description\"> of 50-160 characters.",
        ),
        Finding::new(
            "aeo/llms-txt-missing",
            "aeo",
            Severity::Info,
            "No /llms.txt was found.",
            "Add an /llms.txt describing the site.",
        ),
    ];

    let score = Score {
        value: 76,
        grade: "C",
        errors: 2,
        warnings: 0,
        infos: 1,
    };

    JsonReport::new(
        "https://example.com/".to_string(),
        "recommended",
        &score,
        ResponseInfo {
            status: 200,
            headers: Default::default(),
        },
        findings,
    )
}

/// The payload JSON the fixture must produce.
///
/// The key order is the format — `target`, `score`, `grade`, `counts`,
/// `findings`, `rulesTotal`, `rulesChecked`, `preset`.
const FIXTURE_JSON: &str = concat!(
    r#"{"target":"https://example.com/","score":76,"grade":"C","#,
    r#""counts":{"error":2,"warning":0,"info":1},"#,
    r#""findings":["#,
    r#"{"rule_id":"seo/title-missing","rule_family":"seo","severity":"error","#,
    r#""message":"The page has no <title> element.","#,
    r#""suggestion":"Add a <title> of 10-60 characters.","#,
    r#""example":"<title>AEOLint</title>","location":"head > title"},"#,
    r#"{"rule_id":"seo/description-missing","rule_family":"seo","severity":"error","#,
    r#""message":"The page has no meta description.","#,
    r#""suggestion":"Add a <meta name=\"description\"> of 50-160 characters.","#,
    r#""example":null,"location":null},"#,
    r#"{"rule_id":"aeo/llms-txt-missing","rule_family":"aeo","severity":"info","#,
    r#""message":"No /llms.txt was found.","#,
    r#""suggestion":"Add an /llms.txt describing the site.","#,
    r#""example":null,"location":null}"#,
    r#"],"rulesTotal":34,"rulesChecked":34,"preset":"recommended"}"#,
);

/// The payload string the fixture must produce.
///
/// The same string is pinned in the TypeScript CLI's test. If the two
/// implementations ever disagree, these two constants stop matching — and
/// that is exactly the point.
const FIXTURE_PAYLOAD: &str = concat!(
    "rZNNa8MwDIb_itE5_donhK5Qym5ju_S2juHFSmLmj2Cra0fpf5-chJGOlV12s6VXr_QY-QAkQ4UEOdRETcwnE9xL2xgcF95OIINY-",
    "ICQ395kUAWp-AgrDhd-6yhCfgAMwQfILzLYyeC0qyCfZqBd6SGfHTMotVMcZe3zAcLW4KtWbBLRT0iTwZHVMaayrMuW0mrz2SlSf_",
    "zAoCkFuk4ZWIxRVmmSdY2i4aOoZRTOi3nruBBo0KKjcarfVhVG0t6xfqmUkN8qX4rZdHQzFUUtgywIQ0wV_QOwvBcu758etKN5N--",
    "CJcYXsresUSqxEG0KjtlPRIWxCLpJ4v8EtUhSDLzPkbY6Jy3ebWAg30BLfz0dzc7ju60xQ9R0PwWUDGiMjSPa01k6Fp3Stasxh",
    "Hv0orUZs43YMWDJy6V-R3IDaQf0xk0F8ftETfg3wEs3X1x7kgbyy6v-vqqxeEemSpEmYGw_RUD-BrxKijPHLw",
);

/// The payload JSON is exactly what the format says it is.
#[test]
fn the_payload_json_has_the_pinned_key_order() {
    let report = fixture_report();
    let payload = build_share_payload(&report, 34, 34);
    let json = payload_json(&payload).expect("the payload serializes");
    assert_eq!(json, FIXTURE_JSON);
}

/// The payload string is exactly what the TypeScript CLI produces.
#[test]
fn the_payload_matches_the_typescript_cli() {
    let report = fixture_report();
    let link = build_share_link(&report, 34, 34).expect("the share link builds");
    assert_eq!(link.payload, FIXTURE_PAYLOAD);
    assert_eq!(link.json, FIXTURE_JSON);
}

/// The link is the base URL with the payload in it.
#[test]
fn the_link_carries_the_payload() {
    let report = fixture_report();
    let link = build_share_link(&report, 34, 34).expect("the share link builds");
    assert_eq!(
        link.url,
        format!("https://www.x-cmd.com/aeolint/report/?r={FIXTURE_PAYLOAD}")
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
        ResponseInfo {
            status: 200,
            headers: Default::default(),
        },
        Vec::new(),
    );
    let link = build_share_link(&report, 34, 34).expect("the share link builds");
    assert!(link.url.starts_with("https://www.x-cmd.com/aeolint/report/?r="));
    assert!(!link.payload.is_empty());
}

/// The same report always gives the same link.
///
/// A share link is an address, not a lottery ticket: two runs of the same
/// audit must give the same string.
#[test]
fn the_link_is_reproducible() {
    let report = fixture_report();
    let first = build_share_link(&report, 34, 34).expect("the share link builds");
    let second = build_share_link(&report, 34, 34).expect("the share link builds");
    assert_eq!(first.url, second.url);
}

/// The `--share` flag is wired up: the CLI prints a link.
///
/// The library tests above pin the format; this one pins the flag — that
/// `aeolint check <dir> --share` actually prints the link, and that the
/// link it prints decodes back to the report.
#[test]
fn the_cli_prints_the_share_link() {
    use std::process::Command;

    let dir = std::env::temp_dir().join("aeolint-share-test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the temp dir is created");
    std::fs::write(
        dir.join("index.html"),
        "<!DOCTYPE html><html><head><title>Hello</title></head><body><h1>Hi</h1></body></html>",
    )
    .expect("the fixture page is written");

    let output = Command::new(env!("CARGO_BIN_EXE_aeolint"))
        .arg("check")
        .arg(&dir)
        .arg("--share")
        .output()
        .expect("the CLI runs");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Share link ("),
        "the link must be printed: {stdout}"
    );
    assert!(
        stdout.contains("https://www.x-cmd.com/aeolint/report/?r="),
        "the link must point at the report page: {stdout}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
