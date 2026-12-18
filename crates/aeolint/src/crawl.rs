//! 整站抓取：sitemap → 每一页 → 抽出事实 → `site.json`。
//!
//! 为什么抓取只写一份：它是**网络活** —— 要 SSRF 防护、要并发上限、
//! 要自己跟重定向（引擎那边不该碰网络）。
//! 两套 SDK 各写一遍，行为迟早漂移。所以抓取在 Rust CLI 这边，
//! 产出一个 `site.json`，规则层（两套 SDK）读它。
//!
//! 抓取顺序：
//! 1. 取首页与站点资源（robots.txt / sitemap.xml / llms.txt）
//! 2. 从 sitemap 列出所有 URL —— 它们是"站点自己说该被收录的页面"
//! 3. 从首页出发按层抓（广度优先），每层并发
//! 4. 每页抽出规则要用的事实，组装成 `SiteMap`
//!
//! 礼貌问题：默认最多 50 页、每层最多 5 个并发、往下最多 3 层。
//! 审计别人的站不是扫站的许可。

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::Result;

use crate::links::is_fetchable_url;
use crate::rules::common::{attr_of, normalize_ws, Doc};
use crate::site::{Site, Target};
use crate::site_map::{same_origin, site_key, SiteMap, SitePage};

/// 抓下来的一个站：首页（页面级规则要它）+ 站点图（站点级规则要它）。
pub struct Crawl {
    /// 首页，含响应头与正文。
    pub home: Site,
    /// 站点级规则的输入。
    pub map: SiteMap,
    /// 词面层要索引的文档 —— 抓的时候顺手抽好，省得再解一遍 HTML。
    ///
    /// 为什么在抓取时抽而不是建索引时再抽：正文抽取要剔掉 script/style、
    /// 要把图片 alt 也收进来（搜索引擎把 alt 当页面文本索引），
    /// 这些活儿跟抓取是同一遍 HTML 上的事。抓的时候做一次，
    /// 索引与查询读的是同一份文本。
    #[cfg(feature = "lexical")]
    pub lexical: Vec<crate::lexical::builder::SourceDoc>,
}

/// 抓取的范围与礼貌上限。
#[derive(Debug, Clone)]
pub struct CrawlOptions {
    /// 最多抓多少页。
    pub max_pages: usize,
    /// 同一层最多同时抓几页。
    pub concurrency: usize,
    /// 从首页往下最多走几层。
    pub max_depth: usize,
}

impl Default for CrawlOptions {
    fn default() -> Self {
        Self {
            max_pages: 50,
            concurrency: 5,
            max_depth: 3,
        }
    }
}

/// 一个页面抓回来的东西。
struct Fetched {
    /// 最终 URL（跟完重定向之后）。
    url: String,
    status: u16,
    headers: HashMap<String, String>,
    body: String,
    /// 跳了几跳。
    hops: usize,
    /// 跳过来的路径（第一跳在前）。
    chain: Vec<String>,
}

/// 抓一个站。
pub fn crawl(target: &str, opts: &CrawlOptions) -> Result<Crawl> {
    let home = Site::load(Target::Url(target.to_string()))?;

    // 抓取范围：留在挂载路径下。
    //
    // 为什么：我们的站挂在 x-cmd.com/<org> 下，而 x-cmd.com 根上还有别的站。
    // 爬到别人的页面上，那些页既不属于这个站，也不在它的图里。
    let scope = scope_prefix(&home.page.url);

    // sitemap：先看挂载路径下的那份（子站自己的），取不到再退到 origin 根
    let sitemap_urls = collect_sitemap_urls(&scope);
    let mut pages: Vec<SitePage> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    // 词面层要索引的文档：跟站点图一起攒。
    #[cfg(feature = "lexical")]
    let mut lexical: Vec<crate::lexical::builder::SourceDoc> = Vec::new();

    // 首页先进来
    let home_doc = Doc::new(&home.page.html);
    let home_links = internal_links(&home_doc, &home.page.url, &scope);
    let home_page = page_from(
        &home.page.url,
        &home.page.status,
        &home.page.headers,
        &home_doc,
        &home.page.url,
        &scope,
        0,
        Vec::new(),
    );
    #[cfg(feature = "lexical")]
    if crate::rules::site::looks_like_page(&home.page.url) {
        lexical.push(lexical_doc(&home.page.url, &home.page.html, home_page.lang.as_deref()));
    }
    seen.insert(site_key(&home.page.url));
    pages.push(home_page);

    // 第一层：首页链到的站内页，加上 sitemap 里列的
    let mut frontier: Vec<String> = home_links;
    frontier.extend(sitemap_urls.iter().cloned());

    let mut depth = 0;
    while depth < opts.max_depth && !frontier.is_empty() && pages.len() < opts.max_pages {
        let mut todo: Vec<String> = Vec::new();
        for url in frontier {
            let key = site_key(&url);
            if seen.contains(&key) {
                continue;
            }
            if !is_fetchable_url(&url) || !scope.contains(&url) {
                continue;
            }
            seen.insert(key);
            todo.push(url);
            if pages.len() + todo.len() >= opts.max_pages {
                break;
            }
        }
        if todo.is_empty() {
            break;
        }

        let fetched = fetch_all(&todo, opts.concurrency);
        let mut next: Vec<String> = Vec::new();
        for f in fetched {
            let doc = Doc::new(&f.body);
            next.extend(internal_links(&doc, &f.url, &scope));
            let page = page_from(
                &f.url,
                &f.status,
                &f.headers,
                &doc,
                &f.url,
                &scope,
                f.hops,
                f.chain,
            );
            #[cfg(feature = "lexical")]
            if crate::rules::site::looks_like_page(&f.url) {
                lexical.push(lexical_doc(&f.url, &f.body, page.lang.as_deref()));
            }
            pages.push(page);
        }
        frontier = next;
        depth += 1;
    }

    let map = SiteMap {
        home: home.page.url.clone(),
        pages,
        sitemap_urls,
        robots_txt: home.resources.robots_txt.clone(),
    };

    #[cfg(feature = "lexical")]
    {
        Ok(Crawl {
            home,
            map,
            lexical,
        })
    }
    #[cfg(not(feature = "lexical"))]
    {
        Ok(Crawl { home, map })
    }
}

/// 一页要索引的样子：URL、语言、四段文本、结构事实。
///
/// 语言怎么定：页面自己声明的 `<html lang>` 优先；没声明就看正文里有没有
/// CJK 字符（谚文 / 假名 / 汉字，三者不重叠）。分词器选错的后果很大 ——
/// 中文页用英文分词，term 与查询对不上，每一条 query 都 miss。
#[cfg(feature = "lexical")]
fn lexical_doc(
    url: &str,
    html: &str,
    lang: Option<&str>,
) -> crate::lexical::builder::SourceDoc {
    use crate::lexical::builder::SourceDoc;
    use crate::lexical::config::{detect_lang_of, normalize_lang};

    let extracted = crate::lexical::extract::extract(html).unwrap_or_default();
    let language = match lang {
        Some(l) if !l.trim().is_empty() => normalize_lang(l),
        _ => detect_lang_of(&extracted.body)
            .unwrap_or_else(|| "en".to_string()),
    };
    SourceDoc {
        url: url.to_string(),
        lang: language,
        title: extracted.title,
        h1: extracted.h1,
        h2: extracted.h2,
        body: extracted.body,
        structure: extracted.structure,
    }
}

/// 从一页抽出规则要用的事实。
fn page_from(
    url: &str,
    status: &u16,
    headers: &HashMap<String, String>,
    doc: &Doc,
    canonical_base: &str,
    scope: &Scope,
    hops: usize,
    chain: Vec<String>,
) -> SitePage {
    let links = internal_links(doc, canonical_base, scope);
    SitePage {
        url: url.to_string(),
        status: *status,
        title: doc.title().map(|t| normalize_ws(&t)),
        description: doc.meta_first("description").map(|d| normalize_ws(&d)),
        canonical: doc.canonical().map(|c| c.trim().to_string()),
        noindex: robots_says_noindex(doc.meta_first("robots").as_deref())
            || headers
                .get("x-robots-tag")
                .map(|v| header_says_noindex(v))
                .unwrap_or(false),
        hreflang: hreflangs(doc),
        lang: html_lang(doc),
        links,
        text: doc.visible_text(),
        redirect_hops: hops,
        redirect_chain: chain,
    }
}

/// 这一页链到的**站内** URL。
///
/// 站外的链接不记：它们不参与站内的图，留着只会把 `site.json` 撑大。
fn internal_links(doc: &Doc, base: &str, scope: &Scope) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (_, snippet) in doc.select("a") {
        let Some(href) = attr_of(&snippet, "href") else {
            continue;
        };
        let href = href.trim();
        if href.is_empty() || href.starts_with('#') {
            continue;
        }
        let Some(absolute) = resolve_url(base, href) else {
            continue;
        };
        if !scope.contains(&absolute) {
            continue;
        }
        if !out.contains(&absolute) {
            out.push(absolute);
        }
    }
    out
}

/// 把 href 变成绝对地址。
///
/// 没有 URL 库，所以手写：够用的情形就这几种 ——
/// 绝对地址、协议相对（`//host/path`）、根相对（`/path`）、相对路径（`path`）。
fn resolve_url(base: &str, href: &str) -> Option<String> {
    if href.starts_with("http://") || href.starts_with("https://") {
        return Some(href.to_string());
    }
    let (scheme, rest) = base.split_once("://")?;
    let host = rest.split('/').next().unwrap_or("");
    if href.starts_with("//") {
        return Some(format!("{scheme}:{href}"));
    }
    if href.starts_with('/') {
        return Some(format!("{scheme}://{host}{href}"));
    }
    // 相对路径：相对 base 的目录
    let dir = match base.rfind('/') {
        Some(i) => &base[..i + 1],
        None => "/",
    };
    let mut path = format!("{dir}{href}");
    // 归一化 `..` 与 `.`
    while let Some(i) = path.find("/../") {
        let head = &path[..i];
        let cut = head.rfind('/').unwrap_or(0);
        path = format!("{}{}", &path[..cut], &path[i + 3..]);
    }
    path = path.replace("/./", "/");
    Some(path)
}

/// meta robots 的 content 里有没有 noindex。
fn robots_says_noindex(content: Option<&str>) -> bool {
    content
        .map(|c| {
            c.split(',')
                .any(|part| part.trim().eq_ignore_ascii_case("noindex"))
        })
        .unwrap_or(false)
}

/// `X-Robots-Tag` 头里有没有 noindex。
fn header_says_noindex(value: &str) -> bool {
    value
        .split(',')
        .any(|part| part.trim().eq_ignore_ascii_case("noindex"))
}

/// 这一页声明的 hreflang。
fn hreflangs(doc: &Doc) -> Vec<String> {
    let mut out = Vec::new();
    for (_, snippet) in doc.select("link") {
        let Some(rel) = attr_of(&snippet, "rel") else {
            continue;
        };
        if !rel.to_ascii_lowercase().contains("alternate") {
            continue;
        }
        if let Some(lang) = attr_of(&snippet, "hreflang") {
            let lang = lang.trim().to_string();
            if !lang.is_empty() && !out.contains(&lang) {
                out.push(lang);
            }
        }
    }
    out
}

/// `<html lang>`。
fn html_lang(doc: &Doc) -> Option<String> {
    let (_, snippet) = doc.select("html").into_iter().next()?;
    let lang = attr_of(&snippet, "lang")?;
    let lang = lang.trim().to_string();
    if lang.is_empty() {
        None
    } else {
        Some(lang)
    }
}

/// 抓取范围：同一个 origin，且路径在挂载前缀下。
///
/// 为什么要前缀：我们的站挂在 `x-cmd.com/<org>` 下，而 x-cmd.com 根上
/// 还有别的站。爬到别人的页面上，那些页既不属于这个站，也不在它的图里 ——
/// 而"没人链到它"这种结论，对别人的站没有意义。
#[derive(Debug, Clone)]
pub struct Scope {
    /// origin（比较时忽略 www —— 站点常在两个域之间跳）
    origin: String,
    /// 路径前缀，例如 `/aeolint/`
    prefix: String,
}

impl Scope {
    /// 这个地址在范围内吗？
    pub fn contains(&self, url: &str) -> bool {
        same_origin(url, &self.origin) && path_of(url).starts_with(&self.prefix)
    }

    /// 范围根下的路径（拼 sitemap 之类用）。
    fn prefix_path(&self) -> String {
        format!("{}{}", self.origin, self.prefix)
    }
}

/// 从首页地址算出抓取范围。
fn scope_prefix(url: &str) -> Scope {
    let origin = match url.split_once("://") {
        Some((scheme, rest)) => {
            format!("{scheme}://{}", rest.split('/').next().unwrap_or(""))
        }
        None => url.to_string(),
    };
    let path = path_of(url);
    // 目录前缀：取到最后一个斜杠
    let prefix = match path.rfind('/') {
        Some(i) => path[..i + 1].to_string(),
        None => "/".to_string(),
    };
    Scope { origin, prefix }
}

/// URL 的路径部分。
fn path_of(url: &str) -> &str {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    match rest.find('/') {
        Some(i) => &rest[i..],
        None => "/",
    }
}

/// 收集 sitemap 里列的页面。
///
/// 顺序：先看挂载路径下的那份（子站自己的），再退到 origin 根的那份。
/// 遇到 sitemap 索引就再读一层 —— 但只读范围内的，
/// 别的子站的 sitemap 跟这个站没关系。
fn collect_sitemap_urls(scope: &Scope) -> Vec<String> {
    let mut candidates = vec![format!("{}sitemap.xml", scope.prefix_path())];
    let root_sitemap = format!("{}sitemap.xml", scope.origin);
    if root_sitemap != candidates[0] {
        candidates.push(root_sitemap);
    }

    for url in candidates {
        let Some(body) = fetch_text(&url) else {
            continue;
        };
        match parse_sitemap(&body) {
            Sitemap::UrlSet(urls) => {
                let in_scope: Vec<String> =
                    urls.into_iter().filter(|u| scope.contains(u)).collect();
                if !in_scope.is_empty() {
                    return in_scope;
                }
            }
            Sitemap::Index(sitemaps) => {
                let mut out = Vec::new();
                for sm in sitemaps.iter().filter(|u| scope.contains(u)).take(5) {
                    if let Some(body) = fetch_text(sm) {
                        if let Sitemap::UrlSet(urls) = parse_sitemap(&body) {
                            out.extend(urls.into_iter().filter(|u| scope.contains(u)));
                        }
                    }
                }
                if !out.is_empty() {
                    return out;
                }
            }
        }
    }
    Vec::new()
}

/// 取一个文本资源，取不到就是 None。
fn fetch_text(url: &str) -> Option<String> {
    if !is_fetchable_url(url) {
        return None;
    }
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .user_agent(crate::site::USER_AGENT)
        .build();
    match agent.get(url).call() {
        Ok(resp) => resp.into_string().ok(),
        Err(_) => None,
    }
}

/// 一份 sitemap 是索引，还是页面清单。
#[derive(Debug, Clone, PartialEq)]
pub enum Sitemap {
    /// `<sitemapindex>` —— 里面列的是**别的 sitemap 文件**，不是页面。
    Index(Vec<String>),
    /// `<urlset>` —— 里面列的是页面。
    UrlSet(Vec<String>),
}

/// 读一份 sitemap。
///
/// 分清索引与清单很重要：索引里的 `<loc>` 指向的是别的 sitemap 文件。
/// 把它们当页面去抓，会抓出一堆 XML，然后每一份都成���"没人链的孤儿页"。
pub fn parse_sitemap(xml: &str) -> Sitemap {
    let urls = parse_locs(xml);
    if xml.contains("<sitemapindex") {
        Sitemap::Index(urls)
    } else {
        Sitemap::UrlSet(urls)
    }
}

/// 从 XML 里取出所有 `<loc>`。
fn parse_locs(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<loc>") {
        let after = &rest[i + 5..];
        let Some(end) = after.find("</loc>") else {
            break;
        };
        let url = after[..end].trim();
        if !url.is_empty() && !out.contains(&url.to_string()) {
            out.push(url.to_string());
        }
        rest = &after[end + 6..];
    }
    out
}

/// 并发抓一批 URL。
///
/// 用线程而不是异步运行时：这个 crate 只有 ureq 一个依赖，
/// 为了并发再引入 tokio 不值当 —— 抓几十个页面，线程池足够了。
fn fetch_all(urls: &[String], concurrency: usize) -> Vec<Fetched> {
    if urls.is_empty() {
        return Vec::new();
    }
    let workers = concurrency.max(1).min(urls.len());
    let queue = Mutex::new(urls.iter().cloned().collect::<VecDeque<String>>());
    let results: Mutex<Vec<Fetched>> = Mutex::new(Vec::new());

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let next = queue.lock().unwrap().pop_front();
                let Some(url) = next else {
                    break;
                };
                if let Some(f) = fetch_with_hops(&url) {
                    results.lock().unwrap().push(f);
                }
            });
        }
    });

    let mut out = results.into_inner().unwrap();
    // 顺序稳定 —— 报告要可复现
    out.sort_by(|a, b| a.url.cmp(&b.url));
    out
}

/// 抓一个 URL，自己跟重定向（数跳数）。
fn fetch_with_hops(url: &str) -> Option<Fetched> {
    if !is_fetchable_url(url) {
        return None;
    }
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .user_agent(crate::site::USER_AGENT)
        // 重定向自己跟 —— 要数跳数，agent 自动跟就数不到了
        .redirects(0)
        .build();

    let mut current = url.to_string();
    let mut chain: Vec<String> = Vec::new();

    for _ in 0..10 {
        let response = agent.get(&current).call();
        match response {
            Ok(resp) => {
                let status = resp.status();
                let headers: HashMap<String, String> = resp
                    .headers_names()
                    .into_iter()
                    .map(|name| {
                        let value = resp
                            .all(&name)
                            .iter()
                            .map(|v| v.trim())
                            .filter(|v| !v.is_empty())
                            .collect::<Vec<_>>()
                            .join(", ");
                        (name.to_ascii_lowercase(), value)
                    })
                    .collect();
                let body = resp.into_string().unwrap_or_default();
                return Some(Fetched {
                    url: current,
                    status,
                    headers,
                    body,
                    hops: chain.len(),
                    chain,
                });
            }
            Err(ureq::Error::Status(code, resp)) if (300..400).contains(&code) => {
                let Some(location) = resp.header("location") else {
                    // 3xx 但没有 Location —— 拿它没办法
                    return None;
                };
                let Some(next) = resolve_url(&current, location) else {
                    return None;
                };
                if !is_fetchable_url(&next) {
                    return None;
                }
                chain.push(current.clone());
                current = next;
            }
            Err(_) => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sitemap_urls_are_read() {
        let xml = r#"<?xml version="1.0"?>
<urlset>
  <url><loc>https://example.com/</loc></url>
  <url><loc>https://example.com/docs/</loc><lastmod>2026-01-01</lastmod></url>
</urlset>"#;
        assert_eq!(
            parse_sitemap(xml),
            Sitemap::UrlSet(vec![
                "https://example.com/".to_string(),
                "https://example.com/docs/".to_string()
            ])
        );
    }

    #[test]
    fn a_sitemap_index_is_not_a_page_list() {
        let xml = r#"<?xml version="1.0"?>
<sitemapindex>
  <sitemap><loc>https://example.com/sitemap-a.xml</loc></sitemap>
</sitemapindex>"#;
        assert_eq!(
            parse_sitemap(xml),
            Sitemap::Index(vec!["https://example.com/sitemap-a.xml".to_string()])
        );
    }

    #[test]
    fn the_scope_keeps_the_crawl_inside_the_mount_path() {
        let scope = scope_prefix("https://www.x-cmd.com/aeolint/");
        assert!(scope.contains("https://www.x-cmd.com/aeolint/docs/"));
        assert!(scope.contains("https://x-cmd.com/aeolint/"));
        // 根上别的站不在范围内
        assert!(!scope.contains("https://www.x-cmd.com/iconbase/"));
        assert!(!scope.contains("https://other.com/aeolint/"));
    }

    #[test]
    fn relative_hrefs_become_absolute() {
        assert_eq!(
            resolve_url("https://example.com/a/b.html", "/c").unwrap(),
            "https://example.com/c"
        );
        assert_eq!(
            resolve_url("https://example.com/a/b.html", "c").unwrap(),
            "https://example.com/a/c"
        );
        assert_eq!(
            resolve_url("https://example.com/a/b.html", "//other.com/x").unwrap(),
            "https://other.com/x"
        );
    }

    #[test]
    fn parent_segments_are_removed() {
        assert_eq!(
            resolve_url("https://example.com/a/b.html", "../c").unwrap(),
            "https://example.com/c"
        );
    }

    #[test]
    fn noindex_is_read_from_meta_and_header() {
        assert!(robots_says_noindex(Some("noindex, nofollow")));
        assert!(robots_says_noindex(Some("NOINDEX")));
        assert!(!robots_says_noindex(Some("nofollow")));
        assert!(!robots_says_noindex(None));
        assert!(header_says_noindex("noindex"));
        assert!(!header_says_noindex("nofollow"));
    }
}
