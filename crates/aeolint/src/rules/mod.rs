//! The rule layer: two families, one rule per function, one uniform `Finding`.

pub mod aeo;
pub mod common;
pub mod seo;
pub mod site;

use crate::config::Config;
use crate::finding::{Finding, Preset};
use crate::site::Site;
use crate::AuditOptions;

/// Every rule the engine implements, in execution order (SEO first, then AEO).
///
/// This mirrors the `RULES` registry of the TypeScript engine
/// (`aeolint/sdk/src/index.ts`) — the same ids, the same order, the same
/// families. The ids are the reconciliation contract between the two
/// engines; the order is what makes "rules fired out of rules total"
/// mean the same thing on both sides.
///
/// The list is asserted against the rule literals in `seo.rs` / `aeo.rs`
/// by a test, so it cannot silently drift away from the code that
/// actually fires the rules.
pub const RULES: &[(&str, &str)] = &[
    // ---- SEO family: the traditional technical foundation ----
    ("seo/title-missing", seo::FAMILY),
    ("seo/title-length", seo::FAMILY),
    ("seo/description-missing", seo::FAMILY),
    ("seo/description-length", seo::FAMILY),
    ("seo/h1-missing", seo::FAMILY),
    ("seo/h1-multiple", seo::FAMILY),
    ("seo/heading-order", seo::FAMILY),
    ("seo/canonical-missing", seo::FAMILY),
    ("seo/canonical-invalid", seo::FAMILY),
    ("seo/robots-missing", seo::FAMILY),
    ("seo/sitemap-missing", seo::FAMILY),
    ("seo/img-alt-missing", seo::FAMILY),
    ("seo/opengraph-missing", seo::FAMILY),
    ("seo/http-status", seo::FAMILY),
    ("seo/x-robots-tag", seo::FAMILY),
    ("seo/link-canonical-conflict", seo::FAMILY),
    ("seo/opengraph-image-svg", seo::FAMILY),
    ("seo/opengraph-url-mismatch", seo::FAMILY),
    ("seo/twitter-card-missing", seo::FAMILY),
    // ---- AEO / GEO family: the increment for the AI era ----
    ("aeo/ai-crawler-blocked", aeo::FAMILY),
    ("aeo/ai-crawler-not-allowed", aeo::FAMILY),
    ("aeo/ai-crawlers-robots-missing", aeo::FAMILY),
    ("aeo/llms-txt-missing", aeo::FAMILY),
    ("aeo/llms-txt-empty", aeo::FAMILY),
    ("aeo/llms-txt-title-missing", aeo::FAMILY),
    ("aeo/llms-txt-summary-missing", aeo::FAMILY),
    ("aeo/llms-txt-links-missing", aeo::FAMILY),
    ("aeo/llms-txt-link-format", aeo::FAMILY),
    ("aeo/jsonld-missing", aeo::FAMILY),
    ("aeo/jsonld-invalid", aeo::FAMILY),
    ("aeo/jsonld-type-suboptimal", aeo::FAMILY),
    ("aeo/content-thin", aeo::FAMILY),
    ("aeo/question-headings-missing", aeo::FAMILY),
    ("aeo/tldr-missing", aeo::FAMILY),
    ("aeo/answer-first-missing", aeo::FAMILY),
    ("aeo/llms-txt-link-unreachable", aeo::FAMILY),
    ("aeo/llms-full-txt-missing", aeo::FAMILY),
    ("aeo/llms-full-txt-empty", aeo::FAMILY),
    ("aeo/query-coverage-missing", aeo::FAMILY),
];

/// The number of rules in a family.
pub fn rules_in_family(family: &str) -> usize {
    RULES.iter().filter(|(_, f)| *f == family).count()
}

/// The number of rules a preset actually runs.
///
/// Mirrors the TypeScript engine's `rulesForPreset`: `recommended` runs
/// everything, `seo` and `aeo` run one family each.
pub fn rules_for_preset(preset: Preset) -> usize {
    match preset {
        Preset::Recommended => RULES.len(),
        Preset::Seo => rules_in_family(seo::FAMILY),
        Preset::Aeo => rules_in_family(aeo::FAMILY),
    }
}

/// The site-level rules, in execution order.
///
/// They live in their own registry because they have their own denominator:
/// a page audit runs 39 rules, a site scan runs those 39 **plus** these.
/// Mixing them into one list would make "N of M rules fired" mean different
/// things depending on what was scanned.
pub const SITE_RULES: &[(&str, &str)] = &[
    // ---- the internal link graph: reachability, not authority ----
    ("site/orphan-page", site::FAMILY),
    ("site/unreachable-page", site::FAMILY),
    ("site/deep-page", site::FAMILY),
    ("site/hub-page", site::FAMILY),
    // ---- the sitemap has to match the site ----
    ("site/sitemap-noindex", site::FAMILY),
    ("site/sitemap-dead-url", site::FAMILY),
    ("site/sitemap-unlisted", site::FAMILY),
    // ---- per page, but only knowable across the site ----
    ("site/soft-404", site::FAMILY),
    ("site/redirect-chain", site::FAMILY),
    ("site/canonical-invalid-target", site::FAMILY),
    ("site/canonical-noindex-conflict", site::FAMILY),
    ("site/hreflang-not-self-referencing", site::FAMILY),
    ("site/duplicate-title", site::FAMILY),
    ("site/duplicate-description", site::FAMILY),
    ("site/url-variant-duplicate", site::FAMILY),
    ("site/robots-syntax", site::FAMILY),
];

/// How many site-level rules there are.
pub fn site_rules_count() -> usize {
    SITE_RULES.len()
}

/// Run the site-level rules against a crawled site.
///
/// They only run under the `recommended` preset: they need the whole site
/// as input, and they belong to neither the `seo` nor the `aeo` family.
pub fn run_site(
    map: &crate::site_map::SiteMap,
    preset: Preset,
    config: &Config,
) -> Vec<Finding> {
    if !config.family_enabled(site::FAMILY, preset) {
        return Vec::new();
    }
    let mut findings = site::run(map);
    findings.retain(|f| config.rule_enabled(&f.rule_id));
    for f in findings.iter_mut() {
        if let Some(sev) = config.severity_override(&f.rule_id) {
            f.severity = sev;
        }
    }
    findings
}

/// Every rule the engine implements, in execution order (SEO first, then AEO).
///
/// This mirrors the `RULES` registry of the TypeScript engine
/// (`aeolint/sdk/src/index.ts`) — the same ids, the same order, the same
/// families. The ids are the reconciliation contract between the two
/// engines; the order is what makes "rules fired out of rules total"
/// mean the same thing on both sides.
///
/// The list is asserted against the rule literals in `seo.rs` / `aeo.rs`
/// by a test, so it cannot silently drift away from the code that
/// actually fires the rules.
pub const RULES: &[(&str, &str)] = &[
    // ---- SEO family: the traditional technical foundation ----
    ("seo/title-missing", seo::FAMILY),
    ("seo/title-length", seo::FAMILY),
    ("seo/description-missing", seo::FAMILY),
    ("seo/description-length", seo::FAMILY),
    ("seo/h1-missing", seo::FAMILY),
    ("seo/h1-multiple", seo::FAMILY),
    ("seo/heading-order", seo::FAMILY),
    ("seo/canonical-missing", seo::FAMILY),
    ("seo/canonical-invalid", seo::FAMILY),
    ("seo/robots-missing", seo::FAMILY),
    ("seo/sitemap-missing", seo::FAMILY),
    ("seo/img-alt-missing", seo::FAMILY),
    ("seo/opengraph-missing", seo::FAMILY),
    ("seo/http-status", seo::FAMILY),
    ("seo/x-robots-tag", seo::FAMILY),
    ("seo/link-canonical-conflict", seo::FAMILY),
    ("seo/opengraph-image-svg", seo::FAMILY),
    ("seo/opengraph-url-mismatch", seo::FAMILY),
    ("seo/twitter-card-missing", seo::FAMILY),
    // ---- AEO / GEO family: the increment for the AI era ----
    ("aeo/ai-crawler-blocked", aeo::FAMILY),
    ("aeo/ai-crawler-not-allowed", aeo::FAMILY),
    ("aeo/ai-crawlers-robots-missing", aeo::FAMILY),
    ("aeo/llms-txt-missing", aeo::FAMILY),
    ("aeo/llms-txt-empty", aeo::FAMILY),
    ("aeo/llms-txt-title-missing", aeo::FAMILY),
    ("aeo/llms-txt-summary-missing", aeo::FAMILY),
    ("aeo/llms-txt-links-missing", aeo::FAMILY),
    ("aeo/llms-txt-link-format", aeo::FAMILY),
    ("aeo/jsonld-missing", aeo::FAMILY),
    ("aeo/jsonld-invalid", aeo::FAMILY),
    ("aeo/jsonld-type-suboptimal", aeo::FAMILY),
    ("aeo/content-thin", aeo::FAMILY),
    ("aeo/question-headings-missing", aeo::FAMILY),
    ("aeo/tldr-missing", aeo::FAMILY),
];

/// The number of rules in a family.
pub fn rules_in_family(family: &str) -> usize {
    RULES.iter().filter(|(_, f)| *f == family).count()
}

/// The number of rules a preset actually runs.
///
/// Mirrors the TypeScript engine's `rulesForPreset`: `recommended` runs
/// everything, `seo` and `aeo` run one family each.
pub fn rules_for_preset(preset: Preset) -> usize {
    match preset {
        Preset::Recommended => RULES.len(),
        Preset::Seo => rules_in_family(seo::FAMILY),
        Preset::Aeo => rules_in_family(aeo::FAMILY),
    }
}

/// Run the rule set against a site and return all findings.
///
/// The `opts` carry the two things the engine cannot work out on its own:
/// the question the user asked, and the outcome of the link check the caller
/// performed. Both are absent in the common case, and the rules that read
/// them stay quiet.
pub fn run_all(
    site: &Site,
    preset: Preset,
    config: &Config,
    opts: &AuditOptions,
) -> Vec<Finding> {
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
        findings.extend(aeo::run(&doc, &site.resources, opts));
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
