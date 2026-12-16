//! Tests for the `page` block — the basics of the audited document.
//!
//! The reconciliation with the TypeScript engine is pinned in
//! `page_parity.rs`; these tests cover the semantics that one case cannot.

use std::collections::HashMap;

use aeolint::page::page_info;
use aeolint::rules::common::Doc;
use aeolint::site::{Page, Resources, Site, Target};

/// Build a site around a page body, with the given URL and headers.
fn site(html: &str, url: &str, headers: Vec<(&str, &str)>) -> Site {
    let mut map = HashMap::new();
    for (k, v) in headers {
        map.insert(k.to_string(), v.to_string());
    }
    Site {
        target: Target::Url(url.to_string()),
        page: Page { url: url.to_string(), html: html.to_string(), status: 200, headers: map },
        resources: Resources::default(),
        root: None,
    }
}

/// The `page` block of a page body, audited at the default URL.
fn info(html: &str) -> aeolint::PageInfo {
    let s = site(html, "https://example.com/", vec![]);
    let doc = Doc::new(&s.page.html);
    page_info(&doc, &s)
}

// ---------------------------------------------------------------------------
// What the page is
// ---------------------------------------------------------------------------

#[test]
fn the_title_is_read_and_its_whitespace_is_collapsed() {
    let info = info("<html><head><title>  A   spaced\n\t title  </title></head><body></body></html>");
    assert_eq!(info.title.as_deref(), Some("A spaced title"));
}

#[test]
fn a_page_without_a_title_has_no_title_field() {
    // Not an empty string: "the page has no title" and "the title is
    // empty" are different facts, and only the first is worth reporting.
    let info = info("<html><head></head><body></body></html>");
    assert_eq!(info.title, None);
}

#[test]
fn an_empty_title_has_no_title_field() {
    let info = info("<html><head><title>   </title></head><body></body></html>");
    assert_eq!(info.title, None);
}

#[test]
fn the_description_is_read() {
    let info = info(
        "<html><head><meta name=\"description\" content=\"A description\"></head><body></body></html>",
    );
    assert_eq!(info.description.as_deref(), Some("A description"));
}

#[test]
fn the_canonical_is_read() {
    let info = info(
        "<html><head><link rel=\"canonical\" href=\"https://example.com/page\"></head><body></body></html>",
    );
    assert_eq!(info.canonical.as_deref(), Some("https://example.com/page"));
}

#[test]
fn every_h1_is_read_in_document_order() {
    let info = info("<html><body><h1>One</h1><p>x</p><h1>Two</h1></body></html>");
    assert_eq!(info.h1, vec!["One".to_string(), "Two".to_string()]);
}

#[test]
fn a_page_without_an_h1_has_an_empty_list() {
    let info = info("<html><body><p>x</p></body></html>");
    assert!(info.h1.is_empty());
}

#[test]
fn the_language_is_read_from_the_html_element() {
    let info = info("<html lang=\"fr\"><head><title>T</title></head><body></body></html>");
    assert_eq!(info.lang.as_deref(), Some("fr"));
}

#[test]
fn a_page_without_a_language_has_no_language_field() {
    let info = info("<html><head><title>T</title></head><body></body></html>");
    assert_eq!(info.lang, None);
}

// ---------------------------------------------------------------------------
// Who the site is
// ---------------------------------------------------------------------------

#[test]
fn og_site_name_wins_over_the_hostname() {
    let info = info(
        "<html><head><meta property=\"og:site_name\" content=\"My Site\"></head><body></body></html>",
    );
    assert_eq!(info.site_name.as_deref(), Some("My Site"));
}

#[test]
fn application_name_is_the_second_fallback() {
    let info = info(
        "<html><head><meta name=\"application-name\" content=\"App Name\"></head><body></body></html>",
    );
    assert_eq!(info.site_name.as_deref(), Some("App Name"));
}

#[test]
fn og_site_name_wins_over_application_name() {
    let info = info(
        "<html><head><meta property=\"og:site_name\" content=\"OG\"><meta name=\"application-name\" content=\"App\"></head><body></body></html>",
    );
    assert_eq!(info.site_name.as_deref(), Some("OG"));
}

#[test]
fn the_hostname_is_the_last_fallback() {
    let info = info("<html><head><title>T</title></head><body></body></html>");
    assert_eq!(info.site_name.as_deref(), Some("example.com"));
}

#[test]
fn the_www_prefix_is_dropped_from_the_hostname() {
    let s = site("<html><head><title>T</title></head><body></body></html>", "https://www.example.com/", vec![]);
    let doc = Doc::new(&s.page.html);
    let info = page_info(&doc, &s);
    assert_eq!(info.site_name.as_deref(), Some("example.com"));
}

#[test]
fn a_local_build_has_no_site_name() {
    // A `file://` URL has no host, so there is no name to report.
    let s = site("<html><head><title>T</title></head><body></body></html>", "file:///tmp/build/index.html", vec![]);
    let doc = Doc::new(&s.page.html);
    let info = page_info(&doc, &s);
    assert_eq!(info.site_name, None);
}

// ---------------------------------------------------------------------------
// Whether the page is indexed
// ---------------------------------------------------------------------------

#[test]
fn a_page_without_any_directive_is_indexable() {
    let info = info("<html><head><title>T</title></head><body></body></html>");
    assert!(info.indexable);
}

#[test]
fn a_robots_meta_saying_noindex_makes_the_page_unindexable() {
    let info = info(
        "<html><head><meta name=\"robots\" content=\"noindex, nofollow\"></head><body></body></html>",
    );
    assert!(!info.indexable);
    assert_eq!(info.robots_meta.as_deref(), Some("noindex, nofollow"));
}

#[test]
fn an_x_robots_tag_saying_noindex_makes_the_page_unindexable() {
    let s = site(
        "<html><head><title>T</title></head><body></body></html>",
        "https://example.com/",
        vec![("x-robots-tag", "noindex")],
    );
    let doc = Doc::new(&s.page.html);
    let info = page_info(&doc, &s);
    assert!(!info.indexable);
}

#[test]
fn an_x_robots_tag_without_noindex_leaves_the_page_indexable() {
    let s = site(
        "<html><head><title>T</title></head><body></body></html>",
        "https://example.com/",
        vec![("x-robots-tag", "max-snippet:-1")],
    );
    let doc = Doc::new(&s.page.html);
    let info = page_info(&doc, &s);
    assert!(info.indexable);
}

// ---------------------------------------------------------------------------
// The rest
// ---------------------------------------------------------------------------

#[test]
fn the_hreflang_values_are_read_in_document_order() {
    let info = info(
        "<html><head><link rel=\"alternate\" hreflang=\"en\" href=\"x\"><link rel=\"alternate\" hreflang=\"de\" href=\"y\"></head><body></body></html>",
    );
    assert_eq!(info.hreflang, vec!["en".to_string(), "de".to_string()]);
}

#[test]
fn only_alternate_links_carry_a_hreflang() {
    // A `hreflang` on a `preload` link is a mistake, not a language.
    let info = info(
        "<html><head><link rel=\"preload\" hreflang=\"zz\" href=\"z\"><link rel=\"canonical\" href=\"c\"></head><body></body></html>",
    );
    assert!(info.hreflang.is_empty());
}

#[test]
fn the_word_count_measures_the_visible_text() {
    let info = info("<html><body><p>One two three</p><p>Four five</p></body></html>");
    assert_eq!(info.words, 5);
}

#[test]
fn an_empty_page_has_no_words() {
    let info = info("<html><body></body></html>");
    assert_eq!(info.words, 0);
}

#[test]
fn the_content_type_header_is_read() {
    let s = site(
        "<html><head><title>T</title></head><body></body></html>",
        "https://example.com/",
        vec![("content-type", "text/html; charset=utf-8")],
    );
    let doc = Doc::new(&s.page.html);
    let info = page_info(&doc, &s);
    assert_eq!(info.content_type.as_deref(), Some("text/html; charset=utf-8"));
}

#[test]
fn the_opengraph_and_twitter_fields_are_read() {
    let info = info(
        "<html><head><meta property=\"og:title\" content=\"OG T\"><meta property=\"og:description\" content=\"OG D\"><meta property=\"og:image\" content=\"https://example.com/i.png\"><meta name=\"twitter:card\" content=\"summary\"></head><body></body></html>",
    );
    assert_eq!(info.og_title.as_deref(), Some("OG T"));
    assert_eq!(info.og_description.as_deref(), Some("OG D"));
    assert_eq!(info.og_image.as_deref(), Some("https://example.com/i.png"));
    assert_eq!(info.twitter_card.as_deref(), Some("summary"));
}

#[test]
fn the_url_and_the_status_come_from_the_response() {
    let s = site("<html><head><title>T</title></head><body></body></html>", "https://example.com/x", vec![]);
    let mut s = s;
    s.page.status = 404;
    let doc = Doc::new(&s.page.html);
    let info = page_info(&doc, &s);
    assert_eq!(info.url, "https://example.com/x");
    assert_eq!(info.status, 404);
}
