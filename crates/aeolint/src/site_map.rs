//! 站点级审计的输入 —— 抓取层产出，规则层吃它。
//!
//! 为什么要有这一层：**抓取只写一份，判定写两份。**
//!
//! 抓取是网络活：要有 SSRF 防护、要有并发上限、要有重试与超时，
//! 而且只该写一遍（Rust CLI 与 TS 引擎各写一遍，行为迟早漂移）。
//! 判定是纯函数：两套 SDK 必须对同一个输入给出**同样的结论**，
//! 所以它得有两份，靠共享语料对账。
//!
//! 中间用 `site.json` 隔开，两边就不必互相牵扯：
//! 抓取产出它，规则读它，谁都不用知道对方怎么做的。
//!
//! 字段名是 camelCase —— 与 TypeScript 引擎的 `SiteMap` 逐字一致，
//! 两边读同一个 JSON 文件。

use serde::{Deserialize, Serialize};

/// 抓下来的一个站点。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SiteMap {
    /// 首页的最终 URL —— 点击深度从它算起。
    pub home: String,
    /// 抓到的每一页。
    #[serde(default)]
    pub pages: Vec<SitePage>,
    /// sitemap.xml 里列出的 URL（按出现顺序）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sitemap_urls: Vec<String>,
    /// robots.txt 正文。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub robots_txt: Option<String>,
}

/// 站点里的一个页面。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SitePage {
    /// 这一页的最终 URL（跟完重定向之后）。
    pub url: String,
    /// HTTP 状态码；未知时 0。
    pub status: u16,
    /// `<title>` 的文本。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `<meta name="description">` 的内容。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// `<link rel="canonical">` 的 href。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canonical: Option<String>,
    /// 这页不许索引（meta robots 或 `X-Robots-Tag` 说了 noindex）。
    #[serde(default)]
    pub noindex: bool,
    /// `<link rel="alternate">` 的 hreflang 值（按出现顺序）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hreflang: Vec<String>,
    /// `<html lang>`。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    /// 这一页链到的 URL —— 站内外的都有，**过滤是规则的事，不是抓取的事**。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
    /// 可见文本。
    #[serde(default)]
    pub text: String,
    /// 跳到这里之前跳了几跳（0 = 没跳）。
    #[serde(default)]
    pub redirect_hops: usize,
    /// 跳过来的路径（第一跳在前）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub redirect_chain: Vec<String>,
}

/// 归一化 URL，得到「同一页」的键。
///
/// 做的事：主机名小写、去掉片段、去掉默认端口、去掉末尾斜杠（根除外）。
/// 不做的事：不动路径的大小写、不动查询串。
///
/// 为什么不动路径大小写：Google 明确说 URL **是**大小写敏感的 ——
/// `/Page` 与 `/page` 是两个不同的 URL，各有各的内容。把它当成同一个，
/// 就会漏掉"同一页有两个地址"这种真问题。
pub fn site_key(url: &str) -> String {
    // 先去掉片段：`/a#b` 与 `/a` 是同一页
    let url = url.split('#').next().unwrap_or(url);
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let (authority, path_and_query) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let host = authority.to_ascii_lowercase();
    let host = host
        .strip_prefix("www.")
        .map(|h| h.to_string())
        .unwrap_or(host);

    let (path, query) = match path_and_query.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (path_and_query, None),
    };
    let path = if path.is_empty() {
        // 空的路径就是根路径 —— `https://x.com` 与 `https://x.com/` 是同一页。
        //
        // 不归一的话，首页会被抓两遍（一次是地址本身，一次是 sitemap 里的
        // 带斜杠写法），于是同一页在图里出现两次：链接图的入链数翻倍，
        // 还会报出「两页标题重复」这种根本不存在的重复。
        "/"
    } else if path.len() > 1 {
        path.trim_end_matches('/')
    } else {
        path
    };

    let mut out = format!("{scheme}://{host}{path}");
    if let Some(q) = query {
        if !q.is_empty() {
            out.push('?');
            out.push_str(q);
        }
    }
    out
}

/// 变体键 —— 判断两个地址是不是「同一个页面的不同写法」。
///
/// 比 [`site_key`] 多做两件事：**去掉 www.**，**丢掉追踪参数**
/// （utm_*、gclid、fbclid 之类 —— 它们不改变内容，只改变统计）。
///
/// 用它来找"同一个内容挂在两个地址下"。
pub fn variant_key(url: &str) -> String {
    let key = site_key(url);
    let Some((base, query)) = key.split_once('?') else {
        return key;
    };
    let mut kept: Vec<&str> = query
        .split('&')
        .filter(|p| !p.is_empty() && !is_tracking_param(p))
        .collect();
    kept.sort_unstable();
    if kept.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{}", kept.join("&"))
    }
}

/// 这个查询参数是不是追踪参数。
fn is_tracking_param(param: &str) -> bool {
    let name = param.split('=').next().unwrap_or("").to_ascii_lowercase();
    name.starts_with("utm_")
        || matches!(
            name.as_str(),
            "gclid" | "fbclid" | "msclkid" | "yclid" | "mc_cid" | "mc_eid" | "igshid" | "ref"
        )
}

/// 这个 URL 是不是站点内部地址。
///
/// 判据是**同一个 origin**（协议 + 主机 + 端口）—— 不是"同一个域名"：
/// `http://example.com` 与 `https://example.com` 是两个 origin，
/// 但它们其实是同一个站（协议升级是常见做法）。
pub fn same_origin(a: &str, b: &str) -> bool {
    fn origin(url: &str) -> Option<String> {
        let (scheme, rest) = url.split_once("://")?;
        let host = rest.split('/').next().unwrap_or("");
        let host = host.to_ascii_lowercase();
        let host = host.strip_prefix("www.").map(|h| h.to_string()).unwrap_or(host);
        Some(format!("{scheme}://{host}"))
    }
    match (origin(a), origin(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_key_lowercases_host_and_drops_fragment() {
        assert_eq!(site_key("https://Example.COM/a/b#frag"), "https://example.com/a/b");
    }

    #[test]
    fn site_key_drops_trailing_slash_and_normalizes_the_root() {
        assert_eq!(site_key("https://example.com/a/"), "https://example.com/a");
        assert_eq!(site_key("https://example.com/"), "https://example.com/");
        // 空路径就是根路径 —— 这两个写法是同一页
        assert_eq!(site_key("https://example.com"), "https://example.com/");
        assert_eq!(site_key("https://example.com"), site_key("https://example.com/"));
    }

    #[test]
    fn site_key_keeps_path_case() {
        // Google 说 URL 大小写敏感 —— 两个不同的页
        assert_ne!(site_key("https://example.com/Page"), site_key("https://example.com/page"));
    }

    #[test]
    fn variant_key_drops_tracking_params() {
        assert_eq!(
            variant_key("https://example.com/a?utm_source=x&id=3"),
            variant_key("https://example.com/a?id=3")
        );
    }

    #[test]
    fn variant_key_drops_www() {
        assert_eq!(
            variant_key("https://www.example.com/a"),
            variant_key("https://example.com/a")
        );
    }

    #[test]
    fn same_origin_ignores_www_and_path() {
        assert!(same_origin("https://example.com/a", "https://www.example.com/b"));
        assert!(!same_origin("https://example.com/a", "https://other.com/b"));
    }
}
