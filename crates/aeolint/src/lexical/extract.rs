//! 页面抽取：把一段 HTML 变成 title / h1 / h2 / body 四段纯文本，外加结构事实。
//!
//! 为什么自己写而不用现成的 html2md 之类：我们要的不是「渲染后的 markdown」，
//! 而是「给检索引擎看的那几段文字」。多一分转换就多一份噪声，
//! 噪声会直接变成 BM25 里的假 term，把「缺哪个词」的结论带偏。

use anyhow::Result;
use scraper::{Html, Selector};

/// 抽出来的文档内容。
#[derive(Debug, Clone, Default)]
pub struct Extracted {
    pub title: String,
    pub h1: String,
    pub h2: String,
    pub body: String,
    /// 页面结构的事实 —— 词面层看不见这些，覆盖面判断却要靠它们。
    pub structure: Structure,
}

/// 页面结构的事实。
///
/// 为什么要有它：query 有意图（怎么做 / 对比 / 步骤），页面有形状（有没有步骤、
/// 有没有表格）。词面命中只回答「这个词在不在」，回答不了「这个页面答的是不是
/// 这个问题」。这一层补的就是那个缺口 —— 它是 hitcheck 那边完全没有的维度。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Structure {
    /// 有没有成步骤的段落（有序列表或 "Step N" 标题）。
    pub steps: bool,
    /// 有没有表格。
    pub table: bool,
    /// 有没有对比（"A vs B" 这类标题或表格）。
    pub comparison: bool,
}

/// 从一段 HTML 抽出字段。
pub fn extract(raw: &str) -> Result<Extracted> {
    extract_html(raw)
}

/// HTML 抽取：只取 title / h1 / h2 / 正文纯文本。
///
/// 关键点：`<script>` / `<style>` / `<noscript>` 的内容必须剔掉。
/// 它们常含大量标识符词（"webpack"、"module"、"config"），
/// 留在 body 里会让「你的页面其实提到了 webpack」变成假阳性。
///
/// scraper 0.29 没有「删除节点」的 API，所以正文靠遍历树来攒：
/// 遇到要剔除的标签就整棵子树跳过。
fn extract_html(raw: &str) -> Result<Extracted> {
    let document = Html::parse_document(raw);

    let title_sel = Selector::parse("title").map_err(|e| anyhow::anyhow!("解析 title 选择器: {e:?}"))?;
    let h1_sel = Selector::parse("h1").map_err(|e| anyhow::anyhow!("解析 h1 选择器: {e:?}"))?;
    let h2_sel = Selector::parse("h2").map_err(|e| anyhow::anyhow!("解析 h2 选择器: {e:?}"))?;

    let title = document
        .select(&title_sel)
        .next()
        .map(|e| clean_text(&e.text().collect::<Vec<_>>().join(" ")))
        .unwrap_or_default();

    let h1 = document
        .select(&h1_sel)
        .map(|e| clean_text(&e.text().collect::<Vec<_>>().join(" ")))
        .collect::<Vec<_>>()
        .join(" ");
    let h2 = document
        .select(&h2_sel)
        .map(|e| clean_text(&e.text().collect::<Vec<_>>().join(" ")))
        .collect::<Vec<_>>()
        .join(" ");

    // 正文 = 遍历树，剔除 script/style/noscript/template/svg 的整棵子树
    let mut body_parts: Vec<String> = Vec::new();
    collect_visible_text(document.tree.root(), &mut body_parts);

    // 图片的 alt 文本也进正文。
    //
    // 为什么：搜索引擎把 alt 当成页面文本索引（John Mueller：「it's like other text
    // on the page」），图片是链接时 alt 还充当锚文本。
    // 所以一个只写在 alt 里的词，真实检索能命中 —— 报告若说它「缺」就是在说谎。
    // 为什么进 body 而不是单开字段：alt 是图片的文字替代，属于正文级信息；
    // 单开字段会牵动 schema 与 boost，而这次的结论不该改权重。
    let mut alt_parts: Vec<String> = Vec::new();
    collect_alt_text(document.tree.root(), &mut alt_parts);
    body_parts.extend(alt_parts);

    let body = clean_text(&body_parts.join(" "));

    let structure = extract_structure(&document);

    Ok(Extracted {
        title,
        h1,
        h2,
        body,
        structure,
    })
}

/// 页面结构的事实。
///
/// 判据都取最宽的那一个 —— 宁可结构认定宽一点，也不要把「其实有步骤」的页面
/// 判成没有：后者会报一条根本不成立的规则。
fn extract_structure(document: &Html) -> Structure {
    let mut structure = Structure::default();

    // 步骤：一个至少两项的有序列表，或一个 "Step N" 开头的标题
    if let Ok(sel) = Selector::parse("ol") {
        for list in document.select(&sel) {
            let items = list.select(&Selector::parse("li").unwrap()).count();
            if items >= 2 {
                structure.steps = true;
            }
        }
    }
    if let Ok(sel) = Selector::parse("h1, h2, h3") {
        for heading in document.select(&sel) {
            let text = clean_text(&heading.text().collect::<Vec<_>>().join(" "));
            if starts_with_step(&text) {
                structure.steps = true;
            }
        }
    }

    // 表格：至少两行、且某一行至少两列
    if let Ok(sel) = Selector::parse("table") {
        for table in document.select(&sel) {
            let rows = table.select(&Selector::parse("tr").unwrap()).count();
            if rows < 2 {
                continue;
            }
            let cells = table.select(&Selector::parse("td, th").unwrap()).count();
            if cells >= 2 {
                structure.table = true;
            }
        }
    }

    // 对比：标题或表格里出现 "vs" / "对比" 这类说法
    if let Ok(sel) = Selector::parse("h1, h2, h3, caption, th") {
        for el in document.select(&sel) {
            let text = clean_text(&el.text().collect::<Vec<_>>().join(" "));
            if mentions_comparison(&text) {
                structure.comparison = true;
            }
        }
    }

    structure
}

/// 标题是不是以 "Step N" 开头。
fn starts_with_step(text: &str) -> bool {
    let lower = text.trim_start().to_ascii_lowercase();
    if lower.starts_with("step ") || lower.starts_with("step\t") {
        return true;
    }
    // 中文：「步骤 1」「第一步」
    text.trim_start().starts_with('步') && text.trim_start().contains('骤')
}

/// 这段文字里有没有在说「对比」。
fn mentions_comparison(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.contains(" vs ") || lower.contains(" vs.") || lower.contains(" versus ") {
        return true;
    }
    if lower.contains("difference between") {
        return true;
    }
    text.contains('对') && text.contains('比')
}

/// 会带 alt 文本的标签。
///
/// `area` 与 `img` 同理：它是图片热区，alt 承担同样的文字替代作用。
const ALT_TAGS: [&str; 2] = ["img", "area"];

/// 需要整棵跳过的标签。
const SKIP_TAGS: [&str; 5] = ["script", "style", "noscript", "template", "svg"];

/// 递归收集可见文本。
///
/// 用 ego_tree 的 NodeRef 遍历：scraper 把树藏在自己的类型里，
/// 但没有「删除节点」的 API，所以剔除只能靠「跳过整棵子树」实现。
fn collect_visible_text(node: ego_tree::NodeRef<'_, scraper::node::Node>, out: &mut Vec<String>) {
    if let Some(el) = node.value().as_element() {
        let name = el.name().to_ascii_lowercase();
        if SKIP_TAGS.contains(&name.as_str()) {
            return;
        }
    }
    if let Some(text) = node.value().as_text() {
        out.push(text.text.to_string());
    }
    for child in node.children() {
        collect_visible_text(child, out);
    }
}

/// 收集 `<img alt>` / `<area alt>` 的替代文本。
///
/// 为什么单独走一遍而不是在 `collect_visible_text` 里顺手取：
/// alt 是属性不是文本节点，遍历文本节点拿不到它；而这个文本该不该进索引
/// 与「它在树上是不是可见」是两个独立判断，分开写更清楚。
///
/// 空 alt（`alt=""`）不收 —— 那表达的是「装饰性图片」，不是文字替代，
/// 收进去只会给索引添噪音。
fn collect_alt_text(node: ego_tree::NodeRef<'_, scraper::node::Node>, out: &mut Vec<String>) {
    if let Some(el) = node.value().as_element() {
        let name = el.name().to_ascii_lowercase();
        if ALT_TAGS.contains(&name.as_str()) {
            if let Some(alt) = el.attr("alt") {
                let alt = clean_text(alt);
                if !alt.is_empty() {
                    out.push(alt);
                }
            }
        }
    }
    for child in node.children() {
        collect_alt_text(child, out);
    }
}

/// 归一空白：折叠成单空格，避免换行/缩进把一个词拆成两个 term。
fn clean_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = true;
    for c in s.chars() {
        if c.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(c);
            last_space = false;
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_extracts_only_visible_text() {
        let html = r#"
        <html><head><title>Webhook 指南</title>
        <script>var webpack_config = 1;</script>
        <style>.a{color:red}</style></head>
        <body><h1>Webhook 重试</h1><h2>超时处理</h2>
        <p>网络超时后重试三次。</p></body></html>"#;
        let e = extract(html).unwrap();
        assert_eq!(e.title, "Webhook 指南");
        assert_eq!(e.h1, "Webhook 重试");
        assert_eq!(e.h2, "超时处理");
        assert!(e.body.contains("网络超时后重试三次"));
        assert!(!e.body.contains("webpack"), "script 内容不该进 body: {}", e.body);
        assert!(!e.body.contains("color:red"), "style 内容不该进 body: {}", e.body);
    }

    #[test]
    fn clean_text_collapses_whitespace() {
        assert_eq!(clean_text("  a \n\n  b  "), "a b");
    }

    #[test]
    fn html_alt_text_enters_body() {
        // alt 是图片的文字替代，搜索引擎当页面文本索引 —— 漏掉它报告就会说谎
        let html = r#"
        <html><head><title>T</title></head><body>
        <p>正文</p>
        <img src="a.png" alt="webhook retry diagram">
        <area shape="rect" alt="idempotency chart">
        </body></html>"#;
        let e = extract(html).unwrap();
        assert!(e.body.contains("webhook retry diagram"), "{}", e.body);
        assert!(e.body.contains("idempotency chart"), "{}", e.body);
    }

    #[test]
    fn html_empty_alt_is_skipped() {
        // alt="" 是装饰性图片的意思，不该进索引
        let html = r#"<html><body><img src="a.png" alt=""><p>正文</p></body></html>"#;
        let e = extract(html).unwrap();
        assert_eq!(e.body, "正文");
    }

    #[test]
    fn markdown_image_alt_enters_body() {
        let md = "# 标题\n\n![webhook retry 示意图](a.png)\n\n正文\n";
        let e = extract(md).unwrap();
        assert!(e.body.contains("webhook retry 示意图"), "{}", e.body);
    }

    #[test]
    fn markdown_empty_alt_is_skipped() {
        // 空 alt 不额外收一段文字：body 里只剩原始行本身
        let md = "![](a.png)\n\n正文\n";
        let e = extract(md).unwrap();
        assert_eq!(e.body, "![](a.png) 正文");
    }
}
