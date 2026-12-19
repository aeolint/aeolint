//! Module C — 站点级规则：内部链接图与站点一致性。
//!
//! 这些规则回答的是**站在整站的角度**才答得出的问题：
//! 哪一页没人链（爬不到）、哪一页藏得太深、哪两页在抢同一个 query、
//! sitemap 说的和实际的对不对。
//!
//! 为什么单独一族（family = `site`），而不是塞进 seo / aeo：
//! 它们需要**整站的输入**（site.json），单页审计给不了。
//! 单页审计时这些规则不存在，不是"通过" —— 是没得查。
//!
//! 与页面级规则的关系：页面级说"这一页自己说得对不对"，
//! 站点级说"这一站在结构上说得对不对"。
//!
//! 边界：**这是词面与结构层面的信号，不是判决。**
//! 引擎会怎么排、怎么抓，有它自己的规矩，我们只说站点的结构长什么样。

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::finding::{Finding, Severity};
use crate::site_map::{same_origin, site_key, variant_key, SiteMap, SitePage};

/// Rule id prefix for this family.
pub const FAMILY: &str = "site";

/// 点击深度超过它就算太深。
///
/// 三层：从首页点三下才到。答案引擎的抓取预算有限，
/// 深页拿到的是"存在但没人看"的位置。
const MAX_CLICK_DEPTH: usize = 3;

/// 入链数达到它才算枢纽页。
///
/// 三个：两条入链可能是巧合，三条以上说明这是有意搭的枢纽。
const HUB_MIN_INBOUND: usize = 3;

/// 软 404：标题命中这些说法，且标题本身不长。
///
/// 为什么要求"标题不长"：一篇讲 404 的文档，标题里当然有 404 ——
/// 但那是一篇**有内容**的页面，不是错误页。
const NOT_FOUND_TITLE: &[&str] = &[
    "404",
    "not found",
    "page not found",
    "404 not found",
    "this page could not be found",
    "页面不存在",
    "页面未找到",
    "找不到页面",
    "找不到该页面",
];

/// 软 404：标题**正好**是这些说法。
///
/// 与上面的区别：上面那表是"标题里含有"，这张是"标题就是"。
/// 一篇标题是「Common HTTP errors: 404, 500」的文档含有 "404"，
/// 但它显然不是错误页 —— 只是标题里提到了 404。
const NOT_FOUND_TITLE_EXACT: &[&str] = &[
    "404",
    "not found",
    "page not found",
    "404 not found",
    "页面不存在",
    "页面未找到",
    "找不到页面",
    "找不到该页面",
];

/// 软 404：正文命中这些说法，且正文很短。
const NOT_FOUND_TEXT: &[&str] = &[
    "page not found",
    "404 not found",
    "the page you are looking for",
    "sorry, this page",
    "页面不存在",
    "页面未找到",
    "找不到该页面",
];

/// 软 404 的正文长度上限（词）。
///
/// 短 = 这是个占位页。长的正文说明这页真有内容。
const SOFT_404_MAX_WORDS: usize = 100;

/// 站点级规则的入口。
pub fn run(map: &SiteMap) -> Vec<Finding> {
    let mut out = Vec::new();
    out.extend(link_graph_rules(map));
    out.extend(sitemap_rules(map));
    out.extend(page_rules(map));
    out.extend(robots_rules(map));
    out
}

/// 内部链接图：孤儿页、够不到的页、深度、枢纽。
///
/// 判据都是**可达性** —— 引擎爬不爬得到这一页。
/// 这跟"站内哪一篇更有权威"是两件事：站内文章的域名权威是同一个，
/// 所以权威不区分它们；但**爬不爬得到**区分得很厉害。
fn link_graph_rules(map: &SiteMap) -> Vec<Finding> {
    let mut out = Vec::new();
    if map.pages.len() < 2 {
        return out;
    }

    let graph = Graph::build(map);

    // 孤儿页：没有任何页面链到它
    //
    // 同一个键只报一次 —— 同一个页面的两种写法（尾斜杠、www）报两遍是噪音。
    let mut reported: BTreeSet<String> = BTreeSet::new();
    for page in &map.pages {
        let key = site_key(&page.url);
        if graph.inbound.get(&key).copied().unwrap_or(0) > 0 {
            continue;
        }
        if !reported.insert(key) {
            continue;
        }
        // llms.txt / robots.txt 这类不是要收录的页面 ——
        // 它们本来就不该被链接，"没人链"不是问题
        if !looks_like_page(&page.url) {
            continue;
        }
        if same_origin(&page.url, &map.home) && site_key(&page.url) == site_key(&map.home) {
            continue; // 首页不算孤儿
        }
        out.push(
            Finding::new(
                "site/orphan-page",
                FAMILY,
                Severity::Warning,
                format!("No page on this site links to {}.", page.url),
                "Link to it from a page that is already reachable, so crawlers can find it. A page nothing links to can still be indexed through the sitemap, but it will not be reached by following links.",
            )
            .with_location(&page.url),
        );
    }

    // 够不到的页：有人链它，但那一串都跟首页断开
    for page in &map.pages {
        let key = site_key(&page.url);
        if graph.inbound.get(&key).copied().unwrap_or(0) == 0 {
            continue; // 孤儿页上面报过了
        }
        if graph.depth.contains_key(&key) {
            continue; // 从首页走得到
        }
        let url = page.url.as_str();
        out.push(
            Finding::new(
                "site/unreachable-page",
                FAMILY,
                Severity::Warning,
                format!(
                    "{url} is linked to, but not reachable from the home page — the pages linking to it are themselves cut off.",
                ),
                "Link the cluster to the home page, or to a page the home page already links to.",
            )
            .with_location(&page.url),
        );
    }

    // 深度：从首页点几下才到
    for page in &map.pages {
        let Some(&depth) = graph.depth.get(&site_key(&page.url)) else {
            continue;
        };
        if depth <= MAX_CLICK_DEPTH {
            continue;
        }
        let url = page.url.as_str();
        out.push(
            Finding::new(
                "site/deep-page",
                FAMILY,
                Severity::Info,
                format!(
                    "{url} is {depth} clicks from the home page (over {MAX_CLICK_DEPTH}).",
                ),
                "Link it from a page closer to the home page, so it is closer to a crawl budget.",
            )
            .with_location(&page.url),
        );
    }

    // 枢纽页：入链最多的那一页
    let hub = graph
        .inbound
        .iter()
        .filter(|(key, _)| *key != &site_key(&map.home))
        .max_by_key(|(key, count)| (**count, std::cmp::Reverse(key.as_str())))
        .map(|(key, count)| (key.clone(), *count));
    if let Some((key, count)) = hub {
        let url = map
            .pages
            .iter()
            .find(|p| site_key(&p.url) == key)
            .map(|p| p.url.clone())
            .unwrap_or_else(|| key.clone());
        if count >= HUB_MIN_INBOUND {
            out.push(
                Finding::new(
                    "site/hub-page",
                    FAMILY,
                    Severity::Info,
                    format!("{url} has the most inbound links on this site ({count})."),
                    "That is where the site's internal links concentrate. Inside one site the domain authority is the same for every page, so this is a structural note, not a ranking claim.",
                )
                .with_location(&url),
            );
        }
    }

    out
}

/// sitemap 与实际对不对得上。
fn sitemap_rules(map: &SiteMap) -> Vec<Finding> {
    let mut out = Vec::new();
    if map.sitemap_urls.is_empty() {
        return out;
    }
    let listed: BTreeSet<String> = map.sitemap_urls.iter().map(|u| site_key(u)).collect();

    // sitemap 里列了、但那页不许索引
    for page in &map.pages {
        if !page.noindex {
            continue;
        }
        if listed.contains(&site_key(&page.url)) {
            let url = page.url.as_str();
            out.push(
                Finding::new(
                    "site/sitemap-noindex",
                    FAMILY,
                    Severity::Error,
                    format!("{url} is listed in sitemap.xml but asks not to be indexed."),
                    "Remove it from the sitemap. A sitemap entry is a hint to index the page; a noindex on the same page cancels it out.",
                )
                .with_location(&page.url),
            );
        }
    }

    // sitemap 里列了、但那页是坏的
    for page in &map.pages {
        if !listed.contains(&site_key(&page.url)) {
            continue;
        }
        if page.status >= 400 {
            let url = page.url.as_str();
            out.push(
                Finding::new(
                    "site/sitemap-dead-url",
                    FAMILY,
                    Severity::Error,
                    format!(
                        "{url} is listed in sitemap.xml but answers with status {}.",
                        page.status
                    ),
                    "Drop it from the sitemap, or fix the page.",
                )
                .with_location(&page.url),
            );
        }
    }

    // 该在 sitemap 里、却不在
    for page in &map.pages {
        if page.noindex || page.status >= 400 || page.status == 0 {
            continue;
        }
        // llms.txt / robots.txt / 图片不是要收录的页面 ——
        // 它们出现在 sitemap 里反而是错的
        if !looks_like_page(&page.url) {
            continue;
        }
        if listed.contains(&site_key(&page.url)) {
            continue;
        }
        let url = page.url.as_str();
        out.push(
            Finding::new(
                "site/sitemap-unlisted",
                FAMILY,
                Severity::Info,
                format!("{url} is not listed in sitemap.xml."),
                "List the pages you want indexed. The sitemap is a hint, not a requirement — but it is the clearest one you can give.",
            )
            .with_location(&page.url),
        );
    }

    out
}

/// 逐页看：软 404、重定向链、canonical、重复。
fn page_rules(map: &SiteMap) -> Vec<Finding> {
    let mut out = Vec::new();
    let by_key: BTreeMap<String, &SitePage> = map.pages.iter().map(|p| (site_key(&p.url), p)).collect();

    for page in &map.pages {
        let url = page.url.as_str();
        // 软 404：200 配一个错误页的正文
        if page.status == 200 && looks_like_error_page(page) {
            out.push(
                Finding::new(
                    "site/soft-404",
                    FAMILY,
                    Severity::Error,
                    format!("{url} answers 200 but the page says it does not exist."),
                    "Return a real 404 status. A 200 with an error page is a soft 404: crawlers keep the URL and spend budget on it.",
                )
                .with_location(&page.url),
            );
        }

        // 重定向链
        if page.redirect_hops >= 2 {
            out.push(
                Finding::new(
                    "site/redirect-chain",
                    FAMILY,
                    Severity::Warning,
                    format!(
                        "{url} is reached through {} redirects ({}).",
                        page.redirect_hops,
                        page.redirect_chain.join(" -> ")
                    ),
                    "Point the first link straight at the final URL.",
                )
                .with_location(&page.url),
            );
        }

        // canonical 指向一个不存在的页
        if let Some(canonical) = &page.canonical {
            let target_key = site_key(canonical);
            if same_origin(canonical, &page.url) {
                match by_key.get(&target_key) {
                    Some(target) if target.status >= 400 => out.push(
                        Finding::new(
                            "site/canonical-invalid-target",
                            FAMILY,
                            Severity::Error,
                            format!(
                                "{url} points its canonical at {canonical}, which answers with status {}.",
                                target.status
                            ),
                            "Point the canonical at a page that exists.",
                        )
                        .with_location(&page.url),
                    ),
                    None => out.push(
                        Finding::new(
                            "site/canonical-invalid-target",
                            FAMILY,
                            Severity::Error,
                            format!("{url} points its canonical at {canonical}, which was not found on this site."),
                            "Point the canonical at a page that exists.",
                        )
                        .with_location(&page.url),
                    ),
                    _ => {}
                }
            }
        }

        // canonical 与 noindex 同时出现
        if page.canonical.is_some() && page.noindex {
            out.push(
                Finding::new(
                    "site/canonical-noindex-conflict",
                    FAMILY,
                    Severity::Error,
                    format!("{url} has both a canonical link and a noindex."),
                    "Drop one of them. They are two different instructions about the same page, and they contradict each other.",
                )
                .with_location(&page.url),
            );
        }

        // 多语言页面：canonical 应当指向自己
        if !page.hreflang.is_empty() {
            if let Some(canonical) = &page.canonical {
                if same_origin(canonical, &page.url) && site_key(canonical) != site_key(&page.url) {
                    out.push(
                        Finding::new(
                            "site/hreflang-not-self-referencing",
                            FAMILY,
                            Severity::Warning,
                            format!(
                                "{url} declares hreflang alternates but its canonical points at {canonical}.",
                            ),
                            "Each language version should canonicalise to itself. Pointing them all at one version tells search engines the others are duplicates.",
                        )
                        .with_location(&page.url),
                    );
                }
            }
        }
    }

    out.extend(duplicate_rules(map));
    out
}

/// 重复：标题、描述、URL 变体。
fn duplicate_rules(map: &SiteMap) -> Vec<Finding> {
    let mut out = Vec::new();

    // 标题重复
    let mut by_title: BTreeMap<&str, Vec<&SitePage>> = BTreeMap::new();
    for page in &map.pages {
        if let Some(title) = page.title.as_deref() {
            let key = title.trim();
            if !key.is_empty() {
                by_title.entry(key).or_default().push(page);
            }
        }
    }
    for (title, pages) in by_title.iter().filter(|(_, ps)| ps.len() >= 2) {
        for page in pages {
            out.push(
                Finding::new(
                    "site/duplicate-title",
                    FAMILY,
                    Severity::Warning,
                    format!(
                        "{} pages on this site share the title \"{title}\": {}.",
                        pages.len(),
                        pages
                            .iter()
                            .map(|p| p.url.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    "Give each page its own title. Search engines rewrite repeated ones, and the reader cannot tell the pages apart.",
                )
                .with_location(&page.url),
            );
        }
    }

    // 描述重复
    let mut by_desc: BTreeMap<&str, Vec<&SitePage>> = BTreeMap::new();
    for page in &map.pages {
        if let Some(desc) = page.description.as_deref() {
            let key = desc.trim();
            if !key.is_empty() {
                by_desc.entry(key).or_default().push(page);
            }
        }
    }
    for (_desc, pages) in by_desc.iter().filter(|(_, ps)| ps.len() >= 2) {
        for page in pages {
            out.push(
                Finding::new(
                    "site/duplicate-description",
                    FAMILY,
                    Severity::Info,
                    format!("{} pages on this site share the same meta description.", pages.len()),
                    "Write a description per page. Google picks the snippet from the page content when there is none, but a repeated description tells nobody what this page is for.",
                )
                .with_location(&page.url),
            );
        }
    }

    // URL 变体：同一个地址的两种写法
    let mut by_variant: BTreeMap<String, Vec<&SitePage>> = BTreeMap::new();
    for page in &map.pages {
        by_variant.entry(variant_key(&page.url)).or_default().push(page);
    }
    for (_, pages) in by_variant.iter().filter(|(_, ps)| ps.len() >= 2) {
        for page in pages {
            out.push(
                Finding::new(
                    "site/url-variant-duplicate",
                    FAMILY,
                    Severity::Warning,
                    format!(
                        "{} URLs on this site are the same address written differently: {}.",
                        pages.len(),
                        pages
                            .iter()
                            .map(|p| p.url.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    "Keep one address and point the others at it with a redirect. Several addresses for one page split the signals that would otherwise go to it.",
                )
                .with_location(&page.url),
            );
        }
    }

    out
}

/// robots.txt 的写法对不对。
///
/// Google 只认四条指令：`user-agent` / `allow` / `disallow` / `sitemap`。
/// 其余的行它**整条忽略** —— 写错了不会报错，只是那条规则根本没生效。
fn robots_rules(map: &SiteMap) -> Vec<Finding> {
    let mut out = Vec::new();
    let Some(body) = &map.robots_txt else {
        return out;
    };
    for (i, line) in body.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let Some((directive, _)) = line.split_once(':') else {
            out.push(
                Finding::new(
                    "site/robots-syntax",
                    FAMILY,
                    Severity::Error,
                    format!("robots.txt line {} is not a directive: \"{line}\".", i + 1),
                    "Google honours only user-agent, allow, disallow and sitemap. A line it cannot parse is ignored entirely — silently.",
                )
                .with_location("robots.txt"),
            );
            continue;
        };
        let directive = directive.trim().to_ascii_lowercase();
        if !matches!(directive.as_str(), "user-agent" | "allow" | "disallow" | "sitemap") {
            out.push(
                Finding::new(
                    "site/robots-syntax",
                    FAMILY,
                    Severity::Error,
                    format!(
                        "robots.txt line {} uses \"{directive}\", which Google ignores.",
                        i + 1
                    ),
                    "Google honours only user-agent, allow, disallow and sitemap. Everything else is read and dropped, with no warning.",
                )
                .with_location("robots.txt"),
            );
        }
    }
    out
}

/// 这个地址看起来是一个**页面**，而不是 robots.txt / llms.txt / 图片。
///
/// 为什么要分：sitemap 列的是**要被收录的页面**。
/// 把 llms.txt 放进去是错的，要求它必须放进去也是错的。
pub(crate) fn looks_like_page(url: &str) -> bool {
    let without_query = url.split('?').next().unwrap_or(url);
    let without_fragment = without_query.split('#').next().unwrap_or(without_query);
    // 只看**路径** —— 主机名里的点不是扩展名。
    //
    // 少了这一步，"https://example.com" 这种没有末尾斜杠的地址会被判成
    // 「不是页面」（"example.com" 的扩展名是 "com"）—— 首页就悄悄不进
    // 索引了，报告会说「站内没有这篇」，而其实有。
    let path = match without_fragment.find("://") {
        Some(i) => {
            let rest = &without_fragment[i + 3..];
            match rest.find('/') {
                Some(j) => &rest[j..],
                None => "/",
            }
        }
        None => without_fragment,
    };
    let last = path.rsplit('/').next().unwrap_or("");
    match last.rsplit_once('.') {
        // 有扩展名：只有 html/htm 算页面
        Some((_, ext)) => {
            ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm")
        }
        // 没有扩展名：是页面
        None => true,
    }
}

/// 这一页是不是"200 配一个错误页"。
///
/// 判据是**薄**：错误页没什么内容，而有内容的页面不是错误页。
/// 标题里提到 404 不算数 —— 一篇讲 HTTP 错误码的文档提到得比谁都多。
fn looks_like_error_page(page: &SitePage) -> bool {
    let title = page
        .title
        .as_deref()
        .map(|t| t.trim().to_ascii_lowercase());
    let words = page.text.split_whitespace().count();
    let thin = words <= SOFT_404_MAX_WORDS;

    // 标题**就是**一句"找不到" —— 不用管正文多长
    if let Some(t) = &title {
        if NOT_FOUND_TITLE_EXACT.contains(&t.as_str()) {
            return true;
        }
    }
    if !thin {
        return false;
    }
    // 标题里含有那些说法，且页面很薄
    if let Some(t) = &title {
        if NOT_FOUND_TITLE.iter().any(|p| t.contains(p)) {
            return true;
        }
    }
    // 正文命中，且页面很薄
    let lower = page.text.to_ascii_lowercase();
    NOT_FOUND_TEXT.iter().any(|p| lower.contains(p))
}

/// 站点的链接图。
///
/// **一律按归一化键（`site_key`）记账**，不按原始 URL。
/// 为什么：`https://example.com/a` 与 `https://example.com/a/` 是同一页，
/// `www.` 与非 `www.` 也是同一页。按原始 URL 记的话，
/// 一个链接会只算到其中一种写法上，另一��种就成���"没人链"。
struct Graph {
    /// 每个键的入链数。
    inbound: BTreeMap<String, usize>,
    /// 每个键从首页出发的层数（够不到的页不在这里）。
    depth: BTreeMap<String, usize>,
}

impl Graph {
    fn build(map: &SiteMap) -> Graph {
        // 页面的键 → 它的 URL（同一个键只留第一个写法）
        let mut key_to_url: BTreeMap<String, String> = BTreeMap::new();
        for page in &map.pages {
            key_to_url.entry(site_key(&page.url)).or_insert_with(|| page.url.clone());
        }

        // 键 → 键 的邻接
        let mut adj: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut inbound: BTreeMap<String, usize> = BTreeMap::new();
        for page in &map.pages {
            let from = site_key(&page.url);
            for link in &page.links {
                let to = site_key(link);
                if !key_to_url.contains_key(&to) {
                    continue; // 链到站外或没抓到的页 —— 不算数
                }
                if to == from {
                    continue; // 自己链自己
                }
                adj.entry(from.clone()).or_default().insert(to.clone());
                *inbound.entry(to.clone()).or_insert(0) += 1;
            }
        }

        // 从首页 BFS
        let home_key = site_key(&map.home);
        let mut depth: BTreeMap<String, usize> = BTreeMap::new();
        if key_to_url.contains_key(&home_key) {
            let mut queue: VecDeque<(String, usize)> = VecDeque::new();
            depth.insert(home_key.clone(), 0);
            queue.push_back((home_key.clone(), 0));
            while let Some((key, d)) = queue.pop_front() {
                for next in adj.get(&key).into_iter().flatten() {
                    if depth.contains_key(next) {
                        continue;
                    }
                    depth.insert(next.clone(), d + 1);
                    queue.push_back((next.clone(), d + 1));
                }
            }
        }

        Graph { inbound, depth }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(url: &str) -> SitePage {
        SitePage {
            url: url.to_string(),
            status: 200,
            ..SitePage::default()
        }
    }

    fn map_with(pages: Vec<SitePage>) -> SiteMap {
        SiteMap {
            home: "https://example.com/".into(),
            pages,
            ..SiteMap::default()
        }
    }

    #[test]
    fn a_page_nothing_links_to_is_an_orphan() {
        let mut home = page("https://example.com/");
        home.links.push("https://example.com/docs/".into());
        let docs = page("https://example.com/docs/");
        // secret 没有任何页面链到它
        let secret = page("https://example.com/secret/");

        let findings = link_graph_rules(&map_with(vec![home, docs, secret]));
        let orphans: Vec<&str> = findings
            .iter()
            .filter(|f| f.rule_id == "site/orphan-page")
            .map(|f| f.message.as_str())
            .collect();
        assert_eq!(orphans.len(), 1, "{findings:?}");
        assert!(orphans[0].contains("/secret/"), "{orphans:?}");
    }

    #[test]
    fn depth_is_counted_from_the_home_page() {
        let mut home = page("https://example.com/");
        home.links.push("https://example.com/a/".into());
        let mut a = page("https://example.com/a/");
        a.links.push("https://example.com/b/".into());
        let mut b = page("https://example.com/b/");
        b.links.push("https://example.com/c/".into());
        let mut c = page("https://example.com/c/");
        c.links.push("https://example.com/d/".into());
        let d = page("https://example.com/d/");

        let findings = link_graph_rules(&map_with(vec![home, a, b, c, d]));
        let deep: Vec<&str> = findings
            .iter()
            .filter(|f| f.rule_id == "site/deep-page")
            .map(|f| f.message.as_str())
            .collect();
        assert_eq!(deep.len(), 1, "{findings:?}");
        assert!(deep[0].contains("4 clicks"), "{deep:?}");
    }

    #[test]
    fn the_page_with_the_most_inbound_links_is_the_hub() {
        let mut home = page("https://example.com/");
        home.links.push("https://example.com/docs/".into());
        let mut docs = page("https://example.com/docs/");
        docs.links.push("https://example.com/a/".into());
        docs.links.push("https://example.com/b/".into());
        let mut a = page("https://example.com/a/");
        a.links.push("https://example.com/docs/".into());
        let mut b = page("https://example.com/b/");
        b.links.push("https://example.com/docs/".into());

        let findings = link_graph_rules(&map_with(vec![home, docs, a, b]));
        assert!(
            findings.iter().any(|f| f.rule_id == "site/hub-page"),
            "{findings:?}"
        );
    }

    #[test]
    fn text_files_are_not_pages() {
        assert!(looks_like_page("https://example.com/docs/"));
        assert!(looks_like_page("https://example.com/page.html"));
        assert!(!looks_like_page("https://example.com/llms.txt"));
        assert!(!looks_like_page("https://example.com/robots.txt"));
        assert!(!looks_like_page("https://example.com/sitemap.xml"));
    }

    #[test]
    fn a_noindex_page_in_the_sitemap_is_an_error() {
        let mut p = page("https://example.com/private/");
        p.noindex = true;
        let map = SiteMap {
            home: "https://example.com/".into(),
            pages: vec![p],
            sitemap_urls: vec!["https://example.com/private/".into()],
            ..SiteMap::default()
        };
        let findings = sitemap_rules(&map);
        assert!(
            findings.iter().any(|f| f.rule_id == "site/sitemap-noindex"),
            "{findings:?}"
        );
    }

    #[test]
    fn a_page_about_404_is_not_a_soft_404() {
        let mut p = page("https://example.com/http-errors/");
        p.title = Some("Common HTTP errors: 404, 500 and what they mean".into());
        p.text = "A long article about HTTP error codes. ".repeat(40);
        assert!(!looks_like_error_page(&p));
    }

    #[test]
    fn a_url_without_a_trailing_slash_is_still_a_page() {
        // 主机名里的点不是扩展名 —— 少了这一步，首页会悄悄不进索引
        assert!(looks_like_page("https://example.com"));
        assert!(looks_like_page("https://aeolint.github.io"));
        assert!(looks_like_page("https://example.com/"));
        assert!(looks_like_page("http://127.0.0.1:8099"));
        assert!(looks_like_page("https://example.com/a/b"));
        // 有别的扩展名的不是页面
        assert!(!looks_like_page("https://example.com/llms.txt"));
        assert!(!looks_like_page("https://example.com/a.png"));
        assert!(looks_like_page("https://example.com/a.htm?x=1"));
        assert!(looks_like_page("https://example.com/a.html"));
    }

    #[test]
    fn a_thin_error_page_is_a_soft_404() {
        let mut p = page("https://example.com/missing/");
        p.title = Some("404 Not Found".into());
        p.text = "The page you are looking for does not exist.".into();
        assert!(looks_like_error_page(&p));
    }
}
