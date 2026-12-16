//! The llms.txt link extraction — and the link checker's safety rules.
//!
//! `extract_llms_links` is the reconciliation contract between the two
//! engines: the Rust one and the TypeScript one must return the same list
//! for the same body. A link that one engine checks and the other does not
//! would produce two different reports for one site.
//!
//! The TypeScript side has the mirror-image test in
//! `aeolint/sdk/test/page.test.ts`.

use aeolint::links::{is_fetchable_host, is_fetchable_url, is_ip_literal};
use aeolint::llms::extract_llms_links;

#[test]
fn the_links_of_a_well_formed_llms_txt_are_found() {
    let body = "# Example\n\n> An example site.\n\n## Docs\n- [Getting started](https://example.com/docs/start): how to begin.\n- [Pricing](https://example.com/pricing): plans and limits.\n";
    assert_eq!(
        extract_llms_links(body),
        vec![
            "https://example.com/docs/start".to_string(),
            "https://example.com/pricing".to_string(),
        ]
    );
}

#[test]
fn the_order_of_first_appearance_is_preserved() {
    let body = "- [B](https://example.com/b)\n- [A](https://example.com/a)\n";
    assert_eq!(
        extract_llms_links(body),
        vec![
            "https://example.com/b".to_string(),
            "https://example.com/a".to_string(),
        ]
    );
}

#[test]
fn a_duplicated_link_is_listed_once() {
    let body = "- [One](https://example.com/a): x\n- [One again](https://example.com/a): y\n";
    assert_eq!(
        extract_llms_links(body),
        vec!["https://example.com/a".to_string()]
    );
}

#[test]
fn a_link_in_prose_counts_too() {
    // An llms.txt may mention a page in a sentence rather than in a list
    // item, and that page is still one the file claims exists.
    let body = "See [the guide](https://example.com/guide) for details.\n";
    assert_eq!(
        extract_llms_links(body),
        vec!["https://example.com/guide".to_string()]
    );
}

#[test]
fn a_link_inside_a_code_fence_is_not_a_link() {
    let body = "# Example\n\n```markdown\n- [Not a link](https://example.com/fake)\n```\n\n- [A real one](https://example.com/real): yes.\n";
    assert_eq!(
        extract_llms_links(body),
        vec!["https://example.com/real".to_string()]
    );
}

#[test]
fn a_body_without_links_has_no_links() {
    assert!(extract_llms_links("# Example\n\n> Just a summary.\n").is_empty());
    assert!(extract_llms_links("").is_empty());
}

#[test]
fn an_ip_literal_host_is_recognised_in_every_disguise() {
    for host in [
        "127.0.0.1",
        "169.254.169.254",
        "10.0.0.1",
        "192.168.1.1",
        "2130706433",  // decimal
        "0x7f.1",      // hex
        "0177.0.0.1",  // octal
        "127.1",       // shortened
        "::1",
        "[::1]",
    ] {
        assert!(is_ip_literal(host), "{host} should be an IP literal");
    }
    for host in ["example.com", "www.example.com", "sub.example.co.uk"] {
        assert!(!is_ip_literal(host), "{host} should not be an IP literal");
    }
}

#[test]
fn an_ip_literal_host_is_never_fetched() {
    // The whole class is refused: the address itself is the problem, and we
    // cannot tell whether it is public without resolving it.
    for host in [
        "127.0.0.1",
        "169.254.169.254",
        "10.0.0.1",
        "192.168.1.1",
        "172.16.0.1",
        "::1",
    ] {
        assert!(!is_fetchable_host(host), "{host} must not be fetched");
    }
}

#[test]
fn an_internal_hostname_is_never_fetched() {
    for host in [
        "metadata.google.internal",
        "metadata.goog",
        "instance-data",
        "metadata.azure.com",
        "printer.local",
        "db.internal",
        "thing.localhost",
    ] {
        assert!(!is_fetchable_host(host), "{host} must not be fetched");
    }
}

#[test]
fn an_ordinary_domain_is_fetched() {
    for host in ["example.com", "www.example.com", "docs.example.com"] {
        assert!(is_fetchable_host(host), "{host} should be fetchable");
    }
}

#[test]
fn a_url_with_the_wrong_scheme_is_not_fetched() {
    assert!(!is_fetchable_url("file:///etc/passwd"));
    assert!(!is_fetchable_url("javascript:alert(1)"));
    assert!(!is_fetchable_url("data:text/html,<h1>x</h1>"));
    assert!(!is_fetchable_url("not a url at all"));
}

#[test]
fn a_url_with_credentials_is_not_fetched() {
    // `http://ok.example.com@evil.example/` — the user sees one host and
    // the request goes to another.
    assert!(!is_fetchable_url("http://ok.example.com@evil.example/"));
}

#[test]
fn an_ordinary_url_is_fetched() {
    assert!(is_fetchable_url("https://example.com/page"));
    assert!(is_fetchable_url("http://example.com/page"));
    assert!(is_fetchable_url("https://example.com:8443/page"));
}
