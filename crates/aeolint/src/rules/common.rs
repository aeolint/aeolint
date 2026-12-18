//! Shared HTML parsing helpers used by both rule modules.

use regex::Regex;
use scraper::{ElementRef, Html, Selector};
use std::sync::OnceLock;

/// A parsed document with lazily-computed selectors.
pub struct Doc {
    pub html: Html,
    pub raw: String,
}

impl Doc {
    pub fn new(raw: &str) -> Doc {
        Doc { html: Html::parse_document(raw), raw: raw.to_string() }
    }

    /// All elements matching a CSS selector, as `(text, outer_html)`.
    ///
    /// The second element is the element's *own* markup (opening tag plus
    /// attributes), so void elements such as `<meta>` and `<link>` still carry
    /// their attributes.
    ///
    /// A selector that does not parse is a **bug in the rule**, not a fact
    /// about the page. Silently returning an empty set would turn a typo
    /// into "the page has nothing", so the failure is reported on stderr
    /// and the selector is skipped — loudly, not silently.
    pub fn select(&self, selector: &str) -> Vec<(String, String)> {
        let sel = match Selector::parse(selector) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("aeolint: invalid CSS selector {selector:?}: {e}");
                return Vec::new();
            }
        };
        self.html
            .select(&sel)
            .map(|el| {
                let text = el.text().collect::<Vec<_>>().join(" ").trim().to_string();
                (text, outer_html(&el))
            })
            .collect()
    }

    /// All `content` values of `<meta>` tags whose `name` or `property`
    /// matches the given key (case-insensitive).
    pub fn meta_content(&self, key: &str) -> Vec<String> {
        self.select("meta").into_iter().filter_map(|(_, snippet)| {
            let name = attr_of(&snippet, "name").or_else(|| attr_of(&snippet, "property"));
            match name {
                Some(n) if n.eq_ignore_ascii_case(key) => attr_of(&snippet, "content"),
                _ => None,
            }
        }).collect()
    }

    /// The first `content` value for a meta key, if any.
    pub fn meta_first(&self, key: &str) -> Option<String> {
        self.meta_content(key).into_iter().next()
    }

    /// The `<title>` text of the document.
    pub fn title(&self) -> Option<String> {
        self.select("title").into_iter().next().map(|(t, _)| t)
    }

    /// The `<link rel="canonical">` href, if any.
    pub fn canonical(&self) -> Option<String> {
        self.select("link").into_iter().find_map(|(_, snippet)| {
            let rel = attr_of(&snippet, "rel")?;
            if !rel.eq_ignore_ascii_case("canonical") {
                return None;
            }
            attr_of(&snippet, "href").map(|h| h.trim().to_string())
        })
    }

    /// The answer-first pairs: every `<h2>` / `<h3>` and the paragraph that
    /// answers it.
    ///
    /// The paragraph is found by walking the heading's **siblings** — the
    /// nodes that share its parent — not by searching the whole document.
    /// That distinction matters: a page with two sections has two `<p>`
    /// elements, and only the one right after the heading belongs to it.
    /// Walking siblings is also what makes "the next heading ends the
    /// section" fall out naturally.
    ///
    /// The walk stops at the next heading (the paragraph belongs to that
    /// heading instead), at a non-empty `<p>` (that is the answer), or after
    /// `max_steps` siblings. Empty `<p>` elements are skipped — they are
    /// spacing, not an answer.
    pub fn answer_first_pairs(&self, max_steps: usize) -> Vec<(String, Option<String>)> {
        let sel = match Selector::parse("h2, h3") {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let mut out = Vec::new();
        for el in self.html.select(&sel) {
            let title = el.text().collect::<Vec<_>>().join(" ").trim().to_string();
            if title.is_empty() {
                // An empty heading says nothing, so there is nothing to
                // answer. Skipping it keeps the report free of findings
                // about headings the reader cannot see either.
                continue;
            }
            out.push((title, first_sibling_paragraph(el, max_steps)));
        }
        out
    }

    /// The visible text of the body.
    ///
    /// Scripts and styles are **not** stripped. `scraper::ElementRef::text()`
    /// walks every descendant text node, and the contents of `<script>` and
    /// `<style>` are text nodes, so their source ends up in the result. That
    /// is the behaviour both engines implement — the TypeScript port
    /// reproduces it exactly — so the two stay reconciled.
    pub fn visible_text(&self) -> String {
        let mut text = String::new();
        for (t, _) in self.select("body") {
            text.push_str(&t);
        }
        if text.trim().is_empty() {
            for (t, _) in self.select("html") {
                text.push_str(&t);
            }
        }
        normalize_ws(&text)
    }
}

/// The first non-empty `<p>` among the siblings that follow an element.
///
/// The walk is deliberately narrow:
///
/// - **Text nodes are skipped.** The whitespace between two tags is a text
///   node; treating it as "the next thing" would spend the step budget
///   without ever finding a paragraph.
/// - **A heading stops the walk.** The paragraph after the next heading
///   belongs to *that* heading, so reporting it here would double-count it.
/// - **Only `<p>` counts.** A `<div>` or a `<ul>` is not the answer
///   paragraph; we keep looking past them for the `<p>` that is.
/// - **Empty paragraphs are skipped.** They are vertical spacing, not an
///   answer.
///
/// `max_steps` bounds the walk so that a heading followed by a hundred
/// `<div>`s does not cost a hundred comparisons.
fn first_sibling_paragraph(el: ElementRef<'_>, max_steps: usize) -> Option<String> {
    let mut node = el.next_sibling();
    let mut steps = 0usize;
    while steps < max_steps {
        steps += 1;
        let sibling = node?;
        node = sibling.next_sibling();

        // Text nodes carry no answer; skip them.
        if sibling.value().is_text() {
            continue;
        }
        let Some(element) = sibling.value().as_element() else {
            continue;
        };
        let tag = element.name();
        if is_heading_tag(tag) {
            // The next section starts here; its paragraph is not ours.
            return None;
        }
        if tag != "p" {
            continue;
        }
        // Collect the paragraph's text the same way `Doc::select` does:
        // every descendant text node, joined with a single space.
        let text = match ElementRef::wrap(sibling) {
            Some(el) => el.text().collect::<Vec<_>>().join(" ").trim().to_string(),
            None => continue,
        };
        if text.is_empty() {
            // An empty paragraph is spacing, not an answer — keep looking.
            continue;
        }
        return Some(text);
    }
    None
}

/// Is this tag a heading?
fn is_heading_tag(tag: &str) -> bool {
    matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

/// Build the opening tag of an element, including its attributes.
///
/// `scraper::ElementRef` does not expose outer HTML directly, so the tag is
/// reconstructed from the element name and its attribute list.
pub fn outer_html(el: &scraper::ElementRef) -> String {
    let mut out = String::new();
    out.push('<');
    out.push_str(el.value().name());
    for (name, value) in el.value().attrs() {
        out.push(' ');
        out.push_str(name);
        out.push_str("=\"");
        out.push_str(&value.replace('"', "&quot;"));
        out.push('"');
    }
    out.push('>');
    out
}

/// Does the element carry an inline event handler (`onclick` and friends)?
///
/// An anchor without an `href` is a placeholder per the HTML spec — unless
/// a script is attached to it, in which case it is the link for a human and
/// nothing at all for a crawler.
pub fn has_event_handler(snippet: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r#"(?i)\b([a-zA-Z_:][-a-zA-Z0-9_:.]*)\s*=\s*("([^"]*)"|'([^']*)'|([^\s"'>]+))"#)
            .expect("valid regex")
    });
    for cap in re.captures_iter(snippet) {
        let name = cap.get(1).map(|m| m.as_str()).unwrap_or_default();
        if name.to_ascii_lowercase().starts_with("on") {
            return true;
        }
    }
    false
}

/// Extract an attribute from a raw HTML snippet.
pub fn attr_of(snippet: &str, attr: &str) -> Option<String> {    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r#"(?i)\b([a-zA-Z_:][-a-zA-Z0-9_:.]*)\s*=\s*("([^"]*)"|'([^']*)'|([^\s"'>]+))"#)
            .expect("valid regex")
    });
    for cap in re.captures_iter(snippet) {
        let name = cap.get(1).map(|m| m.as_str()).unwrap_or_default();
        if !name.eq_ignore_ascii_case(attr) {
            continue;
        }
        let value = cap
            .get(3)
            .or_else(|| cap.get(4))
            .or_else(|| cap.get(5))
            .map(|m| m.as_str().to_string());
        return value;
    }
    None
}

/// Collapse all whitespace runs into single spaces.
pub fn normalize_ws(s: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\s+").expect("valid regex"));
    re.replace_all(s, " ").trim().to_string()
}

/// Count the characters of a string as a user would see them in a browser.
pub fn display_len(s: &str) -> usize {
    s.chars().count()
}

/// A sentence-ish heading heuristic: does the heading read like a question?
pub fn looks_like_question(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    if t.ends_with('?') {
        return true;
    }
    let lower = t.to_ascii_lowercase();
    ["what ", "how ", "why ", "when ", "where ", "which ", "who "]
        .iter()
        .any(|p| lower.starts_with(p))
}

/// Does the text start with one of the What / How / Why question words?
pub fn question_word(text: &str) -> Option<&'static str> {
    let lower = text.trim().to_ascii_lowercase();
    for w in ["what", "how", "why", "when", "where", "which", "who"] {
        if lower.starts_with(&format!("{w} ")) {
            return Some(w);
        }
    }
    None
}
