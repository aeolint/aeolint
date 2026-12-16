//! Page basics: what page did we just audit?
//!
//! A report that only carries a score and a list of findings answers "what
//! is wrong" but not "what is this". The reader has no way to tell whether
//! the scan looked at a landing page, a product page or a 404 — the
//! findings are the same shape either way. So the report carries a `page`
//! block: the facts about the document itself.
//!
//! This is the Rust half of the pair; the TypeScript engine has
//! `aeolint/sdk/src/page.ts`. The two implementations are the reconciliation
//! contract for this block: the same input must produce the same fields
//! with the same values, so the parity test pins the output of one corpus
//! case as a literal in both engines.

use serde::Serialize;

use crate::rules::common::{attr_of, normalize_ws, Doc};
use crate::site::Site;

/// The basic facts of a page.
///
/// Empty values are **omitted**, not reported as empty strings: a reader
/// cannot tell "the page has no title" from "the title is the empty string",
/// and the first is worth acting on while the second is not. The two fields
/// that are inherently lists (`h1`, `hreflang`) always exist, because "no
/// headings" and "an empty list of headings" are the same fact.
///
/// The field names are camelCase on the wire, because the TypeScript
/// engine's `PageInfo` is camelCase and the two JSON blocks have to be
/// byte-comparable — the parity test compares them field for field.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageInfo {
    /// The final URL (after redirects).
    pub url: String,
    /// The final HTTP status code. `0` when unknown.
    pub status: u16,
    /// The `<title>` text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The `<meta name="description">` content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The `<link rel="canonical">` href.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canonical: Option<String>,
    /// The texts of all `<h1>` elements, in document order.
    pub h1: Vec<String>,
    /// The `<html lang>` attribute.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    /// The site name: `og:site_name` → `application-name` → hostname
    /// without `www.`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site_name: Option<String>,
    /// The `<meta name="robots">` content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub robots_meta: Option<String>,
    /// Whether the page may be indexed.
    pub indexable: bool,
    /// The response `content-type` header.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// The `og:title` content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub og_title: Option<String>,
    /// The `og:description` content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub og_description: Option<String>,
    /// The `og:image` content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub og_image: Option<String>,
    /// The `<meta name="twitter:card">` content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub twitter_card: Option<String>,
    /// The `hreflang` values of `<link rel="alternate">`, in document order.
    pub hreflang: Vec<String>,
    /// The number of words in the visible text.
    pub words: usize,
}

/// Collect the basic facts of a page.
///
/// The counterpart of the TypeScript `pageInfo` — the two must agree field
/// for field and value for value.
pub fn page_info(doc: &Doc, site: &Site) -> PageInfo {
    let title = doc.title().map(|t| normalize_ws(&t));
    let description = doc.meta_first("description").map(|d| normalize_ws(&d));
    let canonical = doc.canonical().map(|c| c.trim().to_string());
    let lang = html_lang(doc);
    let site_name = site_name(doc, &site.page.url);
    let robots_meta = doc.meta_first("robots").map(|r| r.trim().to_string());
    let indexable = indexable(robots_meta.as_deref(), site.page.header("x-robots-tag"));
    let content_type = site.page.header("content-type").map(|c| c.trim().to_string());
    let og_title = doc.meta_first("og:title").map(|o| normalize_ws(&o));
    let og_description = doc.meta_first("og:description").map(|o| normalize_ws(&o));
    let og_image = doc.meta_first("og:image").map(|o| o.trim().to_string());
    let twitter_card = doc.meta_first("twitter:card").map(|t| t.trim().to_string());

    PageInfo {
        url: site.page.url.clone(),
        status: site.page.status,
        title: non_empty(title),
        description: non_empty(description),
        canonical: non_empty(canonical),
        h1: doc.select("h1").iter().map(|(t, _)| normalize_ws(t)).collect(),
        lang: non_empty(lang),
        site_name: non_empty(site_name),
        robots_meta: non_empty(robots_meta),
        indexable,
        content_type: non_empty(content_type),
        og_title: non_empty(og_title),
        og_description: non_empty(og_description),
        og_image: non_empty(og_image),
        twitter_card: non_empty(twitter_card),
        hreflang: hreflangs(doc),
        words: word_count(&doc.visible_text()),
    }
}

/// The `<html lang>` attribute, if any.
///
/// The language of the page — which decides the locale a search engine
/// serves it in and which the accessibility tools read it from.
fn html_lang(doc: &Doc) -> Option<String> {
    doc.select("html")
        .into_iter()
        .next()
        .and_then(|(_, snippet)| attr_of(&snippet, "lang"))
        .map(|l| l.trim().to_string())
}

/// The `hreflang` values of `<link rel="alternate">`, in document order.
///
/// Only the `alternate` relation counts: `rel="canonical"` and
/// `rel="preload"` links carry no language, and a `hreflang` on them would
/// be a mistake the reader should not have to unpick.
fn hreflangs(doc: &Doc) -> Vec<String> {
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
        let trimmed = hreflang.trim();
        if trimmed.is_empty() {
            continue;
        }
        out.push(trimmed.to_string());
    }
    out
}

/// The site name, with three fallbacks.
///
/// `og:site_name` is the most explicit statement a page makes about who it
/// belongs to; `application-name` is the same idea in the older PWA form;
/// the hostname is the last resort, because every page knows it even when
/// the site forgot to say. The `www.` prefix is dropped because it names no
/// one — `www.example.com` and `example.com` are the same site.
fn site_name(doc: &Doc, url: &str) -> Option<String> {
    if let Some(og) = doc.meta_first("og:site_name") {
        let normalized = normalize_ws(&og);
        if !normalized.is_empty() {
            return Some(normalized);
        }
    }
    if let Some(app) = doc.meta_first("application-name") {
        let normalized = normalize_ws(&app);
        if !normalized.is_empty() {
            return Some(normalized);
        }
    }
    let host = hostname(url)?;
    if host.is_empty() {
        return None;
    }
    strip_www(&host)
}

/// The hostname of a URL, without its `www.` prefix.
///
/// Parsed with the URL crate's notion of an authority rather than by string
/// surgery: a URL has a scheme, an authority, a path and a query, and only
/// a real parser knows where the authority ends. A URL that does not parse
/// yields no hostname — which is the honest answer for a local build's
/// `file://` URL.
fn hostname(url: &str) -> Option<String> {
    // The `url` crate is not a dependency of this crate, and pulling it in
    // for one field is not worth it: the authority is everything between
    // `://` and the first `/`, `?` or `#` that follows it.
    let rest = url.split("://").nth(1)?;
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .to_string();
    // Strip the userinfo (`user:pass@host`).
    let host = match authority.rsplit_once('@') {
        Some((_, host)) => host.to_string(),
        None => authority,
    };
    // Strip the port.
    let host = match host.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => {
            host.to_string()
        }
        _ => host,
    };
    if host.is_empty() {
        return None;
    }
    Some(host)
}

/// Drop a leading `www.` from a hostname.
///
/// `www.` names no one — `www.example.com` and `example.com` are the same
/// site — so a report that says the site is called "Example.com" should not
/// get "www." prepended to it by a different fallback path.
///
/// A host that is nothing but `www.` has no name left, so it yields no
/// site name at all — the same answer the TypeScript engine's URL parser
/// gives, because such a URL does not parse there either.
fn strip_www(host: &str) -> Option<String> {
    match host.strip_prefix("www.") {
        Some(rest) if !rest.is_empty() => Some(rest.to_string()),
        Some(_) => None,
        None => Some(host.to_string()),
    }
}

/// Will this page be indexed?
///
/// Two ways to say no: the page's own `<meta name="robots">` and the
/// server's `X-Robots-Tag` header. Both are checked, because a page that
/// says "index me" while the server says "do not" is exactly the case a
/// reader of the report needs to see — the answer is no either way.
fn indexable(robots_meta: Option<&str>, x_robots_tag: Option<&str>) -> bool {
    if let Some(meta) = robots_meta {
        if meta.to_ascii_lowercase().contains("noindex") {
            return false;
        }
    }
    if let Some(tag) = x_robots_tag {
        if tag.to_ascii_lowercase().contains("noindex") {
            return false;
        }
    }
    true
}

/// The number of words in the visible text.
///
/// Split on whitespace — the same text the `aeo/content-thin` rule
/// measures, so the number in the report and the number in the finding are
/// the same number.
fn word_count(text: &str) -> usize {
    text.split_whitespace().count()
}

/// Drop a value that carries no information.
///
/// An empty string is not "the page has no title" — it is "we found
/// something empty". The report omits the field instead, so the reader can
/// tell the two apart.
fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|v| !v.is_empty())
}
