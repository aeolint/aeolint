//! The links an llms.txt points at.
//!
//! An llms.txt is a markdown file, so its links are markdown links:
//! `- [Title](https://example.com/page): description`. A caller that wants
//! to *check* the links — rather than merely judge their formatting — needs
//! the URLs, so this module pulls them out.
//!
//! This is the Rust half of the pair; the TypeScript engine has
//! `aeolint/sdk/src/page.ts`. The two implementations are the reconciliation
//! contract: the same body must produce the same list, because a link that
//! one engine checks and the other does not would produce two different
//! reports for one site.

use regex::Regex;
use std::sync::OnceLock;

/// The markdown link pattern.
///
/// The shape is `[text](url)` — the text is anything but `]` and a newline,
/// the URL is anything but `)` and whitespace. The URL deliberately does
/// **not** allow parentheses: markdown itself has no escaping for them, and
/// an llms.txt that wants one writes `%28`. Keeping the pattern strict is
/// what lets the two engines agree on the same link list.
fn md_link() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\[([^\]\n]*)\]\(([^)\s]+)\)").expect("valid regex"))
}

/// The links an llms.txt points at.
///
/// The rules are:
/// - links are taken from anywhere in the body, not only from list items —
///   an llms.txt may mention a page in prose, and that page is still a page
///   the file claims exists;
/// - a link inside a fenced code block is **not** a link — a code sample
///   showing the markdown syntax is not a claim about the site;
/// - duplicates are collapsed, keeping the first occurrence: the same URL
///   listed twice is one page, and checking it twice would be wasted work;
/// - the order of first appearance is preserved, so the result reads in the
///   same order as the file.
pub fn extract_llms_links(body: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut in_fence = false;

    for line in body.split('\n') {
        // A fence opens with ``` or ~~~ and closes with the same marker. The
        // marker itself is not tracked — any fence toggles the state, which
        // is what a reader of the file would assume.
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }

        for caps in md_link().captures_iter(line) {
            let url = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            if url.is_empty() || !seen.insert(url.to_string()) {
                continue;
            }
            out.push(url.to_string());
        }
    }

    out
}
