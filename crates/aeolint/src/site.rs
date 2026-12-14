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

/// A single fetched page.
#[derive(Debug, Clone)]
pub struct Page {
    /// The URL the page was served from (may be a `file://` URL for local runs).
    pub url: String,
    /// Raw HTML body.
    pub html: String,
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
                let root = path.clone();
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

/// Fetch a URL over HTTP(S) and return the response body.
pub fn fetch_url(url: &str) -> Result<Page> {
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(20))
        .user_agent("AEOLint/0.1.0 (+https://github.com/aeolint/aeolint)")
        .build();

    let resp = agent
        .get(url)
        .call()
        .with_context(|| format!("cannot fetch {url}"))?;

    let body = resp.into_string().context("cannot read response body")?;
    Ok(Page { url: url.to_string(), html: body })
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
            .user_agent("AEOLint/0.1.0 (+https://github.com/aeolint/aeolint)")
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
    Ok(Page { url, html })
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
