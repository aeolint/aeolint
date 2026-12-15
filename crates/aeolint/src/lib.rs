//! AEOLint — the all-in-one linter for SEO, AEO (Answer Engine Optimization)
//! and GEO (Generative Engine Optimization).
//!
//! The idea is simple: **SEO is the foundation, AEO/GEO is the increment for
//! the AI era.** A page has to be technically sound before an answer engine
//! can do anything useful with it.

pub mod config;
pub mod finding;
pub mod report;
pub mod rules;
pub mod score;
pub mod site;

pub use config::Config;
pub use finding::{Finding, Preset, Severity};
pub use report::JsonReport;
pub use score::Score;
pub use site::{Site, Target};

/// The version of AEOLint.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Audit a site and return the JSON report.
pub fn audit(target: Target, preset: Preset, config: &Config) -> anyhow::Result<JsonReport> {
    let site = Site::load(target)?;
    let findings = rules::run_all(&site, preset, config);
    let score = score::score(&findings);
    let target_label = match &site.target {
        Target::Url(u) => u.clone(),
        Target::Path(p) => p.display().to_string(),
    };
    let response = report::response_info(&site.page);
    Ok(JsonReport::new(target_label, preset.as_str(), &score, response, findings))
}
