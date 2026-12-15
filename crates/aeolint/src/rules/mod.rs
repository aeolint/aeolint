//! The rule layer: two families, one rule per function, one uniform `Finding`.

pub mod aeo;
pub mod common;
pub mod seo;

use crate::config::Config;
use crate::finding::{Finding, Preset};
use crate::site::Site;

/// Run the rule set against a site and return all findings.
pub fn run_all(site: &Site, preset: Preset, config: &Config) -> Vec<Finding> {
    let doc = common::Doc::new(&site.page.html);
    let mut findings = Vec::new();

    if config.family_enabled(seo::FAMILY, preset) {
        findings.extend(seo::run(
            &doc,
            &site.page,
            site.resources.has_robots_content(),
            site.resources.has_sitemap_content(),
        ));
    }

    if config.family_enabled(aeo::FAMILY, preset) {
        findings.extend(aeo::run(&doc, &site.resources));
    }

    // Apply per-rule enable/disable and severity overrides from the config.
    findings.retain(|f| config.rule_enabled(&f.rule_id));
    for f in findings.iter_mut() {
        if let Some(sev) = config.severity_override(&f.rule_id) {
            f.severity = sev;
        }
    }

    findings
}
