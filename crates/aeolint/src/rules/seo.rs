//! Module A — foundational technical SEO rules.
//!
//! These are the "ground floor" checks. AEO/GEO builds on top of them, so a
//! page that fails these is invisible to both search engines and answer engines.

use scraper::Selector;

use crate::finding::{Finding, Severity};
use crate::rules::common::{attr_of, display_len, normalize_ws, Doc};

/// Rule id prefix for this family.
pub const FAMILY: &str = "seo";

/// Run every SEO rule against the given document.
pub fn run(doc: &Doc, robots_present: bool, sitemap_present: bool) -> Vec<Finding> {
    let mut findings = Vec::new();
    findings.extend(title_rule(doc));
    findings.extend(description_rule(doc));
    findings.extend(h1_rule(doc));
    findings.extend(heading_order_rule(doc));
    findings.extend(canonical_rule(doc));
    findings.extend(robots_sitemap_rule(robots_present, sitemap_present));
    findings.extend(img_alt_rule(doc));
    findings.extend(opengraph_rule(doc));
    findings
}

/// SEO-01 — the page needs a `<title>`, and it should be 10-60 characters.
pub fn title_rule(doc: &Doc) -> Vec<Finding> {
    let mut out = Vec::new();
    match doc.title() {
        None => out.push(
            Finding::new(
                "seo/title-missing",
                FAMILY,
                Severity::Error,
                "The page has no <title> element.",
                "Add a unique <title> of 10-60 characters that describes the page.",
            )
            .with_example("<title>AEOLint — The all-in-one SEO/AEO/GEO linter</title>")
            .with_location("head > title"),
        ),
        Some(raw) => {
            let title = normalize_ws(&raw);
            let len = display_len(&title);
            if len < 10 {
                out.push(
                    Finding::new(
                        "seo/title-length",
                        FAMILY,
                        Severity::Warning,
                        format!("The <title> is {len} characters long; 10-60 is recommended."),
                        format!("Expand the title to at least 10 characters (currently {len})."),
                    )
                    .with_location(format!("head > title: \"{title}\"")),
                );
            } else if len > 60 {
                out.push(
                    Finding::new(
                        "seo/title-length",
                        FAMILY,
                        Severity::Warning,
                        format!("The <title> is {len} characters long; 10-60 is recommended."),
                        format!("Shorten the title to at most 60 characters (currently {len})."),
                    )
                    .with_location(format!("head > title: \"{title}\"")),
                );
            }
        }
    }
    out
}

/// SEO-02 — the page needs a meta description, 50-160 characters.
pub fn description_rule(doc: &Doc) -> Vec<Finding> {
    let mut out = Vec::new();
    match doc.meta_first("description") {
        None => out.push(
            Finding::new(
                "seo/description-missing",
                FAMILY,
                Severity::Error,
                "The page has no meta description.",
                "Add a <meta name=\"description\"> of 50-160 characters.",
            )
            .with_example(
                "<meta name=\"description\" content=\"A concise 50-160 character summary of this page.\">",
            )
            .with_location("head > meta[name=description]"),
        ),
        Some(raw) => {
            let desc = normalize_ws(&raw);
            let len = display_len(&desc);
            if len < 50 {
                out.push(
                    Finding::new(
                        "seo/description-length",
                        FAMILY,
                        Severity::Warning,
                        format!("The meta description is {len} characters long; 50-160 is recommended."),
                        format!("Expand the description to at least 50 characters (currently {len})."),
                    )
                    .with_location("head > meta[name=description]"),
                );
            } else if len > 160 {
                out.push(
                    Finding::new(
                        "seo/description-length",
                        FAMILY,
                        Severity::Warning,
                        format!("The meta description is {len} characters long; 50-160 is recommended."),
                        format!("Shorten the description to at most 160 characters (currently {len})."),
                    )
                    .with_location("head > meta[name=description]"),
                );
            }
        }
    }
    out
}

/// SEO-03 — exactly one `<h1>` per page.
pub fn h1_rule(doc: &Doc) -> Vec<Finding> {
    let h1s = doc.select("h1");
    match h1s.len() {
        0 => vec![Finding::new(
            "seo/h1-missing",
            FAMILY,
            Severity::Error,
            "The page has no <h1> element.",
            "Add exactly one <h1> that states the page's main subject.",
        )
        .with_example("<h1>What is AEO (Answer Engine Optimization)?</h1>")
        .with_location("body > h1")],
        1 => Vec::new(),
        n => vec![Finding::new(
            "seo/h1-multiple",
            FAMILY,
            Severity::Warning,
            format!("The page has {n} <h1> elements; exactly one is recommended."),
            "Keep a single <h1> and demote the other headings to <h2>.",
        )
        .with_location("body > h1")],
    }
}

/// SEO-04 — heading levels must not skip (h1 -> h3).
pub fn heading_order_rule(doc: &Doc) -> Vec<Finding> {
    let sel = match Selector::parse("h1, h2, h3, h4, h5, h6") {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let mut levels: Vec<(u8, String)> = Vec::new();
    for el in doc.html.select(&sel) {
        let name = el.value().name().to_ascii_lowercase();
        let level = match name.as_str() {
            "h1" => 1u8,
            "h2" => 2,
            "h3" => 3,
            "h4" => 4,
            "h5" => 5,
            _ => 6,
        };
        let text = normalize_ws(&el.text().collect::<Vec<_>>().join(" "));
        levels.push((level, text));
    }

    let mut out = Vec::new();
    for window in levels.windows(2) {
        let (prev, prev_text) = &window[0];
        let (cur, cur_text) = &window[1];
        if *cur > *prev + 1 {
            out.push(
                Finding::new(
                    "seo/heading-order",
                    FAMILY,
                    Severity::Warning,
                    format!(
                        "Heading level jumps from h{prev} to h{cur} (\"{prev_text}\" -> \"{cur_text}\")."
                    ),
                    format!("Use h{} after h{} instead of skipping a level.", prev + 1, prev),
                )
                .with_location("body headings"),
            );
        }
    }
    out
}

/// SEO-05 — a valid canonical link must exist.
pub fn canonical_rule(doc: &Doc) -> Vec<Finding> {
    match doc.canonical() {
        None => vec![Finding::new(
            "seo/canonical-missing",
            FAMILY,
            Severity::Error,
            "The page has no <link rel=\"canonical\"> element.",
            "Add an absolute canonical URL pointing at this page.",
        )
        .with_example("<link rel=\"canonical\" href=\"https://example.com/page\">")
        .with_location("head > link[rel=canonical]")],
        Some(href) => {
            let href = href.trim();
            if href.is_empty() {
                vec![Finding::new(
                    "seo/canonical-invalid",
                    FAMILY,
                    Severity::Error,
                    "The canonical link has an empty href.",
                    "Point the canonical link at an absolute URL of this page.",
                )
                .with_location("head > link[rel=canonical]")]
            } else if !(href.starts_with("http://") || href.starts_with("https://")) {
                vec![Finding::new(
                    "seo/canonical-invalid",
                    FAMILY,
                    Severity::Warning,
                    format!("The canonical URL \"{href}\" is not absolute."),
                    "Use an absolute URL (including https://) for the canonical link.",
                )
                .with_location("head > link[rel=canonical]")]
            } else {
                Vec::new()
            }
        }
    }
}

/// SEO-06 — robots.txt and sitemap.xml must be reachable.
pub fn robots_sitemap_rule(robots_present: bool, sitemap_present: bool) -> Vec<Finding> {
    let mut out = Vec::new();
    if !robots_present {
        out.push(
            Finding::new(
                "seo/robots-missing",
                FAMILY,
                Severity::Warning,
                "robots.txt could not be fetched.",
                "Publish a robots.txt at the site root so crawlers know what to fetch.",
            )
            .with_example("User-agent: *\nAllow: /\n\nSitemap: https://example.com/sitemap.xml")
            .with_location("/robots.txt"),
        );
    }
    if !sitemap_present {
        out.push(
            Finding::new(
                "seo/sitemap-missing",
                FAMILY,
                Severity::Warning,
                "sitemap.xml could not be fetched.",
                "Publish a sitemap.xml listing the important pages of the site.",
            )
            .with_example(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n  <url><loc>https://example.com/</loc></url>\n</urlset>",
            )
            .with_location("/sitemap.xml"),
        );
    }
    out
}

/// SEO-07 — every `<img>` needs an alt attribute.
pub fn img_alt_rule(doc: &Doc) -> Vec<Finding> {
    let mut out = Vec::new();
    let imgs = doc.select("img");
    let missing = imgs
        .iter()
        .filter(|(_, snippet)| attr_of(snippet, "alt").is_none())
        .count();
    if missing > 0 {
        out.push(
            Finding::new(
                "seo/img-alt-missing",
                FAMILY,
                Severity::Error,
                format!("{missing} <img> element(s) have no alt attribute."),
                "Give every image a descriptive alt attribute (use alt=\"\" for decorative images).",
            )
            .with_example("<img src=\"chart.png\" alt=\"Quarterly revenue chart\">")
            .with_location("body > img"),
        );
    }
    out
}

/// SEO-08 — the OpenGraph trio: og:title, og:description, og:image.
pub fn opengraph_rule(doc: &Doc) -> Vec<Finding> {
    let mut out = Vec::new();
    let missing: Vec<&str> = ["og:title", "og:description", "og:image"]
        .into_iter()
        .filter(|k| doc.meta_first(k).map(|v| v.trim().is_empty()).unwrap_or(true))
        .collect();
    if !missing.is_empty() {
        out.push(
            Finding::new(
                "seo/opengraph-missing",
                FAMILY,
                Severity::Warning,
                format!("Missing OpenGraph meta tag(s): {}.", missing.join(", ")),
                "Add all three OpenGraph tags so social and AI previews render correctly.",
            )
            .with_example(
                "<meta property=\"og:title\" content=\"...\">\n<meta property=\"og:description\" content=\"...\">\n<meta property=\"og:image\" content=\"https://example.com/og.png\">",
            )
            .with_location("head > meta[property^=og:]"),
        );
    }
    out
}
