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
fn blocked_search_citation_crawler_is_an_error() {
    let res = resources_with_robots("User-agent: OAI-SearchBot\nDisallow: /\n");
    let findings = aeo::ai_crawler_rule(&res);
    let f = find_rule(&findings, "aeo/ai-crawler-blocked").expect("blocked crawler must be reported");
    // Blocking a search-citation crawler removes the site from AI answers.
    assert_eq!(f.severity, aeolint::Severity::Error);
    assert!(f.message.contains("OAI-SearchBot"), "the bot is named: {}", f.message);
    assert!(
        f.message.contains("search-citation"),
        "the class is named: {}",
        f.message
    );
}

#[test]
fn blocked_training_crawler_is_only_a_warning() {
    let res = resources_with_robots("User-agent: GPTBot\nDisallow: /\n");
    let findings = aeo::ai_crawler_rule(&res);
    let f = find_rule(&findings, "aeo/ai-crawler-blocked").expect("blocked crawler must be reported");
    // Blocking a training crawler is the site's own choice.
    assert_eq!(f.severity, aeolint::Severity::Warning);
    assert!(f.message.contains("GPTBot"), "the bot is named: {}", f.message);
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
fn user_triggered_crawlers_are_never_reported() {
    // They fetch a page because a human asked for it, and they do not read
    // robots.txt — a rule about them would be advice you cannot act on in
    // that file.
    for bot in ["ChatGPT-User", "Claude-User", "Perplexity-User"] {
        let res = resources_with_robots(&format!("User-agent: {bot}\nDisallow: /\n"));
        let findings = aeo::ai_crawler_rule(&res);
        assert!(
            !findings.iter().any(|f| f.message.contains(bot)),
            "a user-triggered crawler must never be reported: {findings:?}"
        );
    }
}

#[test]
fn allowed_ai_crawlers_are_not_flagged_as_blocked() {
    let res = resources_with_robots(
        "User-agent: OAI-SearchBot\nAllow: /\n\nUser-agent: Claude-SearchBot\nAllow: /\n\nUser-agent: PerplexityBot\nAllow: /\n\nUser-agent: GPTBot\nAllow: /\n\nUser-agent: ClaudeBot\nAllow: /\n\nUser-agent: Google-Extended\nAllow: /\n\nUser-agent: CCBot\nAllow: /\n\nUser-agent: Bytespider\nAllow: /\n",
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
fn every_robots_governed_crawler_is_reported_when_it_has_no_group() {
    let res = resources_with_robots("User-agent: *\nAllow: /\n");
    let findings = aeo::ai_crawler_rule(&res);
    let count = findings
        .iter()
        .filter(|f| f.rule_id == "aeo/ai-crawler-not-allowed")
        .count();
    assert_eq!(
        count,
        aeo::ROBOTS_GOVERNED_CRAWLERS.len(),
        "one report per robots.txt-governed crawler: {findings:?}"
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
    // A missing llms.txt is informational: the 29-site audit found no
    // correlation with AI citation rate.
    assert_eq!(f.severity, aeolint::Severity::Info);
}

#[test]
fn empty_llms_txt_is_a_warning() {
    let res = Resources { llms_txt: Some("   \n  ".to_string()), ..Default::default() };
    let findings = aeo::llms_txt_rule(&res);
    let f = find_rule(&findings, "aeo/llms-txt-empty").expect("empty llms.txt must be reported");
    // The file is there but useless — that is a real problem.
    assert_eq!(f.severity, aeolint::Severity::Warning);
}

#[test]
fn malformed_llms_txt_link_is_a_warning() {
    let res = Resources {
        llms_txt: Some(
            "# AEOLint\n\n> A summary.\n\n## Docs\n- [Start](https://example.com/s)\n"
                .to_string(),
        ),
        ..Default::default()
    };
    let findings = aeo::llms_txt_rule(&res);
    let f = find_rule(&findings, "aeo/llms-txt-link-format").expect("bad link format must be reported");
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
fn valid_article_jsonld_is_not_flagged() {
    let d = doc(
        r#"<html><head>
<script type="application/ld+json">
{"@context":"https://schema.org","@type":"Article","headline":"What is AEO?"}
</script>
</head><body></body></html>"#,
    );
    let findings = aeo::json_ld_rule(&d);
    assert!(
        findings.is_empty(),
        "JSON-LD of a type Google still documents must not be flagged: {findings:?}"
    );
}

#[test]
fn jsonld_with_retired_type_is_flagged() {
    // FAQ rich results stopped appearing in Google Search on May 7, 2026.
    // The markup is still valid and still parsed, so the rule only reports it
    // as info — it never tells anyone to delete it.
    let d = doc(
        r#"<html><head>
<script type="application/ld+json">
{"@context":"https://schema.org","@type":"FAQPage"}
</script>
</head><body></body></html>"#,
    );
    let findings = aeo::json_ld_rule(&d);
    assert!(
        has_rule(&findings, "aeo/jsonld-type-suboptimal"),
        "a retired schema type must be reported: {findings:?}"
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

// ---------------------------------------------------------------------------
// SEO-09..11: the response headers
// ---------------------------------------------------------------------------

/// A page with a status code and response headers.
fn page_with_response(status: u16, headers: &[(&str, &str)]) -> aeolint::site::Page {
    aeolint::site::Page {
        url: "https://example.com/page".into(),
        html: page(
            "A good title for the page",
            "A good description that is long enough to pass the fifty character check.",
            "<p>Body</p>",
        ),
        status,
        headers: headers
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect(),
    }
}

#[test]
fn non_2xx_status_is_an_error() {
    let p = page_with_response(404, &[]);
    let findings = seo::http_status_rule(&p);
    let f = find_rule(&findings, "seo/http-status").expect("a 404 must be reported");
    assert_eq!(f.severity, aeolint::Severity::Error);
    assert!(f.message.contains("404"), "the status is named: {}", f.message);
}

#[test]
fn redirect_status_is_also_reported() {
    let p = page_with_response(301, &[]);
    let findings = seo::http_status_rule(&p);
    assert!(has_rule(&findings, "seo/http-status"), "a 301 must be reported");
}

#[test]
fn ok_status_is_not_reported() {
    let p = page_with_response(200, &[]);
    assert!(seo::http_status_rule(&p).is_empty(), "a 200 must not be reported");
}

#[test]
fn unknown_status_is_not_reported() {
    // A local build has no HTTP response at all.
    let p = aeolint::site::Page::local("file:///tmp/index.html", "<html></html>");
    assert!(seo::http_status_rule(&p).is_empty(), "an unknown status must not be reported");
}

#[test]
fn x_robots_tag_noindex_is_reported_as_info() {
    let d = doc("<html><head><title>T</title></head><body></body></html>");
    let p = page_with_response(200, &[("x-robots-tag", "noindex")]);
    let findings = seo::x_robots_tag_rule(&d, &p);
    let f = find_rule(&findings, "seo/x-robots-tag").expect("noindex must be reported");
    assert_eq!(f.severity, aeolint::Severity::Info);
    assert!(f.message.contains("noindex"), "the directive is named: {}", f.message);
}

#[test]
fn x_robots_tag_points_out_the_contradiction() {
    // The page's markup does not say noindex, so the header contradicts it.
    let d = doc("<html><head><title>T</title></head><body></body></html>");
    let p = page_with_response(200, &[("x-robots-tag", "noindex")]);
    let findings = seo::x_robots_tag_rule(&d, &p);
    let f = find_rule(&findings, "seo/x-robots-tag").expect("noindex must be reported");
    assert!(f.message.contains("contradicts"), "the contradiction is named: {}", f.message);
}

#[test]
fn x_robots_tag_agreeing_with_the_markup_says_so() {
    let d = doc("<html><head><meta name=\"robots\" content=\"noindex\"></head><body></body></html>");
    let p = page_with_response(200, &[("x-robots-tag", "noindex")]);
    let findings = seo::x_robots_tag_rule(&d, &p);
    let f = find_rule(&findings, "seo/x-robots-tag").expect("noindex must be reported");
    assert!(f.message.contains("agrees"), "the agreement is named: {}", f.message);
}

#[test]
fn an_indexable_x_robots_tag_is_not_reported() {
    let d = doc("<html><head><title>T</title></head><body></body></html>");
    let p = page_with_response(200, &[("x-robots-tag", "max-snippet:-1")]);
    assert!(seo::x_robots_tag_rule(&d, &p).is_empty(), "an indexable tag must not be reported");
}

#[test]
fn a_conflicting_link_canonical_header_is_an_error() {
    let d = doc(
        "<html><head><link rel=\"canonical\" href=\"https://example.com/page\"></head><body></body></html>",
    );
    let p = page_with_response(200, &[("link", "<https://example.com/other>; rel=\"canonical\"")]);
    let findings = seo::link_canonical_conflict_rule(&d, &p);
    let f = find_rule(&findings, "seo/link-canonical-conflict")
        .expect("a conflicting canonical must be reported");
    assert_eq!(f.severity, aeolint::Severity::Error);
    assert!(f.message.contains("https://example.com/other"), "both URLs are named: {}", f.message);
    assert!(f.message.contains("https://example.com/page"), "both URLs are named: {}", f.message);
}

#[test]
fn an_agreeing_link_canonical_header_is_not_reported() {
    let d = doc(
        "<html><head><link rel=\"canonical\" href=\"https://example.com/page\"></head><body></body></html>",
    );
    let p = page_with_response(200, &[("link", "<https://example.com/page>; rel=\"canonical\"")]);
    assert!(
        seo::link_canonical_conflict_rule(&d, &p).is_empty(),
        "agreeing canonicals must not be reported"
    );
}

#[test]
fn a_link_header_with_another_relation_is_not_a_canonical() {
    let d = doc(
        "<html><head><link rel=\"canonical\" href=\"https://example.com/page\"></head><body></body></html>",
    );
    let p = page_with_response(200, &[("link", "<https://example.com/other>; rel=\"preload\"")]);
    assert!(
        seo::link_canonical_conflict_rule(&d, &p).is_empty(),
        "a preload link is not a canonical"
    );
}

#[test]
fn the_canonical_is_found_among_several_relations() {
    let d = doc(
        "<html><head><link rel=\"canonical\" href=\"https://example.com/page\"></head><body></body></html>",
    );
    let p = page_with_response(
        200,
        &[("link", "<https://example.com/a>; rel=\"preload\", <https://example.com/other>; rel=\"canonical\"")],
    );
    let findings = seo::link_canonical_conflict_rule(&d, &p);
    assert!(
        has_rule(&findings, "seo/link-canonical-conflict"),
        "the canonical among several relations must be found: {findings:?}"
    );
}

// ---------------------------------------------------------------------------
// SEO-06: robots.txt / sitemap.xml presence is judged by content
// ---------------------------------------------------------------------------

#[test]
fn an_html_error_page_is_not_a_robots_txt() {
    let res = Resources {
        robots_txt: Some("<html><body>404 Not Found</body></html>".to_string()),
        ..Default::default()
    };
    assert!(
        !res.has_robots_content(),
        "an HTML error page must not count as a robots.txt"
    );
}

#[test]
fn a_real_robots_txt_is_recognized() {
    let res = Resources {
        robots_txt: Some("User-agent: *\nAllow: /\n".to_string()),
        ..Default::default()
    };
    assert!(res.has_robots_content(), "a real robots.txt must be recognized");
}

#[test]
fn an_html_error_page_is_not_a_sitemap() {
    let res = Resources {
        sitemap_xml: Some("<!DOCTYPE html>\n<html><body>Not found</body></html>".to_string()),
        ..Default::default()
    };
    assert!(
        !res.has_sitemap_content(),
        "an HTML error page must not count as a sitemap"
    );
}
