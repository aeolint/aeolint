//! Module A — foundational technical SEO rules.
//!
//! These are the "ground floor" checks. AEO/GEO builds on top of them, so a
//! page that fails these is invisible to both search engines and answer engines.

use scraper::Selector;

use crate::finding::{Finding, Severity};
use crate::rules::common::{attr_of, display_len, normalize_ws, Doc};
use crate::site::Page;

/// Rule id prefix for this family.
pub const FAMILY: &str = "seo";

/// Run every SEO rule against the given document.
pub fn run(
    doc: &Doc,
    page: &Page,
    robots_present: bool,
    sitemap_present: bool,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    findings.extend(title_rule(doc));
    findings.extend(description_rule(doc));
    findings.extend(h1_rule(doc));
    findings.extend(heading_order_rule(doc));
    findings.extend(canonical_rule(doc));
    findings.extend(robots_sitemap_rule(robots_present, sitemap_present));
    findings.extend(img_alt_rule(doc));
    findings.extend(opengraph_rule(doc));
    findings.extend(http_status_rule(page));
    findings.extend(x_robots_tag_rule(doc, page));
    findings.extend(link_canonical_conflict_rule(doc, page));
    findings.extend(opengraph_image_svg_rule(doc));
    findings.extend(opengraph_url_mismatch_rule(doc));
    findings.extend(twitter_card_rule(doc));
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
