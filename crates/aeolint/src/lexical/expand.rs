//! 站内共现：把 query 扩成「这个站是怎么说话的」。
//!
//! **站内** = 统计用的语料是这个站自己的页面（我们抓下来的那些）。
//! 不是互联网，不是维基，就这个站 —— 所以这份「语义」恰好是这个站的语义。
//!
//! 手法是检索里的经典做法 **RM3（伪相关反馈）**：
//!
//! 1. 先拿 query 查一遍 → 得到前 k 篇（「伪相关集」）
//! 2. 看这几篇里哪些词反复出现 → 挑出**不在 query 里**的那些当**扩展词**
//! 3. 拿 query + 扩展词（降权）再查一遍 → **排序变了**
//!
//! 例子（中文站）：query 是「怎么把设备重置」，首查命中一篇讲「恢复出厂设置」的页面 ——
//! 「重置」和「恢复」没共享一个字，但用户问的是同一件事。那几篇里与 query 的词
//! 反复一起出现的词（「恢复」「出厂设置」）就是扩展词；再查一遍，另一篇只写
//! 「恢复出厂设置步骤」的页面就排上来了。
//!
//! **边界（重要）**：
//!
//! - 扩展词**只用来排序**，不参与判定。「站内没有『重置』这个词」这句话，
//!   不能被一个近义词糊弄过去 —— 缺哪些词，仍按用户的原词算。
//! - 捕捉的是**关联**，不是**意思**。「重置」↔「恢复」在这个站的文本里一起出现，
//!   这是统计上的关联，不是词典意义上的同义。
//! - 只在这个站成立。换个站，同一个 query 的扩展词就不一样。
//! - 语料要够。5 页的站做不出统计，200 页的站才有意义。

use std::collections::HashMap;

use super::builder::SourceDoc;
use super::query::is_stop_word;
use super::ranker::{Hit, Ranker};

/// 伪相关集取几篇。
const PSEUDO_RELEVANT_K: usize = 5;

/// 扩展词取几个。
const EXPANSION_TERMS: usize = 8;

/// 一个词至少在伪相关集里出现这么多次才算扩展词。
///
/// 出现一次的多半是巧合（页脚的一句话、某个专有名词）。
const MIN_PR_COUNT: usize = 2;

/// 扩展词的权重 —— 相对原词。
///
/// 低于 1：扩展词只是**把候选捞上来**，不该把原词的命中挤下去。
pub const EXPANSION_WEIGHT: f32 = 0.3;

/// 一个扩展词：两副面孔。
///
/// 词干拿去检索（索引里存的是词干），词面拿去写报告
/// （用户看见的应该是站里原来就在用的那个写法，不是内部词干）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expansion {
    /// 词干：拿去跟索引里的 term 对。
    pub stem: String,
    /// 词面：站里原文的写法，报告里给人看。
    pub surface: String,
}

/// 全站每个词出现多少次。
///
/// 用来把「伪相关集里常见」和「**站内**到处都常见」分开：
/// 一个词在全站都常见（页脚的「版权所有」），它对这一条 query 就没有信息量。
///
/// 这里数的是**词干**：与伪相关集里数的、以及与索引里存的，都是同一套。
pub fn global_counts(ranker: &Ranker, pages: &[SourceDoc], lang: &str) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for page in pages {
        for term in ranker.analyze(&page.body, lang) {
            *counts.entry(term.stem).or_insert(0) += 1;
        }
    }
    counts
}

/// 挑扩展词。
///
/// 打分用「集中在伪相关集里的程度」：在伪相关集里出现得多、在全站出现得少的词排前面。
/// 这就是 RM3 的相关性模型 —— 不是「哪个词最常见」，是「哪个词是这几篇特有的」。
///
/// `query_terms` 是 query 的**词干**：扩展词与它撞上就说明是同一个词，
/// 不能既当扩展词又当原词。
pub fn expansion_terms(
    ranker: &Ranker,
    hits: &[Hit],
    pages: &[SourceDoc],
    lang: &str,
    query_terms: &[String],
    global: &HashMap<String, usize>,
) -> Vec<Expansion> {
    // 词干 → 词面：同一套统计按词干算，报告按词面写。
    // 同一个词干可能有多种写法，取**第一次**出现的那个 ——
    // 与 query 那边同一个规矩：先写的那个才是用户最先想说的那个。
    let mut surfaces: HashMap<String, String> = HashMap::new();
    let mut pr_counts: HashMap<String, usize> = HashMap::new();
    for hit in hits.iter().take(PSEUDO_RELEVANT_K) {
        let Some(page) = pages.iter().find(|p| p.url == hit.url) else {
            continue;
        };
        let text = format!("{} {} {}", page.title, page.h1, page.body);
        for term in ranker.analyze(&text, lang) {
            // 停用词按**词面**判 —— 与 query 那边同一个规矩。
            // 判词干会漏掉一种情况："being" 的词干是 "be"（在停用词表里），
            // 于是页面上的 "being" 被当成停用词扔了，而 query 里的 "being" 留着 ——
            // 两边对同一个词的说法不一样。
            if is_stop_word(&term.surface) {
                continue;
            }
            if query_terms.iter().any(|t| t == &term.stem) {
                continue;
            }
            surfaces.entry(term.stem.clone()).or_insert(term.surface);
            *pr_counts.entry(term.stem).or_insert(0) += 1;
        }
    }

    let mut scored: Vec<(String, f64)> = pr_counts
        .into_iter()
        .filter(|(_, count)| *count >= MIN_PR_COUNT)
        .map(|(term, count)| {
            let total = global.get(&term).copied().unwrap_or(count).max(1);
            // 集中在伪相关集里的程度：出现得越多、站内越少见，越有信息量
            (term, count as f64 / total as f64)
        })
        .collect();
    scored.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.0.cmp(&b.0))
    });

    scored
        .into_iter()
        .take(EXPANSION_TERMS)
        .map(|(stem, _)| Expansion {
            surface: surfaces.get(&stem).cloned().unwrap_or_else(|| stem.clone()),
            stem,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_expansion_weight_is_below_one() {
        // 扩展词只把候选捞上来，不该把原词的命中挤下去
        assert!(EXPANSION_WEIGHT < 1.0);
    }
}
