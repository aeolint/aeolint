//! The Markdown report (`--markdown`) — the agent-facing brief.
//!
//! The format is a contract: the TypeScript CLI (`aeolint/cli`) renders the
//! same bytes for the same audit, and an agent that learned to read one
//! brief can read the other. These tests pin the format down exactly — a
//! character-level change here is a change to what every agent downstream
//! sees.
//!
//! The TypeScript side has the mirror-image test in
//! `aeolint/cli/test/cli.test.js`; the expected strings are the same.

use aeolint::finding::{Finding, Preset, Severity};
use aeolint::page::PageInfo;
use aeolint::report::{render_markdown, Counts, JsonReport, ResponseInfo};
use aeolint::rules::rules_for_preset;

/// A report with a fixed shape, so the expected Markdown is stable.
fn report() -> JsonReport {
    JsonReport {
        version: "0.1.0".to_string(),
        target: "https://example.com".to_string(),
        preset: "recommended".to_string(),
        score: 88,
        grade: "B",
        counts: Counts {
            error: 1,
            warning: 0,
            info: 0,
        },
        rules_total: 48,
        rules_checked: 48,
        response: ResponseInfo {
            status: 200,
            headers: Default::default(),
        },
        page: PageInfo {
            url: "https://example.com".to_string(),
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
        findings: vec![
            Finding::new(
                "seo/description-missing",
                "seo",
                Severity::Error,
                "The page has no meta description.",
                "Add a <meta name=\"description\"> of 50-160 characters.",
            )
            .with_location("head > meta[name=description]")
            .with_example(
                "<meta name=\"description\" content=\"A concise 50-160 character summary of this page.\">",
            ),
        ],
        site: None,
        lexical: None,
    }
}

/// The brief for the report above, character for character.
const EXPECTED: &str = "\
# AEOLint report — https://example.com

Score 88/100 (B) · 1 of 48 rules fired · Errors 1 · Warnings 0 · Infos 0

## Errors (1)

- **seo/description-missing** — The page has no meta description.
  - Fix: Add a <meta name=\"description\"> of 50-160 characters.
  - Location: head > meta[name=description]
  - Example: <meta name=\"description\" content=\"A concise 50-160 character summary of this page.\">
";

#[test]
fn the_brief_has_the_agreed_shape() {
    let md = render_markdown(&report());
    assert_eq!(md, EXPECTED);
}

#[test]
fn the_brief_opens_with_the_target_and_the_score() {
    let md = render_markdown(&report());
    let mut lines = md.lines();
    assert_eq!(lines.next().unwrap(), "# AEOLint report — https://example.com");
    assert_eq!(lines.next().unwrap(), "");
    assert_eq!(
        lines.next().unwrap(),
        "Score 88/100 (B) · 1 of 48 rules fired · Errors 1 · Warnings 0 · Infos 0"
    );
}

#[test]
fn the_sections_come_in_error_warning_info_order() {
    let mut r = report();
    r.findings = vec![
        Finding::new("aeo/tldr-missing", "aeo", Severity::Info, "info one.", "fix."),
        Finding::new("seo/title-length", "seo", Severity::Warning, "warning one.", "fix."),
        Finding::new("seo/title-missing", "seo", Severity::Error, "error one.", "fix."),
    ];
    let md = render_markdown(&r);

    let errors = md.find("## Errors").unwrap();
    let warnings = md.find("## Warnings").unwrap();
    let infos = md.find("## Infos").unwrap();
    assert!(errors < warnings, "errors must come first: {md}");
    assert!(warnings < infos, "warnings must come before infos: {md}");
}

#[test]
fn a_missing_detail_omits_its_line_entirely() {
    let mut r = report();
    r.findings = vec![Finding::new(
        "seo/title-missing",
        "seo",
        Severity::Error,
        "The page has no <title> element.",
        "Add a unique <title> of 10-60 characters.",
    )];
    let md = render_markdown(&r);

    // The fix is there; the location and the example are not.
    assert!(md.contains("  - Fix: Add a unique <title> of 10-60 characters.\n"));
    assert!(!md.contains("Location:"));
    assert!(!md.contains("Example:"));
    // And certainly no "none" placeholders.
    assert!(!md.contains("none"));
}

#[test]
fn a_multi_line_example_is_collapsed_onto_one_line() {
    let mut r = report();
    r.findings = vec![Finding::new(
        "seo/opengraph-missing",
        "seo",
        Severity::Warning,
        "Missing OpenGraph meta tag(s).",
        "Add all three.",
    )
    .with_example("<meta property=\"og:title\" content=\"...\">\n<meta property=\"og:image\" content=\"...\">")];
    let md = render_markdown(&r);

    // One line, with the newline turned into a literal escape.
    let line = md
        .lines()
        .find(|l| l.starts_with("  - Example:"))
        .expect("the example line");
    assert_eq!(
        line,
        "  - Example: <meta property=\"og:title\" content=\"...\">\\n<meta property=\"og:image\" content=\"...\">"
    );
}

#[test]
fn a_report_without_findings_has_no_sections() {
    let mut r = report();
    r.findings = Vec::new();
    r.counts = Counts {
        error: 0,
        warning: 0,
        info: 0,
    };
    r.score = 100;
    r.grade = "A";

    let md = render_markdown(&r);
    assert_eq!(
        md,
        "# AEOLint report — https://example.com\n\n\
         Score 100/100 (A) · 0 of 48 rules fired · Errors 0 · Warnings 0 · Infos 0\n"
    );
    assert!(!md.contains("## Errors"));
    assert!(!md.contains("## Warnings"));
    assert!(!md.contains("## Infos"));
}

#[test]
fn the_rule_registry_covers_every_rule_the_engine_can_fire() {
    // The registry is what "of N rules fired" counts against. If a rule
    // exists in the engine but is missing from the registry, the denominator
    // would be wrong — and the TypeScript side would disagree.
    let src = include_str!("../src/rules/seo.rs").to_string()
        + include_str!("../src/rules/aeo.rs");
    let mut declared = std::collections::BTreeSet::new();
    for line in src.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix('"') {
            if let Some(end) = rest.find('"') {
                let id = &rest[..end];
                if id.starts_with("seo/") || id.starts_with("aeo/") {
                    declared.insert(id.to_string());
                }
            }
        }
    }

    let registered: std::collections::BTreeSet<String> = aeolint::rules::RULES
        .iter()
        .map(|(id, _)| id.to_string())
        .collect();

    let missing: Vec<_> = declared.difference(&registered).collect();
    let extra: Vec<_> = registered.difference(&declared).collect();
    assert!(missing.is_empty(), "rules missing from the registry: {missing:?}");
    assert!(extra.is_empty(), "rules in the registry but not in the engine: {extra:?}");
}

#[test]
fn the_rule_totals_match_the_presets() {
    // The TypeScript engine's `rulesForPreset` — the two must agree.
    assert_eq!(rules_for_preset(Preset::Recommended), 48);
    assert_eq!(rules_for_preset(Preset::Seo), 27);
    assert_eq!(rules_for_preset(Preset::Aeo), 21);
}

#[test]
fn a_local_target_is_reported_by_its_absolute_path() {
    let dir = std::env::temp_dir().join("aeolint-markdown-test");
    std::fs::create_dir_all(&dir).expect("create the test directory");
    let target = dir.join("site");
    std::fs::create_dir_all(&target).expect("create the site directory");
    std::fs::write(
        target.join("index.html"),
        "<!DOCTYPE html><html><head><title>Hello there</title></head><body><h1>x</h1></body></html>",
    )
    .expect("write the page");

    let report = aeolint::audit(
        aeolint::Target::Path(target.clone()),
        Preset::Recommended,
        &aeolint::Config::default(),
        &aeolint::AuditOptions::default(),
    )
    .expect("the audit should succeed");

    // The label is absolute ...
    assert!(
        report.target.starts_with('/'),
        "a local target must be reported by an absolute path: {}",
        report.target
    );
    // ... and it is the *lexical* absolute path, symlinks left alone.
    // `canonicalize` would turn `/tmp` into `/private/tmp` on macOS, and
    // the TypeScript CLI (which uses `path.resolve`) never does that.
    assert!(
        !report.target.contains("/private/"),
        "the path must not be resolved through symlinks: {}",
        report.target
    );

    std::fs::remove_dir_all(&dir).ok();
}
