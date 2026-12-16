//! AEOLint — the all-in-one linter for SEO, AEO (Answer Engine Optimization)
//! and GEO (Generative Engine Optimization).
//!
//! The idea is simple: **SEO is the foundation, AEO/GEO is the increment for
//! the AI era.** A page has to be technically sound before an answer engine
//! can do anything useful with it.

pub mod config;
pub mod finding;
pub mod page;
pub mod report;
pub mod rules;
pub mod score;
pub mod site;

pub use config::Config;
pub use finding::{Finding, Preset, Severity};
pub use page::{page_info, PageInfo};
pub use report::JsonReport;
pub use score::Score;
pub use site::{Site, Target};

/// The version of AEOLint.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Audit a site and return the JSON report.
pub fn audit(target: Target, preset: Preset, config: &Config) -> anyhow::Result<JsonReport> {
    let site = Site::load(target)?;
    let doc = rules::common::Doc::new(&site.page.html);
    let findings = rules::run_all(&site, preset, config);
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
    let page_info = page::page_info(&doc, &site);
    Ok(JsonReport::new(
        target_label,
        preset.as_str(),
        &score,
        response,
        page_info,
        findings,
    ))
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
