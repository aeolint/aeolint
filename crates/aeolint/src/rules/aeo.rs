//! Module B — AEO (Answer Engine Optimization) and GEO
//! (Generative Engine Optimization) rules.
//!
//! These are the increment on top of technical SEO: they check whether AI
//! crawlers can reach the page, whether the page is machine-readable, and
//! whether its prose is shaped the way answer engines quote it.

use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

use crate::finding::{Finding, Severity};
use crate::rules::common::{display_len, looks_like_question, normalize_ws, question_word, Doc};
use crate::site::Resources;

/// Rule id prefix for this family.
pub const FAMILY: &str = "aeo";

/// The AI crawlers we care about, with a short label.
pub const AI_CRAWLERS: &[(&str, &str)] = &[
    ("OAI-SearchBot", "OpenAI search index (ChatGPT citations)"),
    ("GPTBot", "OpenAI model training crawler"),
    ("ClaudeBot", "Anthropic crawler"),
    ("PerplexityBot", "Perplexity answer engine"),
    ("Google-Extended", "Google AI/Gemini grounding"),
];

/// Run every AEO/GEO rule.
pub fn run(doc: &Doc, resources: &Resources) -> Vec<Finding> {
    let mut findings = Vec::new();
    findings.extend(ai_crawler_rule(resources));
    findings.extend(llms_txt_rule(resources));
    findings.extend(json_ld_rule(doc));
    findings.extend(ai_friendly_rule(doc));
    findings
}

/// AEO-01 — AI crawlers must not be blocked in robots.txt.
pub fn ai_crawler_rule(resources: &Resources) -> Vec<Finding> {
    let mut out = Vec::new();
    let robots = match &resources.robots_txt {
        Some(r) => r,
        None => {
            out.push(
                Finding::new(
                    "aeo/ai-crawlers-robots-missing",
                    FAMILY,
                    Severity::Warning,
                    "robots.txt is not available, so AI crawler access cannot be verified.",
                    "Publish a robots.txt that explicitly allows AI crawlers.",
                )
                .with_example(
                    "User-agent: OAI-SearchBot\nAllow: /\n\nUser-agent: GPTBot\nAllow: /\n\nUser-agent: ClaudeBot\nAllow: /\n\nUser-agent: PerplexityBot\nAllow: /\n\nUser-agent: Google-Extended\nAllow: /\n",
                )
                .with_location("/robots.txt"),
            );
            return out;
        }
    };

    let lower = robots.to_ascii_lowercase();
    for (bot, label) in AI_CRAWLERS {
        let lowered = bot.to_ascii_lowercase();
        let section = robots_section(&lower, &lowered);
        match section {
            Some(directives) => {
                if section_blocks(&directives) {
                    out.push(
                        Finding::new(
                            "aeo/ai-crawler-blocked",
                            FAMILY,
                            Severity::Error,
                            format!("robots.txt blocks {bot} ({label})."),
                            format!("Allow {bot} in robots.txt so AI engines can read the site."),
                        )
                        .with_example(format!("User-agent: {bot}\nAllow: /"))
                        .with_location(format!("/robots.txt ({bot})")),
                    );
                }
            }
            None => {
                out.push(
                    Finding::new(
                        "aeo/ai-crawler-not-allowed",
                        FAMILY,
                        Severity::Info,
                        format!("robots.txt has no explicit group for {bot} ({label})."),
                        format!(
                            "Add an explicit `User-agent: {bot}` + `Allow: /` group so {bot} access is unambiguous."
                        ),
                    )
                    .with_example(format!("User-agent: {bot}\nAllow: /"))
                    .with_location(format!("/robots.txt ({bot})")),
                );
            }
        }
    }
    out
}

/// A parsed robots.txt group: the agents it names plus its directives.
struct RobotsGroup {
    agents: Vec<String>,
    directives: Vec<(String, String)>,
}

/// Parse robots.txt into groups.
///
/// A group starts at a `User-agent` line; consecutive `User-agent` lines
/// belong to the same group (that is how a group names several agents), and
/// the group ends at the next rule line or the next agent block.
fn parse_robots_groups(robots_lower: &str) -> Vec<RobotsGroup> {
    let mut groups: Vec<RobotsGroup> = Vec::new();
    let mut agents: Vec<String> = Vec::new();
    let mut directives: Vec<(String, String)> = Vec::new();
    // True while we are still collecting agent names for the current group.
    let mut expecting_agents = false;

    let flush = |agents: &mut Vec<String>, directives: &mut Vec<(String, String)>, groups: &mut Vec<RobotsGroup>| {
        if !agents.is_empty() {
            groups.push(RobotsGroup {
                agents: std::mem::take(agents),
                directives: std::mem::take(directives),
            });
        } else {
            directives.clear();
        }
    };

    for line in robots_lower.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = match line.split_once(':') {
            Some((k, v)) => (k.trim().to_ascii_lowercase(), v.trim().to_string()),
            None => continue,
        };
        if key == "user-agent" {
            if !expecting_agents {
                // A rule line closed the previous group.
                flush(&mut agents, &mut directives, &mut groups);
                expecting_agents = true;
            }
            agents.push(value);
        } else {
            expecting_agents = false;
            directives.push((key, value));
        }
    }
    flush(&mut agents, &mut directives, &mut groups);
    groups
}

/// Find the directives that apply to the given agent.
fn robots_section(robots_lower: &str, agent: &str) -> Option<Vec<(String, String)>> {
    parse_robots_groups(robots_lower)
        .into_iter()
        .find(|g| g.agents.iter().any(|a| a == agent))
        .map(|g| g.directives)
}

/// Does this robots group block crawling?
///
/// `Disallow: /` (or an empty `Disallow:`) blocks everything. A narrower
/// `Disallow:` still blocks the paths it names, and an explicit `Allow: /`
/// re-opens the site.
fn section_blocks(directives: &[(String, String)]) -> bool {
    let mut blocked = false;
    for (key, value) in directives {
        let val = value.trim().to_ascii_lowercase();
        match key.as_str() {
            "disallow" => {
                if val.is_empty() || val == "/" {
                    return true;
                }
                blocked = true;
            }
            "allow" => {
                if val == "/" {
                    return false;
                }
            }
            _ => {}
        }
    }
    blocked
}

/// AEO-02 — llms.txt must exist and be well-formed.
pub fn llms_txt_rule(resources: &Resources) -> Vec<Finding> {
    let mut out = Vec::new();
    let llms = match &resources.llms_txt {
        Some(c) => c,
        None => {
            out.push(
                Finding::new(
                    "aeo/llms-txt-missing",
                    FAMILY,
                    Severity::Warning,
                    "/llms.txt is missing.",
                    "Publish an /llms.txt that gives AI agents a curated map of your site.",
                )
                .with_example(
                    "# AEOLint\n\n> The all-in-one linter for SEO, AEO, and GEO.\n\n## Docs\n- [Getting started](https://example.com/docs/start): how to install and run AEOLint.",
                )
                .with_location("/llms.txt"),
            );
            return out;
        }
    };

    let trimmed = llms.trim();
    if trimmed.is_empty() {
        out.push(
            Finding::new(
                "aeo/llms-txt-empty",
                FAMILY,
                Severity::Error,
                "/llms.txt is empty.",
                "Fill /llms.txt with an H1 title, a blockquote summary and links to key pages.",
            )
            .with_location("/llms.txt"),
        );
        return out;
    }

    // H1 title.
    let h1 = llms
        .lines()
        .find(|l| l.trim_start().starts_with("# "))
        .map(|l| l.trim_start().trim_start_matches("# ").trim().to_string());
    match h1 {
        None => out.push(
            Finding::new(
                "aeo/llms-txt-title-missing",
                FAMILY,
                Severity::Warning,
                "/llms.txt has no H1 title (a line starting with `# `).",
                "Start the file with an H1 describing the site, e.g. `# Your Site Name`.",
            )
            .with_location("/llms.txt"),
        ),
        Some(title) => {
            if display_len(&title) < 3 {
                out.push(
                    Finding::new(
                        "aeo/llms-txt-title-missing",
                        FAMILY,
                        Severity::Warning,
                        "The /llms.txt H1 title is empty or too short.",
                        "Give the /llms.txt H1 a descriptive site name.",
                    )
                    .with_location("/llms.txt"),
                );
            }
        }
    }

    // Blockquote summary.
    if !llms.lines().any(|l| l.trim_start().starts_with("> ")) {
        out.push(
            Finding::new(
                "aeo/llms-txt-summary-missing",
                FAMILY,
                Severity::Info,
                "/llms.txt has no blockquote summary (a line starting with `> `).",
                "Add a one-line blockquote summary right under the H1.",
            )
            .with_example("> A one-sentence summary of what this site offers.")
            .with_location("/llms.txt"),
        );
    }

    // Link format: markdown links with a colon-separated description.
    let link_re = Regex::new(r"^\s*[-*]\s*\[([^\]]+)\]\(([^)]+)\)\s*:\s*(.+)$").expect("valid regex");
    let mut links = 0usize;
    let mut bad_links = 0usize;
    for line in llms.lines() {
        let l = line.trim();
        if !l.starts_with("- ") && !l.starts_with("* ") {
            continue;
        }
        links += 1;
        if link_re.is_match(l) {
            continue;
        }
        // A link that exists but lacks the `: description` suffix.
        if Regex::new(r"^\s*[-*]\s*\[[^\]]+\]\([^)]+\)\s*$").expect("valid regex").is_match(l) {
            bad_links += 1;
        }
    }
    if links == 0 {
        out.push(
            Finding::new(
                "aeo/llms-txt-links-missing",
                FAMILY,
                Severity::Warning,
                "/llms.txt contains no links to key pages.",
                "List the important pages as `- [Title](url): description` entries.",
            )
            .with_location("/llms.txt"),
        );
    } else if bad_links > 0 {
        out.push(
            Finding::new(
                "aeo/llms-txt-link-format",
                FAMILY,
                Severity::Info,
                format!("{bad_links} link(s) in /llms.txt lack the `: description` suffix."),
                "Use the format `- [Title](https://url): short description` for every link.",
            )
            .with_example("- [Pricing](https://example.com/pricing): plans and limits.")
            .with_location("/llms.txt"),
        );
    }

    out
}

/// The JSON-LD types we consider important for answer engines.
const IMPORTANT_SCHEMA_TYPES: &[&str] = &["FAQPage", "HowTo", "Article", "Organization"];

/// AEO-03 — JSON-LD structured data must exist, parse, and use useful types.
pub fn json_ld_rule(doc: &Doc) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut jsonld: Vec<String> = Vec::new();

    // Walk every <script> element and read its text body. JSON-LD is either
    // marked with type="application/ld+json" or is recognizable by its shape.
    let sel = match scraper::Selector::parse("script") {
        Ok(s) => s,
        Err(_) => return out,
    };
    for el in doc.html.select(&sel) {
        let body = el.text().collect::<String>();
        let body = body.trim();
        if body.is_empty() {
            continue;
        }
        let is_ld = el
            .value()
            .attr("type")
            .map(|t| t.trim().eq_ignore_ascii_case("application/ld+json"))
            .unwrap_or(false);
        let looks_like_json = body.starts_with('{')
            || body.starts_with('[')
            || body.contains("\"@context\"")
            || body.contains("\"@type\"");
        if !is_ld && !looks_like_json {
            continue;
        }
        let candidate = strip_json_islands(body);
        if candidate.is_empty() {
            continue;
        }
        if !jsonld.iter().any(|b| b.trim() == candidate.trim()) {
            jsonld.push(candidate);
        }
    }

    if jsonld.is_empty() {
        out.push(
            Finding::new(
                "aeo/jsonld-missing",
                FAMILY,
                Severity::Warning,
                "No JSON-LD structured data found.",
                "Add a JSON-LD block so answer engines can classify and quote the page.",
            )
            .with_example(
                "<script type=\"application/ld+json\">\n{\n  \"@context\": \"https://schema.org\",\n  \"@type\": \"FAQPage\",\n  \"mainEntity\": []\n}\n</script>",
            )
            .with_location("head > script[type=\"application/ld+json\"]"),
        );
        return out;
    }

    let mut types: Vec<String> = Vec::new();
    for block in &jsonld {
        let value: Value = match serde_json::from_str(block.trim()) {
            Ok(v) => v,
            Err(e) => {
                out.push(
                    Finding::new(
                        "aeo/jsonld-invalid",
                        FAMILY,
                        Severity::Error,
                        format!("A JSON-LD block is not valid JSON: {e}."),
                        "Fix the JSON syntax so the block parses as valid JSON.",
                    )
                    .with_location("script[type=\"application/ld+json\"]"),
                );
                continue;
            }
        };
        collect_types(&value, &mut types);
    }

    let has_important = types
        .iter()
        .any(|t| IMPORTANT_SCHEMA_TYPES.iter().any(|i| i.eq_ignore_ascii_case(t)));
    if !has_important && !types.is_empty() {
        out.push(
            Finding::new(
                "aeo/jsonld-type-suboptimal",
                FAMILY,
                Severity::Info,
                format!(
                    "No high-value schema type found (found: {}).",
                    types.join(", ")
                ),
                "Add FAQPage, HowTo, Article or Organization markup — these drive AI answers.",
            )
            .with_example(
                "{\n  \"@context\": \"https://schema.org\",\n  \"@type\": \"FAQPage\",\n  \"mainEntity\": [\n    {\n      \"@type\": \"Question\",\n      \"name\": \"What is AEO?\",\n      \"acceptedAnswer\": { \"@type\": \"Answer\", \"text\": \"...\" }\n    }\n  ]\n}",
            )
            .with_location("script[type=\"application/ld+json\"]"),
        );
    }

    out
}

/// Collect `@type` values out of a JSON-LD document.
fn collect_types(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(t)) = map.get("@type") {
                out.push(t.clone());
            }
            for v in map.values() {
                collect_types(v, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_types(item, out);
            }
        }
        _ => {}
    }
}

/// Some templating engines emit stray text around the JSON; strip to the JSON island.
fn strip_json_islands(body: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?s)(\{.*\}|\[.*\])").expect("valid regex"));
    match re.captures(body) {
        Some(c) => c.get(1).map(|m| m.as_str().to_string()).unwrap_or_else(|| body.to_string()),
        None => body.to_string(),
    }
}

/// AEO-04 — content must be friendly to AI extraction.
pub fn ai_friendly_rule(doc: &Doc) -> Vec<Finding> {
    let mut out = Vec::new();
    let text = doc.visible_text();
    let text_len = display_len(&text);

    // 1. Pure-HTML text ratio: a client-rendered shell leaves AI crawlers with
    //    almost no text to quote.
    if text_len < 100 {
        out.push(
            Finding::new(
                "aeo/content-thin",
                FAMILY,
                Severity::Warning,
                format!(
                    "The page exposes only {text_len} characters of server-rendered text."
                ),
                "Server-render the main content (or pre-render it) so crawlers can read it without JavaScript.",
            )
            .with_location("body"),
        );
    }

    // 2. Question-shaped headings (What / How / Why).
    let headings = doc.select("h1, h2, h3");
    let question_headings = headings
        .iter()
        .filter(|(t, _)| looks_like_question(t))
        .count();
    if headings.is_empty() {
        out.push(
            Finding::new(
                "aeo/question-headings-missing",
                FAMILY,
                Severity::Info,
                "The page has no headings to frame answers with.",
                "Add headings that phrase the reader's question, e.g. `What is ...?`.",
            )
            .with_location("body headings"),
        );
    } else if question_headings == 0 {
        out.push(
            Finding::new(
                "aeo/question-headings-missing",
                FAMILY,
                Severity::Info,
                "No What/How/Why-style question headings were found.",
                "Phrase at least one heading as the question a reader would ask.",
            )
            .with_example("<h2>What is AEO (Answer Engine Optimization)?</h2>")
            .with_location("body headings"),
        );
    }

    // 3. First paragraph should lead with the conclusion (TL;DR).
    let first_paragraph = doc
        .select("p")
        .into_iter()
        .map(|(t, _)| t)
        .find(|t| !t.trim().is_empty());
    match first_paragraph {
        None => out.push(
            Finding::new(
                "aeo/tldr-missing",
                FAMILY,
                Severity::Info,
                "The page has no paragraph to carry a TL;DR summary.",
                "Open the content with a one- or two-sentence answer to the page's question.",
            )
            .with_location("body > p"),
        ),
        Some(p) => {
            let p = normalize_ws(&p);
            let words = p.split_whitespace().count();
            let leads_with_answer = question_word(&p).is_some()
                || p.starts_with("TL;DR")
                || p.starts_with("TL;DR:")
                || p.starts_with("In short")
                || p.starts_with("Summary:");
            if words < 12 {
                out.push(
                    Finding::new(
                        "aeo/tldr-missing",
                        FAMILY,
                        Severity::Info,
                        "The first paragraph is too short to serve as a TL;DR.",
                        "Make the opening paragraph state the answer directly in one or two sentences.",
                    )
                    .with_example(
                        "<p><strong>TL;DR:</strong> AEOLint checks SEO, AEO and GEO in one pass.</p>",
                    )
                    .with_location("body > p"),
                );
            } else if !leads_with_answer {
                out.push(
                    Finding::new(
                        "aeo/tldr-missing",
                        FAMILY,
                        Severity::Info,
                        "The first paragraph does not lead with a direct answer.",
                        "Start the content with the conclusion (or a `TL;DR:` line) before the details.",
                    )
                    .with_example(
                        "<p><strong>TL;DR:</strong> AEOLint checks SEO, AEO and GEO in one pass.</p>",
                    )
                    .with_location("body > p"),
                );
            }
        }
    }

    out
}
