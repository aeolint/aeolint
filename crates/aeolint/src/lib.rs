//! AEOLint — the all-in-one linter for SEO, AEO (Answer Engine Optimization)
//! and GEO (Generative Engine Optimization).
//!
//! The idea is simple: **SEO is the foundation, AEO/GEO is the increment for
//! the AI era.** A page has to be technically sound before an answer engine
//! can do anything useful with it.

pub mod config;
pub mod crawl;
pub mod site_map;
pub mod deflate;
pub mod finding;
pub mod links;
pub mod llms;
pub mod page;
pub mod report;
pub mod rules;
pub mod score;
pub mod share;
pub mod site;

pub use config::Config;
pub use finding::{Finding, Preset, Severity};
pub use llms::extract_llms_links;
pub use page::{page_info, PageInfo};
pub use report::JsonReport;
pub use score::Score;
pub use site::{Site, Target};

/// The version of AEOLint.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The optional inputs a caller can hand to the engine.
///
/// The engine is a **pure function** — it never touches the network. Two of
/// the checks need information the engine cannot work out on its own:
///
/// - `query` — the question the user asked. Whether a page covers it is a
///   judgement about a question the engine was never told.
/// - `link_status` — what came back when the caller fetched each link in
///   llms.txt. Whether a link opens is a fact about the network, and the
///   engine is not allowed to go and look.
///
/// So both are **inputs**: the caller fetches, the engine judges. A rule
/// whose input is missing stays silent rather than guessing — an unchecked
/// link is "not checked", not "unreachable".
///
/// The TypeScript engine has the same shape (`AuditOptions` in
/// `aeolint/sdk/src/types.d.ts`); the two must accept the same inputs and
/// reach the same verdict.
#[derive(Debug, Clone, Default)]
pub struct AuditOptions {
    /// The question the page is supposed to answer.
    pub query: Option<String>,
    /// The HTTP status of each link in llms.txt, keyed by URL.
    pub link_status: Option<std::collections::HashMap<String, u16>>,
}

/// Audit a site and return the JSON report.
pub fn audit(
    target: Target,
    preset: Preset,
    config: &Config,
    opts: &AuditOptions,
) -> anyhow::Result<JsonReport> {
    let site = Site::load(target)?;
    audit_site(&site, preset, config, opts)
}

/// Audit an already-loaded site and return the JSON report.
///
/// Splitting the load from the audit is what lets the CLI check the llms.txt
/// links *before* the rules run: the links come out of the fetched llms.txt,
/// and their statuses are handed to the engine with the rest of the options.
pub fn audit_site(
    site: &Site,
    preset: Preset,
    config: &Config,
    opts: &AuditOptions,
) -> anyhow::Result<JsonReport> {
    let doc = rules::common::Doc::new(&site.page.html);
    let findings = rules::run_all(site, preset, config, opts);
    let score = score::score(&findings);
    let target_label = match &site.target {
        Target::Url(u) => u.clone(),
        // A local directory is reported by its absolute path: a relative
        // path only means something relative to the shell that ran the
        // command, and a report gets read elsewhere. The TypeScript CLI
        // resolves the same way, so the two agree.
        Target::Path(p) => absolute_label(p),
    };
    let response = report::response_info(&site.page);
    let page_info = page::page_info(&doc, site);
    Ok(JsonReport::new(
        target_label,
        preset.as_str(),
        &score,
        response,
        page_info,
        findings,
    ))
}

/// Audit a crawled site: page-level rules on the home page, site-level rules
/// across the whole site.
///
/// The two kinds of findings land in one list and one score — a site with a
/// broken internal link graph is not "fine" just because its home page is
/// clean. But the accounting stays apart: the site block carries its own
/// denominator, so "N of M rules fired" keeps one meaning.
pub fn audit_crawl(
    crawl: &crawl::Crawl,
    preset: Preset,
    config: &Config,
    opts: &AuditOptions,
) -> anyhow::Result<JsonReport> {
    let mut report = audit_site(&crawl.home, preset, config, opts)?;

    let site_findings = rules::run_site(&crawl.map, preset, config);
    let fired = site_findings.len();
    report.findings.extend(site_findings);

    // The score covers everything that fired, so it has to be recomputed.
    let score = score::score(&report.findings);
    report.score = score.value;
    report.grade = score.grade;
    report.summary.errors = score.errors;
    report.summary.warnings = score.warnings;
    report.summary.infos = score.infos;
    report.summary.total = report.findings.len();

    Ok(report.with_site(report::SiteInfo {
        pages: crawl.map.pages.len(),
        checked: rules::site_rules_count(),
        fired,
    }))
}

/// The absolute path of a local target.
///
/// Lexical, not physical: `.` and `..` are resolved, but symlinks are
/// left alone. That is what `path.resolve` does in the TypeScript CLI, and
/// the two have to agree — on macOS `/tmp` is a symlink to `/private/tmp`,
/// and a physical resolution would report a path the other CLI never
/// shows.
///
/// Falls back to the path as given when it cannot be made absolute — the
/// audit already succeeded, so the path exists; this is only about
/// presentation.
fn absolute_label(path: &std::path::Path) -> String {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        match std::env::current_dir() {
            Ok(cwd) => cwd.join(path),
            Err(_) => return path.display().to_string(),
        }
    };
    normalize(&joined).display().to_string()
}

/// Resolve `.` and `..` in a path, lexically.
///
/// `std::fs::canonicalize` would do this too, but it also resolves
/// symlinks — which is exactly what we must not do here.
fn normalize(path: &std::path::Path) -> std::path::PathBuf {
    use std::path::Component;

    let mut out = std::path::PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                // Only pop a real directory name: `..` at the root stays.
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The absolute path of a local target.
///
/// Lexical, not physical: `.` and `..` are resolved, but symlinks are
/// left alone. That is what `path.resolve` does in the TypeScript CLI, and
/// the two have to agree — on macOS `/tmp` is a symlink to `/private/tmp`,
/// and a physical resolution would report a path the other CLI never
/// shows.
///
/// Falls back to the path as given when it cannot be made absolute — the
/// audit already succeeded, so the path exists; this is only about
/// presentation.
fn absolute_label(path: &std::path::Path) -> String {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        match std::env::current_dir() {
            Ok(cwd) => cwd.join(path),
            Err(_) => return path.display().to_string(),
        }
    };
    normalize(&joined).display().to_string()
}

/// Resolve `.` and `..` in a path, lexically.
///
/// `std::fs::canonicalize` would do this too, but it also resolves
/// symlinks — which is exactly what we must not do here.
fn normalize(path: &std::path::Path) -> std::path::PathBuf {
    use std::path::Component;

    let mut out = std::path::PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                // Only pop a real directory name: `..` at the root stays.
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}
