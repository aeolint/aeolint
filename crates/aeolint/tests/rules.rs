//! Tests for the rules that are fully implemented.

use aeolint::rules::aeo;
use aeolint::rules::common::Doc;
use aeolint::rules::seo;
use aeolint::site::Resources;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn doc(html: &str) -> Doc {
    Doc::new(html)
}

/// Does any finding carry the given rule id?
fn has_rule(findings: &[aeolint::Finding], rule_id: &str) -> bool {
    findings.iter().any(|f| f.rule_id == rule_id)
}

/// Find the first finding with the given rule id.
fn find_rule<'a>(
    findings: &'a [aeolint::Finding],
    rule_id: &str,
) -> Option<&'a aeolint::Finding> {
    findings.iter().find(|f| f.rule_id == rule_id)
}

/// A minimal but complete HTML page.
fn page(title: &str, description: &str, body: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html>
<head>
  <title>{title}</title>
  <meta name="description" content="{description}">
  <link rel="canonical" href="https://example.com/page">
  <meta property="og:title" content="OG title">
  <meta property="og:description" content="OG description">
  <meta property="og:image" content="https://example.com/og.png">
</head>
<body>
  <h1>Main heading</h1>
  {body}
</body>
</html>"#
    )
}

// ---------------------------------------------------------------------------
// SEO-01: title length
// ---------------------------------------------------------------------------

#[test]
fn title_too_short_is_flagged() {
    let d = doc("<html><head><title>Hi</title></head><body></body></html>");
    let findings = seo::title_rule(&d);
    assert!(
        has_rule(&findings, "seo/title-length"),
        "a 2-character title must be flagged: {findings:?}"
    );
}

#[test]
fn title_too_long_is_flagged() {
    let long = "A".repeat(80);
    let d = doc(&format!("<html><head><title>{long}</title></head><body></body></html>"));
    let findings = seo::title_rule(&d);
    assert!(
        has_rule(&findings, "seo/title-length"),
        "an 80-character title must be flagged: {findings:?}"
    );
}

#[test]
fn title_within_range_is_not_flagged() {
    let title = "AEOLint: The all-in-one SEO, AEO and GEO linter";
    let d = doc(&format!(
        "<html><head><title>{title}</title></head><body></body></html>"
    ));
    let findings = seo::title_rule(&d);
    assert!(
        findings.is_empty(),
        "a 49-character title must not be flagged: {findings:?}"
    );
}

#[test]
fn missing_title_is_an_error() {
    let d = doc("<html><head></head><body></body></html>");
    let findings = seo::title_rule(&d);
    let f = find_rule(&findings, "seo/title-missing").expect("missing title must be reported");
    assert_eq!(f.severity, aeolint::Severity::Error);
}

// ---------------------------------------------------------------------------
// SEO-02: description length
// ---------------------------------------------------------------------------

#[test]
fn description_too_short_is_flagged() {
    let d = doc("<html><head><meta name=\"description\" content=\"Short\"></head><body></body></html>");
    let findings = seo::description_rule(&d);
    assert!(
        has_rule(&findings, "seo/description-length"),
        "a 5-character description must be flagged: {findings:?}"
    );
}

#[test]
fn description_too_long_is_flagged() {
    let long = "d".repeat(200);
    let d = doc(&format!(
        "<html><head><meta name=\"description\" content=\"{long}\"></head><body></body></html>"
    ));
    let findings = seo::description_rule(&d);
    assert!(
        has_rule(&findings, "seo/description-length"),
        "a 200-character description must be flagged: {findings:?}"
    );
}

#[test]
fn description_within_range_is_not_flagged() {
    let desc = "AEOLint audits your site for SEO, AEO and GEO in a single pass, with actionable fixes.";
    let d = doc(&format!(
        "<html><head><meta name=\"description\" content=\"{desc}\"></head><body></body></html>"
    ));
    let findings = seo::description_rule(&d);
    assert!(
        findings.is_empty(),
        "a 95-character description must not be flagged: {findings:?}"
    );
}

#[test]
fn missing_description_is_an_error() {
    let d = doc("<html><head></head><body></body></html>");
    let findings = seo::description_rule(&d);
    let f =
        find_rule(&findings, "seo/description-missing").expect("missing description must be reported");
    assert_eq!(f.severity, aeolint::Severity::Error);
}

// ---------------------------------------------------------------------------
// SEO-03: unique h1
// ---------------------------------------------------------------------------

#[test]
fn multiple_h1_is_flagged() {
    let d = doc("<html><body><h1>One</h1><h1>Two</h1></body></html>");
    let findings = seo::h1_rule(&d);
    assert!(
        has_rule(&findings, "seo/h1-multiple"),
        "two h1 elements must be flagged: {findings:?}"
    );
}

#[test]
fn single_h1_is_not_flagged() {
    let d = doc("<html><body><h1>Only one</h1></body></html>");
    let findings = seo::h1_rule(&d);
    assert!(
        findings.is_empty(),
        "a single h1 must not be flagged: {findings:?}"
    );
}

#[test]
fn missing_h1_is_flagged() {
    let d = doc("<html><body><p>No heading here.</p></body></html>");
    let findings = seo::h1_rule(&d);
    assert!(
        has_rule(&findings, "seo/h1-missing"),
        "a page without h1 must be flagged: {findings:?}"
    );
}

// ---------------------------------------------------------------------------
// SEO-04: heading order
// ---------------------------------------------------------------------------

#[test]
fn skipped_heading_level_is_flagged() {
    let d = doc("<html><body><h1>Top</h1><h3>Skipped</h3></body></html>");
    let findings = seo::heading_order_rule(&d);
    assert!(
        has_rule(&findings, "seo/heading-order"),
        "an h1 -> h3 jump must be flagged: {findings:?}"
    );
}

#[test]
fn consecutive_heading_levels_are_not_flagged() {
    let d = doc("<html><body><h1>Top</h1><h2>Second</h2><h3>Third</h3></body></html>");
    let findings = seo::heading_order_rule(&d);
    assert!(
        findings.is_empty(),
        "consecutive heading levels must not be flagged: {findings:?}"
    );
}

// ---------------------------------------------------------------------------
// SEO-05: canonical
// ---------------------------------------------------------------------------

#[test]
fn missing_canonical_is_flagged() {
    let d = doc("<html><head><title>T</title></head><body></body></html>");
    let findings = seo::canonical_rule(&d);
    let f =
        find_rule(&findings, "seo/canonical-missing").expect("missing canonical must be reported");
    assert_eq!(f.severity, aeolint::Severity::Error);
}

#[test]
fn relative_canonical_is_flagged() {
    let d = doc(
        "<html><head><link rel=\"canonical\" href=\"/page\"></head><body></body></html>",
    );
    let findings = seo::canonical_rule(&d);
    assert!(
        has_rule(&findings, "seo/canonical-invalid"),
        "a relative canonical must be flagged: {findings:?}"
    );
}

#[test]
fn absolute_canonical_is_not_flagged() {
    let d = doc(
        "<html><head><link rel=\"canonical\" href=\"https://example.com/page\"></head><body></body></html>",
    );
    let findings = seo::canonical_rule(&d);
    assert!(
        findings.is_empty(),
        "an absolute canonical must not be flagged: {findings:?}"
    );
}

// ---------------------------------------------------------------------------
// SEO-07: img alt
// ---------------------------------------------------------------------------

#[test]
fn image_without_alt_is_flagged() {
    let d = doc("<html><body><img src=\"a.png\"></body></html>");
    let findings = seo::img_alt_rule(&d);
    let f =
        find_rule(&findings, "seo/img-alt-missing").expect("missing alt must be reported");
    assert_eq!(f.severity, aeolint::Severity::Error);
    assert!(f.message.contains('1'), "the count should be reported: {}", f.message);
}

#[test]
fn image_with_alt_is_not_flagged() {
    let d = doc("<html><body><img src=\"a.png\" alt=\"A chart\"></body></html>");
    let findings = seo::img_alt_rule(&d);
    assert!(
        findings.is_empty(),
        "an image with alt must not be flagged: {findings:?}"
    );
}

#[test]
fn image_with_empty_alt_is_not_flagged() {
    // alt="" is valid for decorative images.
    let d = doc("<html><body><img src=\"a.png\" alt=\"\"></body></html>");
    let findings = seo::img_alt_rule(&d);
    assert!(
        findings.is_empty(),
        "an empty alt is legitimate for decorative images: {findings:?}"
    );
}

// ---------------------------------------------------------------------------
// SEO-08: OpenGraph trio
// ---------------------------------------------------------------------------

#[test]
fn missing_opengraph_tags_are_flagged() {
    let d = doc("<html><head><title>T</title></head><body></body></html>");
    let findings = seo::opengraph_rule(&d);
    let f = find_rule(&findings, "seo/opengraph-missing").expect("og tags must be reported");
    assert!(f.message.contains("og:title"), "all missing tags listed: {}", f.message);
    assert!(f.message.contains("og:description"), "all missing tags listed: {}", f.message);
    assert!(f.message.contains("og:image"), "all missing tags listed: {}", f.message);
}

#[test]
fn complete_opengraph_tags_are_not_flagged() {
    let d = doc(&page(
        "A good title for the page",
        "A good description that is long enough to pass the fifty character check.",
        "<p>Body</p>",
    ));
    let findings = seo::opengraph_rule(&d);
    assert!(
        findings.is_empty(),
        "a complete og trio must not be flagged: {findings:?}"
    );
}

// ---------------------------------------------------------------------------
// AEO-01: AI crawler access
// ---------------------------------------------------------------------------

fn resources_with_robots(robots: &str) -> Resources {
    Resources { robots_txt: Some(robots.to_string()), ..Default::default() }
}

#[test]
fn blocked_ai_crawler_is_flagged() {
    let res = resources_with_robots("User-agent: OAI-SearchBot\nDisallow: /\n");
    let findings = aeo::ai_crawler_rule(&res);
    let f = find_rule(&findings, "aeo/ai-crawler-blocked").expect("blocked crawler must be reported");
    assert_eq!(f.severity, aeolint::Severity::Error);
    assert!(f.message.contains("OAI-SearchBot"), "the bot is named: {}", f.message);
}

#[test]
fn blocked_perplexitybot_is_flagged() {
    let res = resources_with_robots("User-agent: PerplexityBot\nDisallow: /private\n");
    let findings = aeo::ai_crawler_rule(&res);
    let f =
        find_rule(&findings, "aeo/ai-crawler-blocked").expect("blocked crawler must be reported");
    assert!(f.message.contains("PerplexityBot"), "the bot is named: {}", f.message);
}

#[test]
fn allowed_ai_crawlers_are_not_flagged_as_blocked() {
    let res = resources_with_robots(
        "User-agent: OAI-SearchBot\nAllow: /\n\nUser-agent: GPTBot\nAllow: /\n\nUser-agent: ClaudeBot\nAllow: /\n\nUser-agent: PerplexityBot\nAllow: /\n\nUser-agent: Google-Extended\nAllow: /\n",
    );
    let findings = aeo::ai_crawler_rule(&res);
    assert!(
        !has_rule(&findings, "aeo/ai-crawler-blocked"),
        "no crawler may be reported as blocked: {findings:?}"
    );
    assert!(
        !has_rule(&findings, "aeo/ai-crawler-not-allowed"),
        "explicitly allowed crawlers must not be reported: {findings:?}"
    );
}

#[test]
fn missing_robots_is_flagged() {
    let findings = aeo::ai_crawler_rule(&Resources::default());
    assert!(
        has_rule(&findings, "aeo/ai-crawlers-robots-missing"),
        "a missing robots.txt must be reported: {findings:?}"
    );
}

// ---------------------------------------------------------------------------
// AEO-02: llms.txt
// ---------------------------------------------------------------------------

#[test]
fn missing_llms_txt_is_flagged() {
    let findings = aeo::llms_txt_rule(&Resources::default());
    let f = find_rule(&findings, "aeo/llms-txt-missing").expect("missing llms.txt must be reported");
    assert_eq!(f.severity, aeolint::Severity::Warning);
}

#[test]
fn well_formed_llms_txt_is_not_flagged() {
    let res = Resources {
        llms_txt: Some(
            "# AEOLint\n\n> The all-in-one linter for SEO, AEO, and GEO.\n\n## Docs\n- [Start](https://example.com/docs/start): how to install AEOLint.\n- [Rules](https://example.com/docs/rules): the full rule list.\n"
                .to_string(),
        ),
        ..Default::default()
    };
    let findings = aeo::llms_txt_rule(&res);
    assert!(
        findings.is_empty(),
        "a well-formed llms.txt must not be flagged: {findings:?}"
    );
}

#[test]
fn llms_txt_without_title_is_flagged() {
    let res = Resources {
        llms_txt: Some("> A summary.\n\n- [Start](https://example.com/s): desc.\n".to_string()),
        ..Default::default()
    };
    let findings = aeo::llms_txt_rule(&res);
    assert!(
        has_rule(&findings, "aeo/llms-txt-title-missing"),
        "a missing H1 title must be reported: {findings:?}"
    );
}

// ---------------------------------------------------------------------------
// AEO-03: JSON-LD
// ---------------------------------------------------------------------------

#[test]
fn missing_jsonld_is_flagged() {
    let d = doc("<html><head><title>T</title></head><body></body></html>");
    let findings = aeo::json_ld_rule(&d);
    let f = find_rule(&findings, "aeo/jsonld-missing").expect("missing JSON-LD must be reported");
    assert_eq!(f.severity, aeolint::Severity::Warning);
}

#[test]
fn invalid_jsonld_is_flagged() {
    let d = doc(
        "<html><head><script type=\"application/ld+json\">{\"@context\": \"https://schema.org\",}</script></head><body></body></html>",
    );
    let findings = aeo::json_ld_rule(&d);
    let f = find_rule(&findings, "aeo/jsonld-invalid").expect("invalid JSON-LD must be reported");
    assert_eq!(f.severity, aeolint::Severity::Error);
}

#[test]
fn valid_faqpage_jsonld_is_not_flagged() {
    let d = doc(
        r#"<html><head>
<script type="application/ld+json">
{"@context":"https://schema.org","@type":"FAQPage","mainEntity":[{"@type":"Question","name":"What is AEO?"}]}
</script>
</head><body></body></html>"#,
    );
    let findings = aeo::json_ld_rule(&d);
    assert!(
        findings.is_empty(),
        "valid FAQPage JSON-LD must not be flagged: {findings:?}"
    );
}

#[test]
fn jsonld_with_unimportant_type_is_flagged() {
    let d = doc(
        r#"<html><head>
<script type="application/ld+json">
{"@context":"https://schema.org","@type":"BreadcrumbList"}
</script>
</head><body></body></html>"#,
    );
    let findings = aeo::json_ld_rule(&d);
    assert!(
        has_rule(&findings, "aeo/jsonld-type-suboptimal"),
        "an unimportant schema type must be reported: {findings:?}"
    );
}

// ---------------------------------------------------------------------------
// AEO-04: AI content friendliness
// ---------------------------------------------------------------------------

#[test]
fn thin_server_rendered_content_is_flagged() {
    let d = doc("<html><body><h1>Hi</h1><div id=\"root\"></div></body></html>");
    let findings = aeo::ai_friendly_rule(&d);
    assert!(
        has_rule(&findings, "aeo/content-thin"),
        "a client-rendered shell must be reported: {findings:?}"
    );
}

#[test]
fn question_heading_is_recognized() {
    let d = doc(
        "<html><body><h1>What is AEO?</h1><p>TL;DR: AEO is Answer Engine Optimization for AI answers.</p></body></html>",
    );
    let findings = aeo::ai_friendly_rule(&d);
    assert!(
        !has_rule(&findings, "aeo/question-headings-missing"),
        "a What-question heading must be recognized: {findings:?}"
    );
}

#[test]
fn non_question_heading_is_flagged() {
    let d = doc(
        "<html><body><h1>Welcome to our product</h1><p>TL;DR: This is a fairly long first paragraph that explains what the product does in detail for readers.</p></body></html>",
    );
    let findings = aeo::ai_friendly_rule(&d);
    assert!(
        has_rule(&findings, "aeo/question-headings-missing"),
        "a non-question heading must be reported: {findings:?}"
    );
}

#[test]
fn leading_tldr_is_not_flagged() {
    let d = doc(
        "<html><body><h1>What is AEO?</h1><p><strong>TL;DR:</strong> AEO means Answer Engine Optimization, a practice of structuring pages so AI engines can quote them.</p></body></html>",
    );
    let findings = aeo::ai_friendly_rule(&d);
    assert!(
        !has_rule(&findings, "aeo/tldr-missing"),
        "a leading TL;DR must be recognized: {findings:?}"
    );
}
