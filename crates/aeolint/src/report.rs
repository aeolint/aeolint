//! Report rendering: a human-readable terminal report and a JSON report.

use serde::Serialize;
use std::collections::BTreeMap;

use crate::finding::{Finding, Severity};
use crate::page::PageInfo;
use crate::score::Score;
use crate::site::Page;

/// The machine-readable audit report (`--json`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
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
    /// 各类命中数
    pub counts: Counts,
    /// 这一族一共有多少条规则。
    pub rules_total: usize,
    /// 实际跑了多少条。
    pub rules_checked: usize,
    /// The response the audit was run against.
    pub response: ResponseInfo,
    /// What page was audited — the basics of the document itself.
    pub page: PageInfo,
    /// All findings.
    pub findings: Vec<Finding>,
    /// 站点级扫描的账 —— 单页审计时没有这一块。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<SiteInfo>,
    /// 词面层的账 —— 只有给了 query、并且跑了词面层才有这一块。
    #[cfg(feature = "lexical")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lexical: Option<LexicalInfo>,
}

/// 词面层的账。
///
/// 这一块只在**原生 CLI** 里出现：词面层要索引，索引要词典与 mmap，
/// 那三样东西进不了 wasm，公开版的 wasm 引擎里没有这一层。
/// 所以两个 CLI 的 `--json` 在「不带 query 的整站扫描」上逐字一致，
/// 带了 query 就只有原生 CLI 多这一块 —— 这是能力的有无，不是形状的分歧。
#[cfg(feature = "lexical")]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LexicalInfo {
    /// 索引里有多少页。
    pub pages: usize,
    /// 词面规则一共多少条。
    pub checked: usize,
    /// 其中命中了多少条。
    pub fired: usize,
    /// 每条 query 的结果：谁被检索到、命中了哪些词、缺哪些词。
    pub queries: Vec<crate::lexical::QueryOutcome>,
}

/// 站点级扫描的账。
///
/// 为什么要单独一块：站点级规则有**自己的分母**。
/// 页面级是 39 条，站点级是另外 17 条 —— 混进一个分母，
/// 「N of M rules fired」就会随扫的是整站还是单页而变意思。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteInfo {
    /// 抓了多少页。
    pub pages: usize,
    /// 站点级规则一共多少条。
    pub checked: usize,
    /// 其中命中了多少条。
    pub fired: usize,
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

/// 各类命中的数量。
///
/// 字段名与 TypeScript 引擎一致（`error` / `warning` / `info`）——
/// 两个 CLI 的 `--json` 输出必须是同一个形状，接 JSON 的脚本才不用写两套。
/// 合计数不单独给：`findings.length` 就是它。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub error: usize,
    pub warning: usize,
    pub info: usize,
}

impl JsonReport {
    pub fn new(
        target: String,
        preset: &str,
        score: &Score,
        rules_total: usize,
        rules_checked: usize,
        response: ResponseInfo,
        page: PageInfo,
        findings: Vec<Finding>,
    ) -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_string(),
            target,
            preset: preset.to_string(),
            score: score.value,
            grade: score.grade,
            counts: Counts {
                error: score.errors,
                warning: score.warnings,
                info: score.infos,
            },
            rules_total,
            rules_checked,
            response,
            page,
            findings,
            site: None,
            #[cfg(feature = "lexical")]
            lexical: None,
        }
    }

    /// Attach the site-level accounting.
    pub fn with_site(mut self, info: SiteInfo) -> Self {
        self.site = Some(info);
        self
    }

    /// Attach the lexical accounting.
    #[cfg(feature = "lexical")]
    pub fn with_lexical(mut self, info: LexicalInfo) -> Self {
        self.lexical = Some(info);
        self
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
        report.counts.error, report.counts.warning, report.counts.info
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

    #[cfg(feature = "lexical")]
    if let Some(lexical) = &report.lexical {
        out.push_str(&render_lexical_terminal(lexical));
    }

    out
}

/// The lexical section of the terminal report.
#[cfg(feature = "lexical")]
fn render_lexical_terminal(lexical: &LexicalInfo) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Queries ({} pages indexed, {} of {} lexical rules fired):\n",
        lexical.pages, lexical.fired, lexical.checked
    ));
    out.push_str(&format!("{}\n", "-".repeat(40)));
    for q in &lexical.queries {
        out.push_str(&format!("  \"{}\"\n", q.query));
        if !q.expansion.is_empty() {
            out.push_str(&format!(
                "      扩展词（站内共现，只影响排序）: {}\n",
                q.expansion.join(", ")
            ));
        }
        if q.hits.is_empty() {
            out.push_str("      no page matched\n\n");
            continue;
        }
        for hit in &q.hits {
            let matched = if hit.matched.is_empty() {
                "none".to_string()
            } else {
                hit.matched.join(", ")
            };
            let missing = if hit.missing.is_empty() {
                "none".to_string()
            } else {
                hit.missing.join(", ")
            };
            out.push_str(&format!(
                "      {}. {}  score {:.2}  matched: {}  missing: {}\n",
                hit.rank, hit.url, hit.score, matched, missing
            ));
        }
        if q.contested {
            out.push_str(&format!(
                "      contested by {} pages\n",
                q.contenders.len()
            ));
        }
        out.push('\n');
    }
    out
}

/// Render the Markdown report (`--markdown`).
///
/// This is the **agent-facing** report: the whole point is that somebody
/// can paste the output into their own agent session and have it act on the
/// findings without re-reading the JSON.
///
/// The format is fixed and mirrored byte for byte by the TypeScript CLI
/// (`src/report.js` in `aeolint/cli`). Two implementations, one product —
/// the same audit must read the same to a machine and to a human.
///
/// The shape:
///
/// ```text
/// # AEOLint report — <target>
///
/// Score 88/100 (B) · 16 of 31 rules fired · Errors 3 · Warnings 4 · Infos 9
///
/// ## Errors (3)
///
/// - **seo/description-missing** — The page has no meta description.
///   - Fix: Add a <meta name="description"> of 50-160 characters.
///   - Location: head > meta[name=description]
///   - Example: <meta name="description" content="...">
/// ```
///
/// The optional `Fix` / `Location` / `Example` lines are omitted entirely
/// when the finding has no such value — a line saying `none` is noise, and
/// an agent reading the brief should not have to special-case it.
pub fn render_markdown(report: &JsonReport) -> String {
    let mut out = String::new();

    out.push_str(&format!("# AEOLint report — {}\n\n", report.target));
    out.push_str(&format!(
        "Score {}/100 ({}) · {} of {} rules fired · Errors {} · Warnings {} · Infos {}\n",
        report.score,
        report.grade,
        report.findings.len(),
        report.rules_total,
        report.counts.error,
        report.counts.warning,
        report.counts.info,
    ));
    if let Some(site) = &report.site {
        out.push_str(&format!(
            "Site: {} pages crawled · {} of {} site rules fired\n",
            site.pages, site.fired, site.checked
        ));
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
        out.push_str(&format!(
            "\n## {} ({})\n\n",
            severity_plural(severity),
            group.len()
        ));
        for f in group {
            out.push_str(&format!("- **{}** — {}\n", f.rule_id, f.message));
            if !f.suggestion.is_empty() {
                out.push_str(&format!("  - Fix: {}\n", f.suggestion));
            }
            if let Some(loc) = &f.location {
                out.push_str(&format!("  - Location: {}\n", loc));
            }
            if let Some(example) = &f.example {
                out.push_str(&format!("  - Example: {}\n", one_line(example)));
            }
        }
    }

    #[cfg(feature = "lexical")]
    if let Some(lexical) = &report.lexical {
        out.push_str(&render_lexical_markdown(lexical));
    }

    out
}

/// The lexical section of the Markdown brief.
///
/// 每条 query 一小节：命中了哪些页、命中了哪些词、缺哪些词。
/// 这是「指定 query，expect 返回页面（kw）」在人读的那一面。
#[cfg(feature = "lexical")]
fn render_lexical_markdown(lexical: &LexicalInfo) -> String {
    let mut out = String::new();
    out.push_str("\n## Queries\n\n");
    for q in &lexical.queries {
        let status = match q.status {
            crate::lexical::QueryStatus::Full => "covered",
            crate::lexical::QueryStatus::Partial => "partly covered",
            crate::lexical::QueryStatus::Miss => "not covered",
        };
        out.push_str(&format!("### \"{}\" — {status}\n\n", q.query));
        if !q.expansion.is_empty() {
            out.push_str(&format!(
                "- 扩展词（站内共现，只影响排序）: {}\n",
                q.expansion.join(", ")
            ));
        }
        if q.hits.is_empty() {
            out.push_str("- No page on the site matched.\n\n");
            continue;
        }
        for hit in &q.hits {
            let matched = if hit.matched.is_empty() {
                "none".to_string()
            } else {
                hit.matched.join(", ")
            };
            let missing = if hit.missing.is_empty() {
                "none".to_string()
            } else {
                hit.missing.join(", ")
            };
            let weak = if hit.weak.is_empty() {
                String::new()
            } else {
                format!(" — weak: {}", hit.weak.join(", "))
            };
            out.push_str(&format!(
                "- {}. {} — score {:.2} — matched: {matched} — missing: {missing}{weak}\n",
                hit.rank, hit.url, hit.score
            ));
        }
        if q.contested {
            out.push_str(&format!(
                "- Contested: {} pages compete for this query.\n",
                q.contenders.len()
            ));
        }
        out.push('\n');
    }
    out
}

/// Collapse a multi-line example into a single line.
///
/// The Markdown report gives every detail exactly one line, so an example
/// that spans several lines (a block of meta tags, say) has to fit on one.
/// Newlines become the two characters `\n` — a literal escape, not a real
/// break — so the original structure is still recoverable by whoever reads
/// it. The TypeScript side does the same thing, character for character.
fn one_line(text: &str) -> String {
    // A Windows line ending is one break, not two — so it is folded first,
    // and the leftover lone breaks go in one pass.
    text.replace("\r\n", "\n").replace(['\n', '\r'], "\\n")
}

/// The section heading for a severity: `Errors`, `Warnings`, `Infos`.
///
/// The Markdown report uses the plural form as the section title, because
/// the heading introduces a list of things. The terminal report uses the
/// singular (`Error (3):`) because it is a label on a count.
fn severity_plural(s: Severity) -> &'static str {
    match s {
        Severity::Error => "Errors",
        Severity::Warning => "Warnings",
        Severity::Info => "Infos",
    }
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
