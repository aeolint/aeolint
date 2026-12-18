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
use crate::AuditOptions;

/// Rule id prefix for this family.
pub const FAMILY: &str = "aeo";

/// Which class of AI crawler a bot belongs to.
///
/// The three classes are treated differently because they are different kinds
/// of visitor, and only one of them is under the site's control via
/// robots.txt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrawlerClass {
    /// Fetches pages for model training. Blocking it is a choice, not a
    /// mistake — but a choice worth stating out loud.
    Training,
    /// Fetches pages to cite in answers. Blocking this one removes the site
    /// from AI answers, which is the most expensive thing robots.txt can do.
    SearchCitation,
    /// Fetches a page on behalf of a user who asked for it. These crawlers
    /// do not consult robots.txt, so a robots.txt rule about them is a no-op
    /// — they have to be blocked at the CDN.
    UserTriggered,
}

impl CrawlerClass {
    /// The human-readable name of the class, used in messages.
    ///
    /// The spelling is the same as the TypeScript engine's (`CrawlerClass`),
    /// because both appear verbatim in the finding messages.
    pub fn label(&self) -> &'static str {
        match self {
            CrawlerClass::Training => "training",
            CrawlerClass::SearchCitation => "search-citation",
            CrawlerClass::UserTriggered => "user-triggered",
        }
    }
}

/// One AI crawler the engine knows about.
#[derive(Debug, Clone, Copy)]
pub struct AiCrawler {
    /// The bot name as it appears in a `User-agent:` line.
    pub name: &'static str,
    /// A short label for the bot itself.
    pub label: &'static str,
    /// Which class it belongs to.
    pub class: CrawlerClass,
}

/// The AI crawlers we care about, with a short label and a class.
///
/// **The list and the classes are identical in the TypeScript engine** — the
/// two SDKs reconcile against a shared corpus, and a crawler that only one
/// side knows about would silently change how many findings a page produces.
pub const AI_CRAWLERS: &[AiCrawler] = &[
    // --- search citation: blocking these hides the site from AI answers ---
    AiCrawler {
        name: "OAI-SearchBot",
        label: "OpenAI search index (ChatGPT citations)",
        class: CrawlerClass::SearchCitation,
    },
    AiCrawler {
        name: "Claude-SearchBot",
        label: "Anthropic search index (Claude citations)",
        class: CrawlerClass::SearchCitation,
    },
    AiCrawler {
        name: "PerplexityBot",
        label: "Perplexity answer engine",
        class: CrawlerClass::SearchCitation,
    },
    // --- training: blocking these is a choice, not an error ---
    AiCrawler {
        name: "GPTBot",
        label: "OpenAI model training crawler",
        class: CrawlerClass::Training,
    },
    AiCrawler {
        name: "ClaudeBot",
        label: "Anthropic model training crawler",
        class: CrawlerClass::Training,
    },
    AiCrawler {
        name: "Google-Extended",
        label: "Google AI/Gemini grounding",
        class: CrawlerClass::Training,
    },
    AiCrawler {
        name: "CCBot",
        label: "Common Crawl (open training corpus)",
        class: CrawlerClass::Training,
    },
    AiCrawler {
        name: "Bytespider",
        label: "ByteDance model training crawler",
        class: CrawlerClass::Training,
    },
    // --- user-triggered: not governed by robots.txt at all ---
    AiCrawler {
        name: "ChatGPT-User",
        label: "ChatGPT on behalf of a user (not governed by robots.txt)",
        class: CrawlerClass::UserTriggered,
    },
    AiCrawler {
        name: "Claude-User",
        label: "Claude on behalf of a user (not governed by robots.txt)",
        class: CrawlerClass::UserTriggered,
    },
    AiCrawler {
        name: "Perplexity-User",
        label: "Perplexity on behalf of a user (not governed by robots.txt)",
        class: CrawlerClass::UserTriggered,
    },
];

/// The crawlers whose access robots.txt actually governs.
///
/// User-triggered crawlers are excluded on purpose: they fetch a page
/// because a human asked for it, and they do not read robots.txt. A
/// `User-agent: ChatGPT-User` line is a no-op — to stop those requests you
/// have to block them at the CDN / WAF.
pub const ROBOTS_GOVERNED_CRAWLERS: &[AiCrawler] = &[
    AI_CRAWLERS[0],
    AI_CRAWLERS[1],
    AI_CRAWLERS[2],
    AI_CRAWLERS[3],
    AI_CRAWLERS[4],
    AI_CRAWLERS[5],
    AI_CRAWLERS[6],
    AI_CRAWLERS[7],
];

/// Run every AEO/GEO rule.
///
/// The `opts` carry the question the user asked and the outcome of the link
/// check the caller ran. Both are absent in the common case, and the rules
/// that read them stay quiet.
pub fn run(doc: &Doc, resources: &Resources, opts: &AuditOptions) -> Vec<Finding> {
    let mut findings = Vec::new();
    findings.extend(ai_crawler_rule(resources));
    findings.extend(llms_txt_rule(resources));
    findings.extend(json_ld_rule(doc));
    findings.extend(ai_friendly_rule(doc));
    findings.extend(answer_first_rule(doc));
    findings.extend(passage_self_contained_rule(doc));
    findings.extend(llms_link_rule(resources, opts));
    findings.extend(llms_full_txt_rule(resources));
    findings.extend(query_coverage_rule(doc, opts));
    findings
}

/// 标题里有多少个词就算"标题本身就是一句结论"。
///
/// 品牌名（"AEOLint"）一个词,不算;一句话的标题算 —— 那种页面不需要再拿
/// 首段重复一遍结论（见 skills/site-design:"在标题就把话讲明白"）。
pub const CONCLUSION_IN_H1_WORDS: usize = 8;

/// AEO-01 — AI crawlers must not be blocked in robots.txt.
///
/// The severity depends on the class of the crawler:
/// - **search citation** crawlers are blocked with an **error** — blocking
///   them removes the site from AI answers, which is the most expensive
///   thing a robots.txt can do.
/// - **training** crawlers are blocked with a **warning** — that is a
///   legitimate choice, but one worth making knowingly.
/// - **user-triggered** crawlers are not reported here at all: they do not
///   read robots.txt, so a rule about them would be advice you cannot act
///   on in that file.
pub fn ai_crawler_rule(resources: &Resources) -> Vec<Finding> {
    let mut out = Vec::new();
    // "Present" means the body came back **and** it is not an HTML error
    // page wearing a 200 status code — the same test the SEO rules use. The
    // TypeScript engine applies the same test, so both sides agree on what
    // "there is a robots.txt" means.
    let robots = match &resources.robots_txt {
        Some(r) if resources.has_robots_content() => r,
        _ => {
            out.push(
                Finding::new(
                    "aeo/ai-crawlers-robots-missing",
                    FAMILY,
                    Severity::Warning,
                    "robots.txt is not available, so AI crawler access cannot be verified.",
                    "Publish a robots.txt that explicitly allows AI crawlers.",
                )
                .with_example(
                    "User-agent: OAI-SearchBot\nAllow: /\n\nUser-agent: Claude-SearchBot\nAllow: /\n\nUser-agent: PerplexityBot\nAllow: /\n\nUser-agent: GPTBot\nAllow: /\n\nUser-agent: ClaudeBot\nAllow: /\n\nUser-agent: Google-Extended\nAllow: /\n",
                )
                .with_location("/robots.txt"),
            );
            return out;
        }
    };

    let lower = robots.to_ascii_lowercase();
    for crawler in ROBOTS_GOVERNED_CRAWLERS {
        let bot = crawler.name;
        let lowered = bot.to_ascii_lowercase();
        let section = robots_section(&lower, &lowered);
        match section {
            Some(directives) => {
                if section_blocks(&directives) {
                    let (severity, message, suggestion) = match crawler.class {
                        CrawlerClass::SearchCitation => (
                            Severity::Error,
                            format!(
                                "robots.txt blocks {bot} ({}). This is a search-citation crawler: blocking it keeps the site out of AI answers.",
                                crawler.label
                            ),
                            format!(
                                "Allow {bot} in robots.txt — it is the crawler that brings traffic from AI answers."
                            ),
                        ),
                        CrawlerClass::Training => (
                            Severity::Warning,
                            format!(
                                "robots.txt blocks {bot} ({}). This is a model-training crawler, so blocking it is a choice — make it knowingly.",
                                crawler.label
                            ),
                            format!(
                                "If you want to allow {bot} for training, add `User-agent: {bot}` + `Allow: /`; if not, no change is needed."
                            ),
                        ),
                        CrawlerClass::UserTriggered => unreachable!(
                            "user-triggered crawlers are not governed by robots.txt and never reach this branch"
                        ),
                    };
                    out.push(
                        Finding::new(
                            "aeo/ai-crawler-blocked",
                            FAMILY,
                            severity,
                            message,
                            suggestion,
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
                        format!(
                            "robots.txt has no explicit group for {bot} ({}). It is a {} crawler{}.",
                            crawler.label,
                            crawler.class.label(),
                            why_explicit_matters(crawler.class)
                        ),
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

/// Why is an explicit `User-agent` group worth writing down?
///
/// The wording differs per class, because "worth writing explicitly" means
/// different things for a crawler you want to invite and one you want to
/// keep out.
fn why_explicit_matters(class: CrawlerClass) -> &'static str {
    match class {
        CrawlerClass::SearchCitation => {
            " — it is how AI answers find you, so the policy should be stated, not left to the wildcard"
        }
        CrawlerClass::Training => {
            " — the wildcard group decides for you, so the training policy is never written down"
        }
        CrawlerClass::UserTriggered => {
            " — it does not read robots.txt, so only a CDN rule can stop it"
        }
    }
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
///
/// `pub(crate)` because the SEO family needs it too: `seo/robots-blocked`
/// reads the generic (`*`) group to see whether the page itself is off
/// limits.
pub(crate) fn robots_section(robots_lower: &str, agent: &str) -> Option<Vec<(String, String)>> {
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
            "allow" if val == "/" => {
                return false;
            }
            _ => {}
        }
    }
    blocked
}

/// AEO-02 — llms.txt must exist and be well-formed.
///
/// The *missing* checks are **info**, not warning: a 29-site audit found no
/// correlation between having an llms.txt and being cited by AI, and Google
/// states that AI Overviews / AI Mode do not need one. A missing llms.txt is
/// therefore a fact about the site, not a defect to fix.
///
/// The checks that stay at warning level are the ones where the file *is*
/// there but is broken — an empty file, or a link without its description.
pub fn llms_txt_rule(resources: &Resources) -> Vec<Finding> {
    let mut out = Vec::new();
    // "Present" means the body came back **and** it is not an HTML error
    // page wearing a 200 status code — the same test the other resources
    // use. The TypeScript engine applies the same test.
    let llms = match &resources.llms_txt {
        Some(c) if resources.has_llms_content() => c,
        _ => {
            out.push(
                Finding::new(
                    "aeo/llms-txt-missing",
                    FAMILY,
                    Severity::Info,
                    "/llms.txt is missing.",
                    "Optional: publish an /llms.txt that gives AI agents a curated map of your site.",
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
                Severity::Warning,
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
                Severity::Info,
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
                        Severity::Info,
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
    // A link that exists but lacks the `: description` suffix.
    let bare_link_re = Regex::new(r"^\s*[-*]\s*\[[^\]]+\]\([^)]+\)\s*$").expect("valid regex");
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
        if bare_link_re.is_match(l) {
            bad_links += 1;
        }
    }
    if links == 0 {
        out.push(
            Finding::new(
                "aeo/llms-txt-links-missing",
                FAMILY,
                Severity::Info,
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
                Severity::Warning,
                format!("{bad_links} link(s) in /llms.txt lack the `: description` suffix."),
                "Use the format `- [Title](https://url): short description` for every link.",
            )
            .with_example("- [Pricing](https://example.com/pricing): plans and limits.")
            .with_location("/llms.txt"),
        );
    }

    out
}

/// The JSON-LD types Google still documents as a supported feature.
///
/// `FAQPage` and `HowTo` are deliberately absent. FAQ rich results stopped
/// appearing in Google Search on May 7, 2026; HowTo rich results were
/// deprecated in September 2023. The markup itself is still valid Schema.org
/// and Google says there is no need to remove it — so this rule never tells
/// anyone to delete it. It only says that the types on the page no longer
/// earn anything.
const IMPORTANT_SCHEMA_TYPES: &[&str] = &[
    "Article",
    "Organization",
    "WebSite",
    "BreadcrumbList",
    "Product",
    "SoftwareApplication",
    "Event",
    "JobPosting",
    "Recipe",
    "VideoObject",
    "ProfilePage",
    "QAPage",
];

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
            Err(_) => {
                // The parser's own error text is deliberately **not** quoted
                // here: serde_json and JSON.parse word their errors
                // differently, and the two engines are reconciled against a
                // shared corpus. The message says what is wrong, not which
                // parser said so.
                out.push(
                    Finding::new(
                        "aeo/jsonld-invalid",
                        FAMILY,
                        Severity::Error,
                        "A JSON-LD block is not valid JSON.",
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
                    "The structured data only uses types Google no longer acts on (found: {}).",
                    types.join(", ")
                ),
                "Add a type Google still documents: Article, Organization, BreadcrumbList, Product, SoftwareApplication, Event and similar. Keep the markup matching the visible text — that is the part that matters, since Google states that AI Overviews and AI Mode need no particular schema.",
            )
            .with_example(
                "{\n  \"@context\": \"https://schema.org\",\n  \"@type\": \"Article\",\n  \"headline\": \"What is AEO?\",\n  \"author\": { \"@type\": \"Organization\", \"name\": \"AEOLint\" }\n}",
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

    // 3. 页面要在开头给结论 —— 结论可以放在**标题**里,也可以放在首段里。
    //
    // 标题给结论是我们站的规矩(skills/site-design:"在标题就把话讲明白"):
    // 一个只有品牌名的标题("AEOLint")不算,一句话的标题算。
    // 所以先看标题 —— 标题本身是结论,这一条就过了,不用再要求首段重复一遍。
    let h1_words = doc
        .select("h1")
        .into_iter()
        .map(|(t, _)| t)
        .find(|t| !t.trim().is_empty())
        .map(|t| normalize_ws(&t).split_whitespace().count())
        .unwrap_or(0);
    if h1_words >= CONCLUSION_IN_H1_WORDS {
        return out;
    }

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

// ---------------------------------------------------------------------------
// AEO-05: answer-first — every section leads with its answer
// ---------------------------------------------------------------------------

/// How many siblings after a heading we are willing to walk.
///
/// The paragraph that answers a heading is normally the very next element.
/// The budget exists for the pathological case — a heading followed by a
/// hundred `<div>`s — so that the rule costs a bounded amount of work. It is
/// deliberately generous: eight steps covers a heading, a spacer, a wrapper
/// and a paragraph without letting the walk run away.
pub const ANSWER_FIRST_MAX_STEPS: usize = 8;

/// How many words an answer paragraph may have and still count as a
/// one-sentence answer.
///
/// Sixty words is roughly two sentences of English. An answer paragraph
/// longer than that is a section, not an answer — the reader (or the answer
/// engine) has to do the work of finding the point inside it.
pub const ANSWER_FIRST_MAX_WORDS: usize = 60;

/// AEO-05 — every `<h2>` / `<h3>` must be followed by a direct answer.
///
/// The check is purely structural: the heading must be followed by a
/// paragraph, and that paragraph must be short enough to be a direct answer.
/// This is the per-section version of `aeo/tldr-missing` — that rule looks
/// at the page's opening, this one looks at every section.
///
/// It is **info**, not warning: a section that buries its answer is a
/// style problem, not a technical fault. The page still ranks and still
/// gets quoted — just less often.
pub fn answer_first_rule(doc: &Doc) -> Vec<Finding> {
    let mut out = Vec::new();
    for (heading, paragraph) in doc.answer_first_pairs(ANSWER_FIRST_MAX_STEPS) {
        match paragraph {
            None => out.push(
                Finding::new(
                    "aeo/answer-first-missing",
                    FAMILY,
                    Severity::Info,
                    format!("The section `{heading}` has no answer paragraph after it."),
                    "Give this section a one-sentence answer right under the heading, then expand on it.",
                )
                .with_example(format!(
                    "<h2>{heading}</h2>\n<p>One sentence that answers the heading, in 60 words or fewer.</p>"
                ))
                .with_location(format!("h2, h3: {heading}")),
            ),
            Some(text) => {
                let words = text.split_whitespace().count();
                if words > ANSWER_FIRST_MAX_WORDS {
                    out.push(
                        Finding::new(
                            "aeo/answer-first-missing",
                            FAMILY,
                            Severity::Info,
                            format!(
                                "The paragraph after `{heading}` is {words} words long, so it is a section rather than a direct answer."
                            ),
                            "Lead this section with an answer of 60 words or fewer, then keep the detail below it.",
                        )
                        .with_example(format!(
                            "<h2>{heading}</h2>\n<p>The direct answer, in 60 words or fewer.</p>\n<p>The detail, below.</p>"
                        ))
                        .with_location(format!("h2, h3: {heading}")),
                    );
                }
            }
        }
    }
    out
}


// ---------------------------------------------------------------------------
// AEO-07: the answer paragraph must stand on its own
// ---------------------------------------------------------------------------

/// 指代上文的词 —— 段落开头用了它，这段就**单独读不懂**。
///
/// 为什么这是 AEO 的事：答案引擎摘的是**段落**，不是整页。
/// 一段开头就是「它」，被摘出去单独引用时，读者（和另一个模型）看到的是
/// 一个没有主语的句子。
///
/// 证据：PinMeTo 对 1570 万次 AI 引用的分析里，83% 的被引段落是
/// **自足**的（self-contained）—— 不依赖上文就能读懂。
///
/// 为什么这张表这么短：中文的「这个」「那种」也是指代，但太常见 ——
/// 一篇文章里到处是「这个工具」，全报一遍就没人看了。
/// 这里只收**明确指代上文**的说法，误报比漏报更糟。
const DANGLING_REFERENCES: &[&str] = &[
    // 中文
    "它",
    "上述",
    "如上所述",
    "如前所述",
    "前述",
    "该方法",
    "该功能",
    "该工具",
    "上面提到",
    "前面提到",
    // English
    "it",
    "its",
    "the above",
    "as mentioned",
    "as noted",
    "as stated",
];

/// AEO-07 — the first paragraph of a section must stand on its own.
///
/// The check is deliberately narrow: the paragraph must **start** with an
/// explicit back-reference. A paragraph that mentions "it" halfway through is
/// fine — the reader has the subject by then.
pub fn passage_self_contained_rule(doc: &Doc) -> Vec<Finding> {
    let mut out = Vec::new();
    for (heading, paragraph) in doc.answer_first_pairs(ANSWER_FIRST_MAX_STEPS) {
        let Some(text) = paragraph else { continue };
        let first = first_sentence(&text);
        let lower = first.to_ascii_lowercase();
        // 英文按词比（"as" 不能匹配 "aspect"），中文按前缀比（中文不分词）。
        let dangling = DANGLING_REFERENCES.iter().find(|w| {
            let ascii_word = w.chars().all(|c| c.is_ascii_alphabetic());
            if ascii_word {
                // 英文按**整词**匹配 —— "it" 不能匹配 "items"
                if !lower.starts_with(*w) {
                    return false;
                }
                let rest = &lower[w.len()..];
                rest.is_empty() || rest.starts_with(|c: char| !c.is_ascii_alphabetic())
            } else {
                first.starts_with(*w)
            }
        });
        let Some(word) = dangling else { continue };
        out.push(
            Finding::new(
                "aeo/passage-self-contained",
                FAMILY,
                Severity::Info,
                format!(
                    "The paragraph under `{heading}` starts with \"{word}\", so it does not stand on its own: {first}"
                ),
                "Name the subject in the first sentence. Answer engines quote the paragraph, not the page — a passage that begins with a back-reference reads as a sentence with no subject.",
            )
            .with_example(format!(
                "<h2>{heading}</h2>\n<p>The retry queue retries failed deliveries with exponential backoff.</p>"
            ))
            .with_location(format!("h2, h3: {heading}")),
        );
    }
    out
}

/// 段落的第一句。
///
/// 中英文的句末标点不一样：中文用「。！？」，英文用 `.!?`。
/// 找不到句末标点就整段算一句 —— 段落通常不长。
fn first_sentence(text: &str) -> String {
    let mut end = text.len();
    for (i, c) in text.char_indices() {
        if matches!(c, '.' | '!' | '?' | '。' | '！' | '？' | '\n') {
            end = i + c.len_utf8();
            break;
        }
    }
    text[..end].trim().to_string()
}

// ---------------------------------------------------------------------------
// AEO-06: the links in llms.txt must open
// ---------------------------------------------------------------------------

/// AEO-06 — the links in llms.txt must actually open.
///
/// The engine does **not** fetch anything: whether a link works is a fact
/// about the network, and the engine is not allowed to go and look. The
/// caller fetches and passes the outcome in as `opts.link_status`.
///
/// The absence of an entry means **"not checked"**, not "unreachable". Only
/// a link the caller actually looked up and found broken is reported —
/// reporting an unchecked link as broken would be a lie about a fact the
/// engine does not have.
pub fn llms_link_rule(resources: &Resources, opts: &AuditOptions) -> Vec<Finding> {
    let mut out = Vec::new();
    // No status map at all: nothing was checked, so there is nothing to say.
    let Some(statuses) = &opts.link_status else { return out };
    // Without an llms.txt there are no links to check.
    let Some(llms) = resources.llms_txt.as_deref() else { return out };
    if !resources.has_llms_content() {
        return out;
    }

    for url in crate::llms::extract_llms_links(llms) {
        // Not in the map: the caller did not check this one.
        let Some(&status) = statuses.get(&url) else { continue };
        if (200..300).contains(&status) {
            continue;
        }
        out.push(
            Finding::new(
                "aeo/llms-txt-link-unreachable",
                FAMILY,
                Severity::Warning,
                format!("The link {url} in /llms.txt did not open (HTTP {status})."),
                "Fix or remove the link — an llms.txt that points at a dead page promises the reader something the site cannot deliver.",
            )
            .with_location(format!("/llms.txt ({url})")),
        );
    }
    out
}

// ---------------------------------------------------------------------------
// AEO-07: llms-full.txt
// ---------------------------------------------------------------------------

/// AEO-07 — llms-full.txt is the full version of llms.txt.
///
/// Two rules, and they are deliberately different in severity:
///
/// - **missing** is **info**: llms-full.txt is an optional file, and the
///   29-site audit found no correlation between having any llms.txt and
///   being cited by AI. Its absence is a fact about the site, not a defect.
/// - **empty** is a **warning**: the file is there, so the site has decided
///   to offer it, and it delivers nothing.
///
/// The rules for llms-full.txt are **subordinate** to llms.txt: llms-full.txt
/// is the complete version of llms.txt, so a site with no llms.txt has no
/// llms-full.txt to complain about. In that case only the llms.txt rule
/// fires — reporting "llms-full.txt is missing" on top of "llms.txt is
/// missing" would be the same fact said twice.
pub fn llms_full_txt_rule(resources: &Resources) -> Vec<Finding> {
    let mut out = Vec::new();
    // llms.txt is the parent: without it, llms-full.txt has nothing to be
    // the full version of.
    if !resources.has_llms_content() {
        return out;
    }

    match resources.llms_full_txt.as_deref() {
        None => out.push(
            Finding::new(
                "aeo/llms-full-txt-missing",
                FAMILY,
                Severity::Info,
                "/llms-full.txt is missing.",
                "Optional: publish an /llms-full.txt with the whole site as plain text, for agents that want everything rather than a map.",
            )
            .with_location("/llms-full.txt"),
        ),
        Some(body) => {
            if body.trim().is_empty() {
                out.push(
                    Finding::new(
                        "aeo/llms-full-txt-empty",
                        FAMILY,
                        Severity::Warning,
                        "/llms-full.txt is empty.",
                        "Fill /llms-full.txt with the full text of the site, or remove it — an empty file is worse than no file.",
                    )
                    .with_location("/llms-full.txt"),
                );
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// AEO-08: does the page cover the question?
// ---------------------------------------------------------------------------

/// The words that carry no meaning in a question.
///
/// A question is mostly function words: "what", "is", "the", "how". They
/// are dropped because a page that never says "the" has not failed to
/// cover a question.
pub const QUERY_STOP_WORDS: &[&str] = &[
    // English
    "the", "a", "an", "of", "to", "for", "is", "are", "was", "were", "be", "been", "in", "on",
    "at", "by", "with", "and", "or", "but", "if", "then", "than", "that", "this", "these",
    "those", "it", "its", "as", "from", "about", "into", "over", "after", "before", "between",
    "do", "does", "did", "can", "could", "will", "would", "shall", "should", "may", "might",
    "must", "have", "has", "had", "what", "which", "who", "whom", "whose", "when", "where",
    "why", "how", "there", "here", "i", "you", "we", "they", "he", "she", "me", "him", "her",
    "us", "them", "my", "your", "our", "their", "so", "not", "no", "yes", "any", "some",
    "each", "more", "most", "other", "such", "only", "own", "same", "too", "very", "just",
    // Chinese — the question particles and the pronouns.
    "的", "了", "吗", "呢", "吧", "啊", "呀", "哦", "嘛", "和", "与", "或", "在", "是", "有",
    "我", "你", "他", "她", "它", "们", "这", "那", "哪", "什么", "怎", "怎", "么", "为",
    "什", "么", "怎", "样", "如", "何", "哪", "里", "多", "少", "个", "上", "下", "中",
];

/// AEO-08 — the page must cover the question the user asked.
///
/// This is a **lexical** check, not a semantic one: the engine looks for the
/// question's words in the page's title, its headings and its body text. It
/// does not call an LLM and it does not pretend to understand the page.
///
/// The severity is **warning** because the answer to "does this page cover
/// the question" is exactly what an answer engine needs, and a page that
/// misses the question's vocabulary is likely to miss the question.
///
/// The rule stays silent when it has nothing to go on:
/// - no `query`, so there is no question to cover;
/// - fewer than two content words in the query — "what" or "pricing" on its
///   own says too little to judge coverage by.
pub fn query_coverage_rule(doc: &Doc, opts: &AuditOptions) -> Vec<Finding> {
    let mut out = Vec::new();
    let Some(query) = opts.query.as_deref() else { return out };

    let terms = query_terms(query);
    if terms.len() < 2 {
        // Too short to say anything about coverage.
        return out;
    }

    // The places a term can hide. The title and the headings are listed
    // separately from the body, because "all the terms are in the headings"
    // is a stronger signal than "they are somewhere in the text".
    let title_text = doc.title().unwrap_or_default();
    let heading_text = doc
        .select("h1, h2, h3")
        .into_iter()
        .map(|(t, _)| t)
        .collect::<Vec<_>>()
        .join(" ");
    let body_text = doc.visible_text();

    let title_lower = title_text.to_lowercase();
    let heading_lower = heading_text.to_lowercase();
    let body_lower = body_text.to_lowercase();

    let mut in_title: Vec<&str> = Vec::new();
    let mut in_headings: Vec<&str> = Vec::new();
    let mut in_body: Vec<&str> = Vec::new();
    let mut missing: Vec<&str> = Vec::new();

    for term in &terms {
        if title_lower.contains(term) {
            in_title.push(term);
        } else if heading_lower.contains(term) {
            in_headings.push(term);
        } else if body_lower.contains(term) {
            in_body.push(term);
        } else {
            missing.push(term);
        }
    }

    if missing.is_empty() {
        // Every term is somewhere in the page. Nothing to report.
        return out;
    }

    // All the terms in the title is the best possible coverage: the page
    // says up front that it is about the question.
    if in_title.len() == terms.len() {
        return out;
    }

    // Say where the terms that *are* present were found, so the reader can
    // see how far off the page is.
    let mut where_found: Vec<String> = Vec::new();
    if !in_title.is_empty() {
        where_found.push(format!("title ({})", in_title.join(", ")));
    }
    if !in_headings.is_empty() {
        where_found.push(format!("headings ({})", in_headings.join(", ")));
    }
    if !in_body.is_empty() {
        where_found.push(format!("body ({})", in_body.join(", ")));
    }
    let found = if where_found.is_empty() {
        "nowhere on the page".to_string()
    } else {
        where_found.join("; ")
    };

    out.push(
        Finding::new(
            "aeo/query-coverage-missing",
            FAMILY,
            Severity::Warning,
            format!(
                "The page does not cover the question: {} missing. The terms that are present are in {found}.",
                missing.join(", ")
            ),
            "Put this question's keywords in the title or in one of the section headings, and answer it there.",
        )
        .with_example(format!(
            "<h2>{}</h2>\n<p>The direct answer to the question.</p>",
            title_text
        ))
        .with_location(format!("query: {query}")),
    );
    out
}

/// The content words of a query.
///
/// Split on whitespace, drop the stop words, lower-case the rest. Both
/// engines do the same thing, so the same query produces the same terms on
/// both sides.
pub fn query_terms(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(|w| w.trim().to_lowercase())
        .filter(|w| !w.is_empty())
        .filter(|w| !QUERY_STOP_WORDS.contains(&w.as_str()))
        .collect()
}
