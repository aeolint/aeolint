//! 词面层的覆盖面规则：query 与站点的内容对不对得上。
//!
//! 这一族是**并进 aeolint 时新写的** —— hitcheck 那边只有数据
//! （命中了哪些页、缺哪些词、谁在抢），没有规则。这一层把那些数据
//! 变成可以直接照着改的结论。
//!
//! 四条规则，两条是 hitcheck 数据的规则化，两条是 hitcheck 根本做不到的：
//!
//! - `lexical/query-uncovered` —— 站内没有一篇页面把这个 query 的词都覆盖了。
//! - `lexical/query-contested` —— 多篇页面咬得紧（蚕食）。
//! - `lexical/query-weak-title` —— query 的词只在正文里出现，没有一篇把它写进标题。
//! - `lexical/query-intent-mismatch` —— query 要的是步骤/对比，命中页给的是别的东西。
//!
//! 最后一条是词面层唯一能跨到「意思」的地方，而它跨得很浅：
//! 它只问「这个形状对不对」，不问「这篇内容对不对」。

use crate::finding::{Finding, Severity};

use super::{Hit, Outcome, QueryStatus};

/// Rule id prefix for this family.
pub const FAMILY: &str = "lexical";

/// 跑这一族的规则。
pub fn run(outcome: &Outcome) -> Vec<Finding> {
    let mut findings = Vec::new();
    for q in &outcome.queries {
        findings.extend(uncovered_rule(q));
        findings.extend(contested_rule(q));
        findings.extend(weak_title_rule(q));
        findings.extend(intent_rule(q));
    }
    findings
}

/// query 要的形状。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Intent {
    /// 怎么做 —— 要的是步骤。
    HowTo,
    /// 对比 —— 要的是表格。
    Comparison,
    /// 看不出来。
    None,
}

/// query 的意图。
///
/// 只认两种：这两种的「页面该长什么样」是明确的，别的猜不准就闭嘴 ——
/// 猜错意图会报一条根本不成立的规则，比不报更糟。
fn intent_of(query: &str) -> Intent {
    let lower = query.to_lowercase();
    if lower.starts_with("how to ")
        || lower.starts_with("how do i ")
        || lower.starts_with("how can i ")
        || lower.starts_with("steps to ")
        || lower.contains("教程")
        || lower.contains("怎么")
        || lower.contains("如何")
    {
        return Intent::HowTo;
    }
    if lower.contains(" vs ")
        || lower.contains(" vs.")
        || lower.contains(" versus ")
        || lower.contains("difference between")
        || lower.contains("对比")
        || lower.contains("比较")
    {
        return Intent::Comparison;
    }
    Intent::None
}

/// 站内没有一篇页面把这个 query 的词都覆盖了。
///
/// 判据不是「零命中」：BM25 是 OR 语义，零命中几乎不发生 ——
/// 真正的情况是「命中了，但每一篇都缺词」。
fn uncovered_rule(q: &super::QueryOutcome) -> Vec<Finding> {
    if q.status != QueryStatus::Partial {
        return Vec::new();
    }
    let Some(best) = q.hits.first() else {
        return Vec::new();
    };
    let missing = if best.missing.is_empty() {
        &q.missing_terms
    } else {
        &best.missing
    };
    if missing.is_empty() {
        return Vec::new();
    }
    vec![Finding::new(
        "lexical/query-uncovered",
        FAMILY,
        Severity::Warning,
        format!(
            "No page on this site covers \"{}\" — the closest match ({}) is missing: {}.",
            q.query,
            best.url,
            missing.join(", ")
        ),
        "Either write a page that covers the whole question, or point the existing page at it — as it is, no page on the site answers it in full.",
    )
    .with_location(best.url.clone())]
}

/// 多篇页面咬得紧 —— 蚕食。
fn contested_rule(q: &super::QueryOutcome) -> Vec<Finding> {
    if !q.contested || q.contenders.len() < 2 {
        return Vec::new();
    }
    let urls: Vec<String> = q.contenders.iter().map(|c| c.url.clone()).collect();
    vec![Finding::new(
        "lexical/query-contested",
        FAMILY,
        Severity::Warning,
        format!(
            "{} pages compete for \"{}\": {}.",
            q.contenders.len(),
            q.query,
            urls.join(", ")
        ),
        "Decide which page should own this question, and point the others at it. An engine picks one of them — the rest are written for nothing.",
    )
    .with_location(urls[0].clone())]
}

/// query 的词只在正文里出现 —— 没有一篇页面把它写进标题。
///
/// 弱命中不是缺：这个词确实在页面上。弱的意思是**页面没有声称讲这件事** ——
/// 标题与 h1 是页面给人的信号，词只躺在正文里，引擎与读者都拿不到这个信号。
fn weak_title_rule(q: &super::QueryOutcome) -> Vec<Finding> {
    if q.weak_terms.is_empty() {
        return Vec::new();
    }
    vec![Finding::new(
        "lexical/query-weak-title",
        FAMILY,
        Severity::Info,
        format!(
            "The pages matching \"{}\" only mention {} in the body — none of them claims it in the title.",
            q.query,
            q.weak_terms.join(", ")
        ),
        "Put the question's key words in the title of the page that should answer it. A word that only appears in the body is a weak signal at best.",
    )
    .with_location("body > p")]
}

/// query 要的形状，命中页给的不是。
///
/// 这一条是词面层唯一跨到「意思」的地方，而它跨得很浅：
/// 只问形状（有没有步骤 / 有没有表格），不问内容对不对。
fn intent_rule(q: &super::QueryOutcome) -> Vec<Finding> {
    let intent = intent_of(&q.query);
    if intent == Intent::None {
        return Vec::new();
    }
    let mut findings = Vec::new();
    for hit in &q.hits {
        let missing = match intent {
            Intent::HowTo => {
                if hit.structure.steps {
                    continue;
                }
                "steps to follow"
            }
            Intent::Comparison => {
                if hit.structure.table || hit.structure.comparison {
                    continue;
                }
                "a comparison to read"
            }
            Intent::None => continue,
        };
        findings.push(
            Finding::new(
                "lexical/query-intent-mismatch",
                FAMILY,
                Severity::Warning,
                format!(
                    "The query \"{}\" asks for {}, but the page that matches it ({}) has none.",
                    q.query, missing, hit.url
                ),
                "Give that page the shape the question asks for: numbered steps for a how-to, a table for a comparison.",
            )
            .with_location(hit.url.clone()),
        );
        // 一条 query 只报一次 —— 命中的前几页往往缺同一样东西，报一遍就够。
        break;
    }
    findings
}

/// 这一族有几条规则。
pub fn rules_count() -> usize {
    4
}

/// 命中的页面（给测试与报告用）。
pub fn hits_of(q: &super::QueryOutcome) -> &[Hit] {
    &q.hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexical::extract::Structure;

    fn query_outcome(query: &str, hits: Vec<Hit>) -> super::super::QueryOutcome {
        super::super::QueryOutcome {
            query: query.to_string(),
            terms: vec![],
            status: QueryStatus::Full,
            hits,
            missing_terms: vec![],
            weak_terms: vec![],
            expansion: vec![],
            contested: false,
            contenders: vec![],
        }
    }

    fn hit(url: &str, structure: Structure) -> Hit {
        Hit {
            rank: 1,
            url: url.to_string(),
            score: 10.0,
            matched: vec![],
            missing: vec![],
            weak: vec![],
            structure,
        }
    }

    #[test]
    fn a_how_to_query_wants_steps() {
        assert_eq!(intent_of("how to reset the device"), Intent::HowTo);
        assert_eq!(intent_of("如何重置设备"), Intent::HowTo);
        assert_eq!(intent_of("rust vs go"), Intent::Comparison);
        assert_eq!(intent_of("rust 与 go 的对比"), Intent::Comparison);
        assert_eq!(intent_of("webhook retry"), Intent::None);
    }

    #[test]
    fn a_page_without_steps_misses_a_how_to_query() {
        let q = query_outcome("how to reset the device", vec![hit("https://x/a", Structure::default())]);
        let findings = intent_rule(&q);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].rule_id, "lexical/query-intent-mismatch");
    }

    #[test]
    fn a_page_with_steps_answers_a_how_to_query() {
        let q = query_outcome(
            "how to reset the device",
            vec![hit(
                "https://x/a",
                Structure {
                    steps: true,
                    ..Structure::default()
                },
            )],
        );
        assert!(intent_rule(&q).is_empty());
    }
}
