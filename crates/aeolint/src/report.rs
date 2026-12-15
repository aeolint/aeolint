//! Report rendering: a human-readable terminal report and a JSON report.

use serde::Serialize;
use std::collections::BTreeMap;

use crate::finding::{Finding, Severity};
use crate::score::Score;
use crate::site::Page;

/// The machine-readable audit report (`--json`).
#[derive(Debug, Clone, Serialize)]
pub struct JsonReport {
    /// AEOLint version.
    pub version: String,
    /// The audited URL or path.
    pub target: String,
    /// The preset that was applied.
    pub preset: String,
    /// Overall score, 0-100.
    pub score: u8,
    /// Letter grade.
    pub grade: &'static str,
    /// Counts by severity.
    pub summary: Summary,
    /// The response the audit was run against.
    pub response: ResponseInfo,
    /// All findings.
    pub findings: Vec<Finding>,
}

/// What the server said before the body was even read.
///
/// The header rules (`seo/http-status`, `seo/x-robots-tag`,
/// `seo/link-canonical-conflict`) are decided from these, so the report
/// carries them too — a reader of the JSON should not have to re-fetch the
/// page to know why those findings fired.
#[derive(Debug, Clone, Serialize)]
pub struct ResponseInfo {
    /// The final HTTP status code (after redirects). `0` when unknown.
    pub status: u16,
    /// The response headers, with lowercase names.
    pub headers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub errors: usize,
    pub warnings: usize,
    pub infos: usize,
    pub total: usize,
}

impl JsonReport {
    pub fn new(
        target: String,
        preset: &str,
        score: &Score,
        response: ResponseInfo,
        findings: Vec<Finding>,
    ) -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_string(),
            target,
            preset: preset.to_string(),
            score: score.value,
            grade: score.grade,
            summary: Summary {
                errors: score.errors,
                warnings: score.warnings,
                infos: score.infos,
                total: findings.len(),
            },
            response,
            findings,
        }
    }
}

/// Build the response block of the report from the audited page.
pub fn response_info(page: &Page) -> ResponseInfo {
    ResponseInfo {
        status: page.status,
        headers: page
            .headers
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    }
}

/// Render the human-readable terminal report.
pub fn render_terminal(report: &JsonReport) -> String {
    let mut out = String::new();

    out.push_str("AEOLint — The all-in-one linter for SEO, AEO, and GEO\n");
    out.push_str(&format!(
        "Target: {}\nPreset: {}\n",
        report.target, report.preset
    ));
    if report.response.status != 0 {
        out.push_str(&format!("HTTP status: {}\n", report.response.status));
    }
    out.push('\n');

    // Score line.
    let bar_width = 30usize;
    let filled = ((report.score as usize * bar_width) / 100).min(bar_width);
    let bar = format!("{}{}", "#".repeat(filled), ".".repeat(bar_width - filled));
    out.push_str(&format!(
        "Score: {}/100 (grade {})  [{}]\n",
        report.score, report.grade, bar
    ));
    out.push_str(&format!(
        "Errors: {}  Warnings: {}  Infos: {}\n\n",
        report.summary.errors, report.summary.warnings, report.summary.infos
    ));

    if report.findings.is_empty() {
        out.push_str("No findings. Nice work!\n");
        return out;
    }

    for severity in [Severity::Error, Severity::Warning, Severity::Info] {
        let group: Vec<&Finding> = report
            .findings
            .iter()
            .filter(|f| f.severity == severity)
            .collect();
        if group.is_empty() {
            continue;
        }
        out.push_str(&format!("{} ({}):\n", title_case(severity), group.len()));
        out.push_str(&format!("{}\n", "-".repeat(title_case(severity).len() + 4)));
        for f in group {
            out.push_str(&format!("  [{}] {}\n", f.rule_id, f.message));
            out.push_str(&format!("      fix: {}\n", f.suggestion));
            if let Some(example) = &f.example {
                for line in example.lines() {
                    out.push_str(&format!("      | {}\n", line));
                }
            }
            if let Some(loc) = &f.location {
                out.push_str(&format!("      at: {}\n", loc));
            }
            out.push('\n');
        }
    }

    out
}

/// Capitalize a severity name for display.
fn title_case(s: Severity) -> String {
    let raw = s.as_str();
    let mut chars = raw.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}
