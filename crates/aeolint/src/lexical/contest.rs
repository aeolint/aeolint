//! 蚕食检测：页面之间互相抢流量的信号。
//!
//! 背景：SEO/AEO 里有个反复出现的现象叫**蚕食（cannibalization）** ——
//! 同一个 query 有好几篇页面都排得上，而搜索引擎与答案引擎只会挑一篇，
//! 其余的页面就等于没有。
//!
//! 判定标准：候选者的分数达到第一名的 `ratio` 倍即算「咬得紧」。
//!
//! 为什么用比值：BM25 的绝对分跨 query 不可比 —— query 的词数、文档长度
//! 都会改写分数量级。同一条 query 内部的名次差距才有意义，比值把这件事
//! 归一化，阈值才有稳定含义。
//!
//! 为什么第一名与第二名比，而不是两两比：引擎在这条 query 上只会选一篇，
//! 所以「谁跟得上第一名」才是争抢的判据。跟第三名比没意义。
//!
//! 边界（很重要）：
//! - 这是**词面层面**的信号，不是判决。BM25 排第一不等于真会被选中。
//! - **不做语义相似**。共享的是词，不是意思。
//! - 全部从本地索引算，不联网、不查真实排名。

use crate::lexical::Hit;

/// 一篇咬得紧的页面。
#[derive(Debug, Clone, serde::Serialize)]
pub struct Contender {
    pub url: String,
    pub score: f32,
    /// 与第一名的分差。
    pub gap: f32,
}

/// 算出这条 query 的争抢者。
///
/// 返回按分数降序的竞争者（含第一名自己，gap 为 0）。
/// **只有一篇咬得紧时返回空数组** —— 一篇不算争抢：
/// 引擎挑它没别的可选，不存在流量被分走的问题。
pub fn contenders_of(top: &[Hit], ratio: f32) -> Vec<Contender> {
    let Some(first) = top.first() else {
        return Vec::new();
    };
    // 第一名分数为 0 的情形：所有候选都并列 0，此时任何比值都没意义，
    // 保守起见不报争抢 —— 「零分并列」不代表它们在抢流量。
    if first.score <= 0.0 {
        return Vec::new();
    }

    let mut out = Vec::new();
    for h in top {
        if h.score <= 0.0 {
            break;
        }
        let rel = h.score / first.score;
        if rel >= ratio {
            out.push(Contender {
                url: h.url.clone(),
                score: h.score,
                gap: first.score - h.score,
            });
        }
    }
    // 只有一篇就是「没人在抢」，报告不该出现这个字段
    if out.len() < 2 {
        return Vec::new();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexical::extract::Structure;

    fn hit(url: &str, score: f32) -> Hit {
        Hit {
            rank: 1,
            url: url.to_string(),
            score,
            matched: vec![],
            missing: vec![],
            weak: vec![],
            structure: Structure::default(),
        }
    }

    #[test]
    fn tight_pair_is_contested() {
        let top = vec![hit("a", 10.0), hit("b", 8.0)];
        let c = contenders_of(&top, 0.7);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].url, "a");
        assert_eq!(c[0].gap, 0.0);
        assert!((c[1].gap - 2.0).abs() < 1e-6, "{c:?}");
    }

    #[test]
    fn wide_gap_is_not_contested() {
        let top = vec![hit("a", 10.0), hit("b", 3.0)];
        assert!(contenders_of(&top, 0.7).is_empty());
    }

    #[test]
    fn single_hit_is_never_contested() {
        let top = vec![hit("a", 10.0)];
        assert!(contenders_of(&top, 0.7).is_empty());
    }

    #[test]
    fn empty_top_is_never_contested() {
        assert!(contenders_of(&[], 0.7).is_empty());
    }
}
