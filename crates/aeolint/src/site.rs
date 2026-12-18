//! The audited "site" abstraction: a page plus the site-level resources
//! (robots.txt, sitemap.xml, llms.txt) that rules may consult.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// Where the audit runs against.
pub enum Target {
    /// A live URL.
    Url(String),
    /// A local static build directory.
    Path(PathBuf),
}

/// The User-Agent we identify as.
pub const USER_AGENT: &str = "AEOLint/0.1.0 (+https://github.com/aeolint/aeolint)";

/// A single fetched page.
///
/// The response metadata (`status`, `headers`) is part of the page, not an
/// afterthought: `X-Robots-Tag`, `Link: rel=canonical` and the final status
/// code are only visible in the response headers. A body-only view of a page
/// cannot answer "will this be indexed?" — so the headers travel with the
/// body.
#[derive(Debug, Clone)]
pub struct Page {
    /// The URL the page was served from (may be a `file://` URL for local runs).
    pub url: String,
    /// Raw HTML body.
    pub html: String,
    /// The final HTTP status code (after redirects). `0` when unknown.
    pub status: u16,
    /// The response headers. Keys are lowercased, so `X-Robots-Tag` is
    /// looked up as `x-robots-tag`.
    pub headers: HashMap<String, String>,
}

impl Page {
    /// A page with no response metadata — the status is unknown and there
    /// are no headers. Used for local builds, which have no HTTP response.
    pub fn local(url: impl Into<String>, html: impl Into<String>) -> Page {
        Page {
            url: url.into(),
            html: html.into(),
            // 本地构建没有 HTTP 响应，也没有响应头。
            // 状态码报 200 —— 文件在那儿，就是"服务"出来了。
            // 报 0（未知）会让按状态码判的规则以为出了事。
            // 与 TypeScript CLI 一致。
            status: 200,
            headers: HashMap::new(),
        }
    }

    /// Look a header up by its lowercase name.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(|s| s.as_str())
    }
}

/// Auxiliary site resources that were probed, with their outcome.
#[derive(Debug, Clone, Default)]
pub struct Resources {
    /// body of robots.txt if reachable
    pub robots_txt: Option<String>,
    /// body of sitemap.xml if reachable
    pub sitemap_xml: Option<String>,
    /// body of llms.txt if reachable
    pub llms_txt: Option<String>,
    /// body of llms-full.txt if reachable
    pub llms_full_txt: Option<String>,
}

impl Resources {
    /// Whether a given robots.txt body was fetched.
    pub fn has_robots(&self) -> bool {
        self.robots_txt.is_some()
    }

    /// Whether robots.txt was fetched **and** actually looks like robots.txt.
    ///
    /// A server that answers every path with `200 OK` and an HTML error
    /// page makes "the body came back" useless as a presence test: the
    /// body says `<html>404</html>`, not a robots file. So the body has to
    /// look like one — it must not be an HTML document.
    pub fn has_robots_content(&self) -> bool {
        self.robots_txt.as_deref().map(is_robots_body).unwrap_or(false)
    }

    /// Whether llms.txt was fetched **and** actually looks like an llms file.
    ///
    /// Same reasoning as `has_robots_content`: a 200 response whose body is
    /// an HTML error page is not an llms.txt.
    pub fn has_llms_content(&self) -> bool {
        self.llms_txt.as_deref().map(is_llms_body).unwrap_or(false)
    }

    /// Whether sitemap.xml was fetched **and** actually looks like a sitemap.
    ///
    /// Same reasoning as `has_robots_content`: a 200 response whose body is
    /// an HTML error page is not a sitemap.
    pub fn has_sitemap_content(&self) -> bool {
        self.sitemap_xml.as_deref().map(is_sitemap_body).unwrap_or(false)
    }
}

/// Does this body look like a robots.txt rather than an HTML error page?
///
/// The test is deliberately simple and identical on both engines: the body
/// must not start with an HTML doctype / `<html>` / `<head>` / `<body>` tag
/// once leading whitespace and BOMs are removed.
pub fn is_robots_body(body: &str) -> bool {
    !looks_like_html(body)
}

/// Does this body look like an llms.txt rather than an HTML error page?
///
/// Same test as the robots and sitemap bodies — the content must not be an
/// HTML document.
pub fn is_llms_body(body: &str) -> bool {
    !looks_like_html(body)
}

/// Does this body look like a sitemap rather than an HTML error page?
///
/// A sitemap is XML. A body that opens with an HTML tag is an error page
/// wearing a 200 status code.
pub fn is_sitemap_body(body: &str) -> bool {
    !looks_like_html(body)
}

/// Does this body look like an HTML document?
///
/// The same test the TypeScript engine applies (`looksLikeHtml` in
/// `src/index.ts`): strip leading whitespace and a BOM, lower-case, and see
/// whether the body opens with an HTML tag.
///
/// The whitespace set is spelled out rather than delegated to
/// `char::is_whitespace()`, because JavaScript's `\s` and Rust's
/// `is_whitespace()` differ by one code point (U+0085). Spelling it out
/// keeps the two engines in step.
fn looks_like_html(body: &str) -> bool {
    let head = body.trim_start_matches(is_leading_whitespace);
    let lower = head.to_ascii_lowercase();
    lower.starts_with("<!doctype html")
        || lower.starts_with("<html")
        || lower.starts_with("<head")
        || lower.starts_with("<body")
}

/// Is this character one of the ones JavaScript's `\s` matches?
///
/// The list is the ECMAScript `\s` set: whitespace, line terminators and the
/// byte-order mark.
fn is_leading_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n'
            | '\u{b}'
            | '\u{c}'
            | '\r'
            | ' '
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

/// The full audit input handed to the rule modules.
pub struct Site {
    pub target: Target,
    pub page: Page,
    pub resources: Resources,
    /// The root directory of a local build, when auditing a path.
    pub root: Option<PathBuf>,
}

impl Site {
    /// Fetch a page from a URL or read it from a local path.
    pub fn load(target: Target) -> Result<Site> {
        match target {
            Target::Url(url) => {
                let page = fetch_url(&url)?;
                let resources = fetch_resources(&url)?;
                Ok(Site { target: Target::Url(url), page, resources, root: None })
            }
            Target::Path(path) => {
                let page = read_local_page(&path)?;
                // 目标是**文件**时，站点资源在它所在的**目录**里。
                // 把资源拼在文件路径后面永远找不到 —— `<file>/robots.txt`
                // 不是个路径。这是本地审文件与本地审目录的唯一区别，
                // TypeScript CLI 那边一直是对的（它取 dirname）。
                let root = if path.is_dir() {
                    path.clone()
                } else {
                    path.parent()
                        .map(|p| p.to_path_buf())
                        .unwrap_or_else(|| path.clone())
                };
                let resources = read_local_resources(&root);
                Ok(Site { target: Target::Path(path), page, resources, root: Some(root) })
            }
        }
    }

    /// The base URL used to build absolute URLs (site root).
    pub fn base_url(&self) -> Option<&str> {
        match &self.target {
            Target::Url(url) => Some(url.as_str()),
            Target::Path(_) => None,
        }
    }
}

/// Fetch a URL over HTTP(S) and return the response body plus its metadata.
pub fn fetch_url(url: &str) -> Result<Page> {
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(20))
        .user_agent(USER_AGENT)
        .build();

    let resp = agent
        .get(url)
        .call()
        .with_context(|| format!("cannot fetch {url}"))?;

    let status = resp.status();
    let headers = collect_headers(&resp);
    let body = resp.into_string().context("cannot read response body")?;
    Ok(Page { url: url.to_string(), html: body, status, headers })
}

/// Copy the response headers into a map with lowercase keys.
///
/// Header names are case-insensitive on the wire, so the map is keyed by the
/// lowercased name. When a header appears twice the values are joined with
/// `", "`, which is what HTTP itself does for list-valued headers — and what
/// `Link` needs in order to carry more than one relation.
pub fn collect_headers(resp: &ureq::Response) -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    for name in resp.headers_names() {
        let values = resp.all(&name);
        if values.is_empty() {
            continue;
        }
        let joined = values
            .iter()
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        out.insert(name, joined);
    }
    out
}

/// Probe robots.txt, sitemap.xml and llms.txt next to the given URL.
fn fetch_resources(url: &str) -> Result<Resources> {
    let base = match url.find("://") {
        Some(idx) => {
            let rest = &url[idx + 3..];
            match rest.find('/') {
                Some(slash) => &url[..idx + 3 + slash],
                None => url,
            }
        }
        None => url,
    };

    let get = |path: &str| -> Option<String> {
        let target = format!("{base}/{path}");
        let agent = ureq::AgentBuilder::new()
            .timeout(std::time::Duration::from_secs(10))
            .user_agent(USER_AGENT)
            .build();
        match agent.get(&target).call() {
            Ok(resp) => resp.into_string().ok(),
            Err(_) => None,
        }
    };

    Ok(Resources {
        robots_txt: get("robots.txt"),
        sitemap_xml: get("sitemap.xml"),
        llms_txt: get("llms.txt"),
        llms_full_txt: get("llms-full.txt"),
    })
}

/// Read the page HTML from a local directory or file.
fn read_local_page(path: &Path) -> Result<Page> {
    let file = if path.is_dir() {
        path.join("index.html")
    } else {
        path.to_path_buf()
    };
    let html = std::fs::read_to_string(&file)
        .with_context(|| format!("cannot read {}", file.display()))?;
    let url = format!("file://{}", file.display());
    // 本地构建没有 HTTP 响应，也就没有响应头。
    // 状态码报 200：文件在那儿，就是"服务"出来了 —— 报 0（未知）会让
    // `seo/http-status` 这类按状态码判的规则以为出了事。
    // 与 TypeScript CLI 一致。
    Ok(Page::local(url, html))
}

/// Probe local site resources next to the audited root.
fn read_local_resources(root: &Path) -> Resources {
    let read = |name: &str| -> Option<String> {
        let candidate = root.join(name);
        if candidate.is_file() {
            std::fs::read_to_string(candidate).ok()
        } else {
            None
        }
    };
    Resources {
        robots_txt: read("robots.txt"),
        sitemap_xml: read("sitemap.xml"),
        llms_txt: read("llms.txt"),
        llms_full_txt: read("llms-full.txt"),
    }
}

/// A tiny cache of meta tags, used by several rules.
pub type MetaCache = HashMap<String, String>;
