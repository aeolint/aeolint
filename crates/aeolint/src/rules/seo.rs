//! Module A — foundational technical SEO rules.
//!
//! These are the "ground floor" checks. AEO/GEO builds on top of them, so a
//! page that fails these is invisible to both search engines and answer engines.

use scraper::Selector;

use crate::finding::{Finding, Severity};
use crate::rules::common::{attr_of, display_len, has_event_handler, normalize_ws, Doc};
use crate::site::Page;

/// Rule id prefix for this family.
pub const FAMILY: &str = "seo";

/// Run every SEO rule against the given document.
///
/// `robots_txt` is the body of robots.txt when it is there — not just a
/// yes/no, because `seo/robots-blocked` has to know what the file says
/// about this page.
pub fn run(
    doc: &Doc,
    page: &Page,
    robots_txt: Option<&str>,
    sitemap_present: bool,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    findings.extend(title_rule(doc));
    findings.extend(description_rule(doc));
    findings.extend(h1_rule(doc));
    findings.extend(heading_order_rule(doc));
    findings.extend(canonical_rule(doc));
    findings.extend(robots_sitemap_rule(robots_txt.is_some(), sitemap_present));
    findings.extend(img_alt_rule(doc));
    findings.extend(opengraph_rule(doc));
    findings.extend(http_status_rule(page));
    findings.extend(x_robots_tag_rule(doc, page));
    findings.extend(link_canonical_conflict_rule(doc, page));
    findings.extend(opengraph_image_svg_rule(doc));
    findings.extend(opengraph_url_mismatch_rule(doc));
    findings.extend(twitter_card_rule(doc));
    findings.extend(link_text_rule(doc, page));
    findings.extend(crawlable_anchors_rule(doc));
    findings.extend(is_crawlable_rule(doc));
    findings.extend(hreflang_invalid_rule(doc));
    findings.extend(charset_missing_rule(doc, page));
    findings.extend(viewport_rule(doc));
    findings.extend(img_dimensions_rule(doc));
    findings.extend(robots_blocked_rule(page, robots_txt));
    findings
}

/// SEO-01 — the page needs a `<title>` that says what the page is about.
///
/// There is no character limit to check against. Google's own documentation
/// says: "While there's no limit on how long a `<title>` element can be, the
/// title link is truncated in Google Search results as needed, typically to
/// fit the device width." A hard 10-60 range would be a rule Google does not
/// have, and a rule that invents a limit teaches the wrong thing.
///
/// What is actually wrong is a title that says nothing: too short to carry
/// the subject, or long enough that the words that distinguish the page get
/// cut off. The second one is information, not a defect — so it is reported
/// as info.
pub fn title_rule(doc: &Doc) -> Vec<Finding> {
    let mut out = Vec::new();
    match doc.title() {
        None => out.push(
            Finding::new(
                "seo/title-missing",
                FAMILY,
                Severity::Error,
                "The page has no <title> element.",
                "Add a <title> that says what the page is about. Google will make one up from the main heading or the link text, but then you do not control what the result says.",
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
                        format!("The <title> is {len} characters long, too short to say what the page is about."),
                        "Write a title that names the subject of the page.",
                    )
                    .with_location(format!("head > title: \"{title}\"")),
                );
            } else if len > 60 {
                out.push(
                    Finding::new(
                        "seo/title-length",
                        FAMILY,
                        Severity::Info,
                        format!("The <title> is {len} characters long."),
                        "Google publishes no character limit for a title: it truncates the title link to fit the device width. Put the distinguishing words first, and shorten it if it reads badly.",
                    )
                    .with_location(format!("head > title: \"{title}\"")),
                );
            }
        }
    }
    out
}

/// SEO-02 — the page needs a meta description that summarizes it.
///
/// Same reasoning as the title: Google publishes no character limit ("the
/// snippet is truncated in Google Search results as needed"), so there is no
/// 50-160 range to enforce. A missing description is still worth flagging —
/// without one, Google picks the snippet from the page content, usually the
/// first paragraph, which is rarely the sentence you would have chosen.
pub fn description_rule(doc: &Doc) -> Vec<Finding> {
    let mut out = Vec::new();
    match doc.meta_first("description") {
        None => out.push(
            Finding::new(
                "seo/description-missing",
                FAMILY,
                Severity::Error,
                "The page has no meta description.",
                "Add a <meta name=\"description\"> that summarizes the page. When it is missing, Google takes the snippet from the page content, usually the first paragraph, which may not be the sentence you want.",
            )
            .with_example(
                "<meta name=\"description\" content=\"A concise summary of this page, in one or two sentences.\">",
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
                        format!("The meta description is {len} characters long, too short to summarize the page."),
                        "Write a description that says what the page is about.",
                    )
                    .with_location("head > meta[name=description]"),
                );
            } else if len > 160 {
                out.push(
                    Finding::new(
                        "seo/description-length",
                        FAMILY,
                        Severity::Info,
                        format!("The meta description is {len} characters long."),
                        "Google publishes no character limit for a description: it truncates the snippet to fit the device width. Put the important part first.",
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
            "Add one <h1> that states the page's main subject. Google can fall back to other headings or link text, but a clear main heading is what it uses for the title link.",
        )
        .with_example("<h1>What is AEO (Answer Engine Optimization)?</h1>")
        .with_location("body > h1")],
        1 => Vec::new(),
        n => vec![Finding::new(
            "seo/h1-multiple",
            FAMILY,
            Severity::Warning,
            format!("The page has {n} <h1> elements."),
            "Google does not penalize this, but it picks one heading for the title link when it cannot tell which is the main title. Keep one clear <h1> and demote the rest to <h2>.",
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
                    format!(
                        "Use h{} after h{} instead of skipping a level. This is about semantics and screen readers: Google states that heading order does not affect its ranking.",
                        prev + 1,
                        prev
                    ),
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

/// SEO-06 — robots.txt and sitemap.xml must be reachable **and look like
/// what they claim to be**.
///
/// "The request came back" is not the same as "the file exists". A server
/// that answers every path with `200 OK` and an HTML error page would make
/// a presence-only test report a healthy robots.txt while the crawler sees
/// an HTML document. So the body is checked too: it must not be an HTML
/// document.
///
/// The rule ids are unchanged — this is a change of what "present" means,
/// not a new rule.
pub fn robots_sitemap_rule(robots_present: bool, sitemap_present: bool) -> Vec<Finding> {
    let mut out = Vec::new();
    if !robots_present {
        out.push(
            Finding::new(
                "seo/robots-missing",
                FAMILY,
                Severity::Warning,
                "robots.txt could not be fetched, or the response was not a robots.txt.",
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
                "sitemap.xml could not be fetched, or the response was not a sitemap.",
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

/// SEO-16 — an `og:image` that is an SVG renders as nothing.
///
/// Facebook, X and Slack do not render SVG images: the card comes out with a
/// title and no picture. The image has to be a raster one (PNG/JPEG/GIF/WebP).
///
/// (Found on x-cmd.com/iconbase, whose icon pages point og:image at the icon
/// itself — an SVG.)
pub fn opengraph_image_svg_rule(doc: &Doc) -> Vec<Finding> {
    let mut out = Vec::new();
    let image = match doc.meta_first("og:image") {
        Some(v) if !v.trim().is_empty() => v.trim().to_string(),
        _ => return out,
    };
    let lower = image.to_lowercase();
    if !(lower.ends_with(".svg") || lower.contains(".svg?") || lower.contains(".svg#")) {
        return out;
    }
    out.push(
        Finding::new(
            "seo/opengraph-image-svg",
            FAMILY,
            Severity::Warning,
            "The og:image is an SVG — sharing platforms do not render SVG, so the card has no picture.".to_string(),
            "Point og:image at a raster image (PNG/JPEG/GIF/WebP).",
        )
        .with_example("<meta property=\"og:image\" content=\"https://example.com/og.png\">")
        .with_location("head > meta[property=\"og:image\"]"),
    );
    out
}

/// SEO-17 — `og:url` and the canonical link must be the same page.
///
/// They are read by different consumers (the canonical by search engines, the
/// og:url by chat apps). When they disagree, the two disagree about which URL
/// is the page.
pub fn opengraph_url_mismatch_rule(doc: &Doc) -> Vec<Finding> {
    let mut out = Vec::new();
    let og_url = match doc.meta_first("og:url") {
        Some(v) if !v.trim().is_empty() => v.trim().trim_end_matches('/').to_string(),
        _ => return out,
    };
    let canonical = match doc.canonical() {
        Some(v) if !v.trim().is_empty() => v.trim().trim_end_matches('/').to_string(),
        _ => return out,
    };
    if og_url == canonical {
        return out;
    }
    out.push(
        Finding::new(
            "seo/opengraph-url-mismatch",
            FAMILY,
            Severity::Warning,
            format!("og:url and the canonical link point at different URLs ({} vs {}).", og_url, canonical),
            "Make them the same URL.",
        )
        .with_location("head > meta[property=\"og:url\"]"),
    );
    out
}

/// SEO-18 — `twitter:card` decides whether X/Twitter shows a card at all.
///
/// Without it the link is rendered as a bare URL.
pub fn twitter_card_rule(doc: &Doc) -> Vec<Finding> {
    if let Some(v) = doc.meta_first("twitter:card") {
        if !v.trim().is_empty() {
            return Vec::new();
        }
    }
    vec![Finding::new(
        "seo/twitter-card-missing",
        FAMILY,
        Severity::Warning,
        "The page has no twitter:card — sharing to X/Twitter renders a bare link.".to_string(),
        "Add <meta name=\"twitter:card\" content=\"summary_large_image\">.",
    )
    .with_example("<meta name=\"twitter:card\" content=\"summary_large_image\">")
    .with_location("head > meta[name=\"twitter:card\"]")]
}

// ---------------------------------------------------------------------------
// SEO-09..11 — the response, not just the body
// ---------------------------------------------------------------------------

/// SEO-09 — the final response status must be 2xx.
///
/// Auditing a 404 page is auditing the error page, not the site. A non-2xx
/// final status means the page a crawler got is not the page you meant to
/// publish, so every other finding on it is about the wrong document.
///
/// A status of `0` means "unknown" — a local build, or a fetch that never
/// happened. It is not a failure, so nothing is reported.
pub fn http_status_rule(page: &Page) -> Vec<Finding> {
    let mut out = Vec::new();
    if page.status != 0 && !(200..300).contains(&page.status) {
        out.push(
            Finding::new(
                "seo/http-status",
                FAMILY,
                Severity::Error,
                format!(
                    "The page was served with HTTP {} — the findings below describe an error page, not the intended content.",
                    page.status
                ),
                "Fix the URL or the response so the audited page returns 2xx.",
            )
            .with_location(format!("HTTP {}", page.status)),
        );
    }
    out
}

/// SEO-10 — `X-Robots-Tag` in the response headers.
///
/// The header is the server-side twin of `<meta name="robots">`. When it
/// says `noindex` the page will not be indexed even though its HTML may
/// look perfectly indexable — so the finding points out that contradiction
/// rather than calling it an error: `noindex` is often deliberate.
pub fn x_robots_tag_rule(doc: &Doc, page: &Page) -> Vec<Finding> {
    let mut out = Vec::new();
    let Some(raw) = page.header("x-robots-tag") else {
        return out;
    };
    let directives = raw.to_ascii_lowercase();
    let mut blocked = Vec::new();
    if directives.contains("noindex") {
        blocked.push("noindex");
    }
    if directives.contains("nofollow") {
        blocked.push("nofollow");
    }
    if blocked.is_empty() {
        return out;
    }

    // Does the page itself claim to be indexable?
    let meta_robots = doc.meta_first("robots").unwrap_or_default().to_ascii_lowercase();
    let body_says_noindex = meta_robots.contains("noindex");
    let contradiction = blocked.contains(&"noindex") && !body_says_noindex;

    let detail = if contradiction {
        " The page's own markup does not say noindex, so the header contradicts it."
    } else if body_says_noindex {
        " The page's <meta name=\"robots\"> agrees."
    } else {
        ""
    };

    out.push(
        Finding::new(
            "seo/x-robots-tag",
            FAMILY,
            Severity::Info,
            format!(
                "The response header `X-Robots-Tag: {}` keeps this page out of the index.{detail}",
                raw.trim()
            ),
            "If the page should be indexed, remove the `noindex` directive from the `X-Robots-Tag` header.",
        )
        .with_location("X-Robots-Tag"),
    );
    out
}

/// SEO-11 — the `Link: rel=canonical` header must agree with the page.
///
/// A server may send the canonical URL in a header as well as in the HTML.
/// When the two disagree, crawlers that read the header and crawlers that
/// read the markup end up with two different answers about which URL is the
/// real one — and the site splits its own signals.
pub fn link_canonical_conflict_rule(doc: &Doc, page: &Page) -> Vec<Finding> {
    let mut out = Vec::new();
    let Some(header_canonical) = header_canonical(page) else {
        return out;
    };
    let Some(page_canonical) = doc.canonical() else {
        // Only one source of truth — no conflict.
        return out;
    };

    let header_url = normalize_canonical(&header_canonical);
    let page_url = normalize_canonical(&page_canonical);
    if header_url == page_url {
        return out;
    }

    out.push(
        Finding::new(
            "seo/link-canonical-conflict",
            FAMILY,
            Severity::Error,
            format!(
                "The `Link: rel=canonical` header points at {header_url} but the page's <link rel=\"canonical\"> points at {page_url}."
            ),
            "Make the `Link` header and the `<link rel=\"canonical\">` element name the same URL.",
        )
        .with_location("Link: rel=canonical"),
    );
    out
}

/// The canonical URL carried by the `Link` response header, if any.
///
/// A `Link` header may carry several relations, comma-separated:
/// `Link: <https://a.example/>; rel="canonical", <https://b.example/>; rel="preload"`.
/// Only the `canonical` relation counts.
pub fn header_canonical(page: &Page) -> Option<String> {
    let raw = page.header("link")?;
    for part in split_link_header(raw) {
        let (target, params) = match part.split_once(';') {
            Some((t, p)) => (t.trim(), p),
            None => (part.trim(), ""),
        };
        let target = target.trim().trim_start_matches('<').trim_end_matches('>').trim();
        if target.is_empty() {
            continue;
        }
        if params_has_rel(params, "canonical") {
            return Some(target.to_string());
        }
    }
    None
}

/// Split a `Link` header into its link-values.
///
/// Commas inside `<...>` (the target URI) do not separate link-values, so
/// the split has to respect the angle brackets.
pub fn split_link_header(raw: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_angle = false;
    let mut in_quotes = false;
    for ch in raw.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                current.push(ch);
            }
            '<' if !in_quotes => {
                in_angle = true;
                current.push(ch);
            }
            '>' if !in_quotes => {
                in_angle = false;
                current.push(ch);
            }
            ',' if !in_angle && !in_quotes => {
                parts.push(current.clone());
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        parts.push(current);
    }
    parts
}

/// Does the parameter list of a link-value carry `rel="canonical"`?
fn params_has_rel(params: &str, wanted: &str) -> bool {
    for param in params.split(';') {
        let param = param.trim();
        let Some((key, value)) = param.split_once('=') else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case("rel") {
            continue;
        }
        let value = value.trim().trim_matches('"');
        for rel in value.split_whitespace() {
            if rel.eq_ignore_ascii_case(wanted) {
                return true;
            }
        }
    }
    false
}

/// Normalize a canonical URL so two spellings of the same URL compare equal.
///
/// Only the trailing slash is normalized: `https://example.com/page` and
/// `https://example.com/page/` are the same page to a crawler, but a
/// relative vs. absolute URL is a genuine difference the header rule
/// reports on its own.
fn normalize_canonical(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.len() > 1 {
        trimmed.trim_end_matches('/').to_string()
    } else {
        trimmed.to_string()
    }
}

// ---------------------------------------------------------------------------
// SEO-19..26 — the audits Lighthouse runs that we did not have
//
// Lighthouse's SEO category is ten audits: document-title, meta-description,
// http-status-code, link-text, crawlable-anchors, is-crawlable, robots-txt,
// hreflang, canonical and structured-data (manual). We had six of them.
// These are the ones we were missing — plus two of our own, and one that
// Lighthouse has no audit for at all.
//
// Every message here is verbatim from the TypeScript engine
// (`aeolint/sdk/src/rules/seo.ts`). The two must say the same thing, or
// the two reports contradict each other.
// ---------------------------------------------------------------------------

/// Link text that says nothing about where the link leads.
///
/// Lighthouse keeps one table per language and consults the table of the
/// link's own language. We cannot tell a link's language from the HTML, so
/// we consult the English table (Lighthouse's, verbatim) and our own Chinese
/// table — Lighthouse has no Chinese table, and "更多" tells a reader exactly
/// as little as "more" does.
const NON_DESCRIPTIVE_LINK_TEXT: &[&str] = &[
    // Lighthouse's English table.
    "click here",
    "click this",
    "go",
    "here",
    "information",
    "learn more",
    "more",
    "more info",
    "more information",
    "right here",
    "read more",
    "see more",
    "start",
    "this",
    // Ours — Lighthouse has no Chinese table.
    "点击这里",
    "点击此处",
    "这里",
    "更多",
    "详情",
    "阅读更多",
    "查看更多",
    "点击下载",
    "下载",
    "链接",
];

/// SEO-19 — link text has to say where the link leads.
///
/// "click here" is a word about the interface, not about the destination.
/// A reader who scans the links cannot tell where they go, and a crawler
/// that has nothing else to go on has to guess.
pub fn link_text_rule(doc: &Doc, page: &Page) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    for (text, snippet) in doc.select("a") {
        let Some(href) = attr_of(&snippet, "href") else {
            continue;
        };
        let trimmed = href.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        // A mailto: or javascript: link is not a link to another page.
        if lower.starts_with("mailto:") || lower.starts_with("javascript:") {
            continue;
        }
        // A link to this very page is a jump link, not a link somewhere else.
        if is_self_link(trimmed, &page.url) {
            continue;
        }
        if let Some(rel) = attr_of(&snippet, "rel") {
            if rel
                .to_ascii_lowercase()
                .split_whitespace()
                .any(|r| r == "nofollow")
            {
                continue;
            }
        }
        let raw = normalize_ws(&text);
        if raw.is_empty() {
            continue;
        }
        let lower_text = raw.to_lowercase();
        if !NON_DESCRIPTIVE_LINK_TEXT.contains(&lower_text.as_str()) {
            continue;
        }
        if !texts.iter().any(|t| t.to_lowercase() == lower_text) {
            texts.push(raw);
        }
    }
    if texts.is_empty() {
        return out;
    }
    let quoted: Vec<String> = texts.iter().map(|t| format!("\"{t}\"")).collect();
    out.push(
        Finding::new(
            "seo/link-text",
            FAMILY,
            Severity::Warning,
            format!(
                "Link text that does not describe the destination: {}.",
                quoted.join(", ")
            ),
            "Write link text that names the destination — \"the pricing guide\", not \"click here\".",
        )
        .with_example("<a href=\"/pricing\">Pricing and plans</a>")
        .with_location("body > a"),
    );
    out
}

/// SEO-20 — the links a crawler cannot follow.
///
/// Lighthouse's own audit is narrower: it only fails an anchor that has no
/// href **and** a script attached, an empty href, a `file:` URL, and
/// `javascript:void(0)`. We are wider on purpose — a `javascript:` link is
/// invisible to every crawler, Lighthouse or not, and a script-only link is
/// invisible too.
pub fn crawlable_anchors_rule(doc: &Doc) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut javascript = false;
    let mut empty = false;
    let mut scripted = false;
    let mut file = false;

    for (_, snippet) in doc.select("a") {
        // An anchor that says what it is (`role="button"`) is not a link.
        if attr_of(&snippet, "role").is_some() {
            continue;
        }
        let Some(href) = attr_of(&snippet, "href") else {
            // No href: per the HTML spec this is a placeholder, not a link.
            // It only matters when a script is attached — then it is the link
            // for a human and nothing at all for a crawler.
            if has_event_handler(&snippet) {
                scripted = true;
            }
            continue;
        };
        let trimmed = href.trim();
        if trimmed.is_empty() {
            empty = true;
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("mailto:") {
            continue;
        }
        if lower.starts_with("javascript:") {
            javascript = true;
            continue;
        }
        if lower.starts_with("file:") {
            file = true;
        }
    }

    if javascript {
        out.push(
            Finding::new(
                "seo/crawlable-anchors",
                FAMILY,
                Severity::Warning,
                "A link uses a javascript: URL, so a crawler cannot follow it.",
                "Point the link at a real URL — a crawler cannot run a script.",
            )
            .with_location("body > a"),
        );
    }
    if empty {
        out.push(
            Finding::new(
                "seo/crawlable-anchors",
                FAMILY,
                Severity::Warning,
                "A link has an empty href, so a crawler cannot follow it.",
                "Give the link the address it points to, or take the link out.",
            )
            .with_location("body > a"),
        );
    }
    if scripted {
        out.push(
            Finding::new(
                "seo/crawlable-anchors",
                FAMILY,
                Severity::Warning,
                "A link only works through a script, so a crawler cannot follow it.",
                "Point the link at a real URL; a crawler cannot run the script behind it.",
            )
            .with_location("body > a"),
        );
    }
    if file {
        out.push(
            Finding::new(
                "seo/crawlable-anchors",
                FAMILY,
                Severity::Warning,
                "A link points at a file: URL, so a crawler cannot follow it.",
                "Point the link at an http(s) address.",
            )
            .with_location("body > a"),
        );
    }
    out
}

/// The robots directives that keep a page out of the index.
///
/// Lighthouse's list, minus `unavailable_after` — that one needs a date
/// comparison, and a page whose `unavailable_after` has passed is a
/// deliberate expiry, not a mistake.
const BLOCKING_ROBOTS_DIRECTIVES: &[&str] = &["noindex", "nosnippet", "nofollow", "noarchive"];

/// SEO-21 — the page's own markup can keep it out of the index.
///
/// This is the meta half of Lighthouse's `is-crawlable`; the header half
/// (`X-Robots-Tag`) is the `seo/x-robots-tag` rule. `noindex` is often
/// deliberate, so this is reported as information, not as a defect.
pub fn is_crawlable_rule(doc: &Doc) -> Vec<Finding> {
    let mut out = Vec::new();
    let Some(raw) = doc.meta_first("robots") else {
        return out;
    };
    let mut blocking: Vec<String> = Vec::new();
    for part in raw.to_lowercase().split(',') {
        let directive = part.split(':').next().unwrap_or("").trim();
        if directive.is_empty() {
            continue;
        }
        if !BLOCKING_ROBOTS_DIRECTIVES.contains(&directive) {
            continue;
        }
        if !blocking.iter().any(|d| d == directive) {
            blocking.push(directive.to_string());
        }
    }
    if blocking.is_empty() {
        return out;
    }
    out.push(
        Finding::new(
            "seo/is-crawlable",
            FAMILY,
            Severity::Info,
            format!(
                "The page's own <meta name=\"robots\"> blocks indexing: {}.",
                blocking.join(", ")
            ),
            "If the page should be indexed, remove the blocking directive from its <meta name=\"robots\"> tag.",
        )
        .with_location("head > meta[name=\"robots\"]"),
    );
    out
}

/// SEO-22 — the `hreflang` values have to be language codes.
///
/// Lighthouse checks the language against a list of real languages and the
/// href against "is it absolute". We check the language against the shape
/// BCP 47 requires (`en`, `en-US`, `zh-Hant-TW`, `x-default`) — we do not
/// carry the ISO 639 registry, so a well-formed code that names no language
/// slips through.
pub fn hreflang_invalid_rule(doc: &Doc) -> Vec<Finding> {
    let mut out = Vec::new();
    for (_, snippet) in doc.select("link") {
        let Some(rel) = attr_of(&snippet, "rel") else {
            continue;
        };
        if !rel.trim().eq_ignore_ascii_case("alternate") {
            continue;
        }
        let Some(hreflang) = attr_of(&snippet, "hreflang") else {
            continue;
        };
        let lang = hreflang.trim().to_string();
        if lang.is_empty() {
            continue;
        }
        if !is_valid_language_code(&lang) {
            out.push(
                Finding::new(
                    "seo/hreflang-invalid",
                    FAMILY,
                    Severity::Warning,
                    format!("The hreflang value \"{lang}\" is not a valid language code."),
                    "Use a language code such as \"en\" or \"en-US\", or \"x-default\" for the fallback.",
                )
                .with_location(format!(
                    "head > link[rel=\"alternate\"][hreflang=\"{lang}\"]"
                )),
            );
            continue;
        }
        let Some(href) = attr_of(&snippet, "href") else {
            continue;
        };
        let href = href.trim();
        if href.starts_with("http://") || href.starts_with("https://") {
            continue;
        }
        out.push(
            Finding::new(
                "seo/hreflang-invalid",
                FAMILY,
                Severity::Warning,
                format!("The hreflang link for \"{lang}\" points at a relative URL."),
                "Point the hreflang link at an absolute URL — \"https://example.com/en/page\".",
            )
            .with_location(format!(
                "head > link[rel=\"alternate\"][hreflang=\"{lang}\"]"
            )),
        );
    }
    out
}

/// SEO-23 — the page has to say what encoding it is in.
///
/// Without a charset the browser guesses, and a guess that comes out wrong
/// turns every quotation mark and every Chinese character on the page into
/// garbage. A charset in the response header counts as well — that is where
/// it usually lives.
pub fn charset_missing_rule(doc: &Doc, page: &Page) -> Vec<Finding> {
    if let Some(content_type) = page.header("content-type") {
        if has_charset(content_type) {
            return Vec::new();
        }
    }
    for (_, snippet) in doc.select("meta") {
        if attr_of(&snippet, "charset").is_some() {
            return Vec::new();
        }
        let Some(http_equiv) = attr_of(&snippet, "http-equiv") else {
            continue;
        };
        if !http_equiv.trim().eq_ignore_ascii_case("content-type") {
            continue;
        }
        let content = attr_of(&snippet, "content").unwrap_or_default();
        if has_charset(&content) {
            return Vec::new();
        }
    }
    vec![Finding::new(
        "seo/charset-missing",
        FAMILY,
        Severity::Warning,
        "The page does not declare its character encoding.",
        "Add <meta charset=\"utf-8\"> as the first element in <head> — without it the browser guesses, and a wrong guess turns the whole page into garbage.",
    )
    .with_example("<meta charset=\"utf-8\">")
    .with_location("head > meta[charset]")]
}

/// Does this value declare a character encoding?
fn has_charset(value: &str) -> bool {
    value.to_ascii_lowercase().contains("charset=")
}

/// SEO-24 — the page has to declare a viewport.
///
/// Without one the phone renders the page at desktop width and then
/// shrinks it, which makes the text unreadable. With one that pins a fixed
/// width the page does not scale to the screen at all.
pub fn viewport_rule(doc: &Doc) -> Vec<Finding> {
    let Some(viewport) = doc.meta_first("viewport") else {
        return vec![Finding::new(
            "seo/viewport",
            FAMILY,
            Severity::Warning,
            "The page has no viewport meta tag, so a phone renders it at desktop width.",
            "Add a viewport meta tag so the page scales to the screen.",
        )
        .with_example("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">")
        .with_location("head > meta[name=\"viewport\"]")];
    };
    if viewport.trim().is_empty() {
        return vec![Finding::new(
            "seo/viewport",
            FAMILY,
            Severity::Warning,
            "The page has no viewport meta tag, so a phone renders it at desktop width.",
            "Add a viewport meta tag so the page scales to the screen.",
        )
        .with_example("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">")
        .with_location("head > meta[name=\"viewport\"]")];
    }
    if !viewport_has_device_width(&viewport) {
        return vec![Finding::new(
            "seo/viewport",
            FAMILY,
            Severity::Warning,
            "The viewport meta tag does not include width=device-width.",
            "Set the viewport to \"width=device-width, initial-scale=1\" so the page scales to the screen.",
        )
        .with_location("head > meta[name=\"viewport\"]")];
    }
    Vec::new()
}

/// Does the viewport content ask for the device width?
///
/// `width=device-width` may be written with spaces around the `=`, and the
/// value may carry other parameters after it.
fn viewport_has_device_width(content: &str) -> bool {
    let lower = content.to_ascii_lowercase();
    let mut rest = lower.as_str();
    while let Some(idx) = rest.find("width") {
        let after = &rest[idx + "width".len()..];
        let trimmed = after.trim_start();
        if let Some(after_eq) = trimmed.strip_prefix('=') {
            let value = after_eq.trim_start();
            if value.starts_with("device-width") {
                return true;
            }
        }
        rest = after;
    }
    false
}

/// SEO-25 — images need their dimensions.
///
/// A browser that does not know how big an image is reserves nothing for
/// it, and the page jumps when the image arrives. That jump is the layout
/// shift a reader feels, and it is the largest single contributor to a bad
/// Core Web Vitals score.
pub fn img_dimensions_rule(doc: &Doc) -> Vec<Finding> {
    let missing = doc
        .select("img")
        .iter()
        .filter(|(_, snippet)| {
            attr_of(snippet, "width").is_none() || attr_of(snippet, "height").is_none()
        })
        .count();
    if missing == 0 {
        return Vec::new();
    }
    vec![Finding::new(
        "seo/img-dimensions-missing",
        FAMILY,
        Severity::Warning,
        format!("{missing} <img> element(s) have no width and height attributes."),
        "Give every image an explicit width and height (or an aspect-ratio) so the browser reserves its space before the image arrives.",
    )
    .with_example("<img src=\"chart.png\" alt=\"Quarterly revenue chart\" width=\"640\" height=\"480\">")
    .with_location("body > img")]
}

/// SEO-26 — robots.txt can keep the page out of reach.
///
/// This is the failure nobody notices: the page says "index me", the site
/// links to it, and robots.txt says no. The page never gets fetched, so
/// nothing about it is ever wrong — it is simply never seen.
///
/// Only the generic group (`User-agent: *`) is read here. The named groups
/// are the AI crawlers' business, and `aeo/ai-crawler-blocked` has them.
pub fn robots_blocked_rule(page: &Page, robots_txt: Option<&str>) -> Vec<Finding> {
    let mut out = Vec::new();
    let Some(robots_txt) = robots_txt else {
        return out;
    };
    let Some(blocked) = robots_disallows(robots_txt, &path_of(&page.url)) else {
        return out;
    };
    out.push(
        Finding::new(
            "seo/robots-blocked",
            FAMILY,
            Severity::Error,
            format!(
                "robots.txt disallows this page, so a crawler will not fetch it: \"{blocked}\"."
            ),
            "Remove the rule from robots.txt, or accept that the page stays out of the index.",
        )
        .with_location("robots.txt"),
    );
    out
}

/// The robots.txt rule that blocks this path, if any.
///
/// RFC 9309: among the rules that match, the longest pattern wins, and an
/// `Allow` wins a tie. A pattern matches by prefix, `*` standing for any
/// run of characters and a trailing `$` anchoring the end.
fn robots_disallows(robots_txt: &str, path: &str) -> Option<String> {
    let lower = robots_txt.to_lowercase();
    let directives = crate::rules::aeo::robots_section(&lower, "*")?;
    let mut best: Option<(String, bool)> = None;
    for (key, value) in directives {
        if key != "allow" && key != "disallow" {
            continue;
        }
        let pattern = value.trim().to_string();
        // An empty `Disallow:` allows everything, so it blocks nothing.
        if pattern.is_empty() {
            continue;
        }
        if !pattern_matches(&pattern, path) {
            continue;
        }
        let allow = key == "allow";
        match &best {
            None => best = Some((pattern, allow)),
            Some((best_pattern, best_allow)) => {
                if pattern.len() > best_pattern.len()
                    || (pattern.len() == best_pattern.len() && allow && !*best_allow)
                {
                    best = Some((pattern, allow));
                }
            }
        }
    }
    match best {
        Some((_, true)) | None => None,
        Some((pattern, _)) => Some(format!("Disallow: {pattern}")),
    }
}

/// Does a robots.txt pattern match this path?
fn pattern_matches(pattern: &str, path: &str) -> bool {
    let anchored = pattern.ends_with('$');
    let body = if anchored {
        &pattern[..pattern.len() - 1]
    } else {
        pattern
    };
    let mut expression = String::from("^");
    for ch in body.chars() {
        match ch {
            '*' => expression.push_str(".*"),
            c if ".+?^$|()[]{}".contains(c) => {
                expression.push('\\');
                expression.push(c);
            }
            '\\' => {
                expression.push_str("\\\\");
            }
            c => expression.push(c),
        }
    }
    if anchored {
        expression.push('$');
    }
    match regex::Regex::new(&expression) {
        Ok(re) => re.is_match(path),
        Err(_) => false,
    }
}

/// The path part of a URL — what robots.txt patterns are matched against.
fn path_of(url: &str) -> String {
    let without_scheme = strip_scheme(url);
    let Some(slash) = without_scheme.find('/') else {
        return "/".to_string();
    };
    let rest = &without_scheme[slash..];
    let cut = rest.find(['?', '#']).unwrap_or(rest.len());
    rest[..cut].to_string()
}

/// Drop the scheme from the front of a URL.
fn strip_scheme(url: &str) -> &str {
    let Some(idx) = url.find("://") else {
        return url;
    };
    let scheme = &url[..idx];
    let mut chars = scheme.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() => {
            if chars.all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '.' || c == '-') {
                return &url[idx + 3..];
            }
        }
        _ => {}
    }
    url
}

/// Is this link a link to the page itself?
///
/// A jump link (`#section`) and a link that spells out the page's own URL
/// are not links to somewhere else, so the link-text rule stays quiet about
/// them.
fn is_self_link(href: &str, page_url: &str) -> bool {
    if href.starts_with('#') {
        return true;
    }
    let target = href.split('#').next().unwrap_or("").trim();
    if target.is_empty() {
        return true;
    }
    let self_url = page_url.split('#').next().unwrap_or("").trim();
    if target == self_url {
        return true;
    }
    if !target.starts_with('/') {
        return false;
    }
    let Some(origin) = origin_of(self_url) else {
        return false;
    };
    format!("{origin}{target}") == self_url
}

/// The scheme and host of a URL — `https://example.com`.
fn origin_of(url: &str) -> Option<String> {
    let idx = url.find("://")?;
    let scheme = &url[..idx];
    let mut chars = scheme.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '.' || c == '-') {
        return None;
    }
    let rest = &url[idx + 3..];
    let end = rest.find('/').unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    Some(url[..idx + 3 + end].to_string())
}

/// Is this a language code we can accept?
///
/// The shape BCP 47 asks for: a language, optionally a script, optionally a
/// region — plus `x-default`, which is not a language but is the one
/// fallback a page may declare.
fn is_valid_language_code(value: &str) -> bool {
    let v = value.to_lowercase();
    if v == "x-default" {
        return true;
    }
    // language[-script][-region]
    let mut parts = v.split('-');
    let Some(language) = parts.next() else {
        return false;
    };
    if !(2..=3).contains(&language.len()) || !language.chars().all(|c| c.is_ascii_lowercase()) {
        return false;
    }
    let rest: Vec<&str> = parts.collect();
    let mut index = 0;
    if rest.len() > index && rest[index].len() == 4 && rest[index].chars().all(|c| c.is_ascii_lowercase())
    {
        index += 1;
    }
    if rest.len() > index {
        let region = rest[index];
        let ok = (region.len() == 2 && region.chars().all(|c| c.is_ascii_lowercase()))
            || (region.len() == 3 && region.chars().all(|c| c.is_ascii_digit()));
        if !ok {
            return false;
        }
        index += 1;
    }
    rest.len() == index
}
