//! Query 解析：把一行文本拆成 OR / +AND / "phrase" 三种语义。
//!
//! 为什么不直接用 tantivy 的 QueryParser：
//! tantivy 的语法是 `AND` / `OR` 关键字，没有 `+term` 前缀写法
//! （查证：tantivy-query-grammar 0.27 的词法里只有 AND/OR/NOT/IN 标签）。
//! 而这套工具的查询串是给「不懂检索语法的人」写的，`+` 和引号更符合直觉，
//! 所以自己解析、自己拼 Boolean 树。

use tantivy::query::{AllQuery, BooleanQuery, Occur, PhraseQuery, Query, TermQuery};
use tantivy::schema::{Field, Term};
use tantivy::tokenizer::TextAnalyzer;

use super::tokenizers::Analyzed;

/// 解析出的一条 query 的结构。
///
/// 每个词都带两副面孔（见 [`Analyzed`]）：**词干**拿去跟索引对，
/// **词面**（用户自己写的那一串）拿去写报告。
///
/// 报告说「缺 timeout」而用户写的是 "timeouts"，用户会以为这工具在胡说；
/// 反过来报告说「缺 timeouts」而页面上写的是 "timeout」，同样说不通。
/// 所以两边都留着。
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedQuery {
    /// 原始 query 文本。
    pub raw: String,
    /// 参与召回的 term（按 query 语言分词后得到，已去重）。
    pub terms: Vec<Analyzed>,
    /// 强制词（`+` 前缀）：必须全部命中。
    pub required: Vec<Analyzed>,
    /// 短语（引号）：要求位置相邻。
    pub phrases: Vec<Vec<Analyzed>>,
    /// 被停用词过滤掉的词（记录下来帮判断「字面有但被切掉」）。
    pub dropped: Vec<String>,
}

/// 一个 query 分句的语义。
#[derive(Debug, Clone, PartialEq)]
enum Clause {
    /// 普通词：OR 语义。
    Term(String),
    /// 强制词：AND 语义。
    Required(String),
    /// 短语：位置相邻。
    Phrase(Vec<String>),
}

/// 把 query 文本切成子句。
///
/// 规则：
/// - `"..."` → 短语（可以和其他子句混在一行里）
/// - `+word` → 强制词
/// - 其余按空白切分 → 普通词
fn split_clauses(input: &str) -> Vec<Clause> {
    let mut clauses = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }

        if c == '"' {
            // 引号内是短语
            i += 1;
            let mut phrase = String::new();
            while i < chars.len() && chars[i] != '"' {
                phrase.push(chars[i]);
                i += 1;
            }
            // 跳过闭引号
            if i < chars.len() {
                i += 1;
            }
            if !phrase.trim().is_empty() {
                clauses.push(Clause::Phrase(
                    phrase.split_whitespace().map(|s| s.to_string()).collect(),
                ));
            }
            continue;
        }

        if c == '+' {
            i += 1;
            let mut word = String::new();
            while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '"' {
                word.push(chars[i]);
                i += 1;
            }
            if !word.is_empty() {
                clauses.push(Clause::Required(word));
            }
            continue;
        }

        // 普通词：吃到下一个空白或引号为止
        let mut word = String::new();
        while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '"' {
            word.push(chars[i]);
            i += 1;
        }
        if !word.is_empty() {
            clauses.push(Clause::Term(word));
        }
    }

    clauses
}

/// 停用词表。
///
/// 只收英文常见虚词 —— 英文停用词表现成的是一大包（100+ 词），
/// 但对「SEO 关键词命中」这个场景，收太多反而误伤：
/// 用户查 "webhook to" 的时候 "to" 被丢掉是合理的，
/// 但把 "out" "up" 这种也丢掉，会让报告说「缺 up」而用户根本不关心。
/// 所以这里用一张小而保守的表。
const STOP_WORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "but", "by", "for", "if", "in", "into", "is", "it",
    "no", "not", "of", "on", "or", "such", "that", "the", "their", "then", "there", "these", "they",
    "this", "to", "was", "will", "with",
];

pub fn is_stop_word(t: &str) -> bool {
    STOP_WORDS.contains(&t.to_ascii_lowercase().as_str())
}

/// 解析一条 query（不指定语言时用默认语言）。
///
/// `analyzer` 必须是该 query 语言对应的分词器 —— 与建索引时同一套，
/// 否则 term 词形对不上，短语查询必挂。
///
/// `stems` 说明这条链有没有做词干化：做了的话，每个词都多带一个
/// **词面**（用户自己写的那一串），报告用词面，检索用词干。
///
/// 为什么停用词按**词面**判而不是按词干：停用词是语言现象，不是词形现象 ——
/// "there" 之所以是停用词，跟它怎么被词干化成 "ther" 没关系。
/// （眼下这张表里的 34 个词恰好都不会被 Snowball 改动，所以两种判法结果一样；
/// 但那是巧合，不是道理。）
pub fn parse_query(raw: &str, analyzer: &mut TextAnalyzer, stems: bool) -> ParsedQuery {
    let clauses = split_clauses(raw);

    let mut terms: Vec<Analyzed> = Vec::new();
    let mut required: Vec<Analyzed> = Vec::new();
    let mut phrases: Vec<Vec<Analyzed>> = Vec::new();
    let mut dropped: Vec<String> = Vec::new();

    for clause in clauses {
        match clause {
            Clause::Term(w) => {
                for t in super::tokenizers::analyze(analyzer, &w, stems) {
                    if is_stop_word(&t.surface) {
                        if !dropped.contains(&t.surface) {
                            dropped.push(t.surface);
                        }
                        continue;
                    }
                    push_unique(&mut terms, t);
                }
            }
            Clause::Required(w) => {
                for t in super::tokenizers::analyze(analyzer, &w, stems) {
                    if is_stop_word(&t.surface) {
                        if !dropped.contains(&t.surface) {
                            dropped.push(t.surface);
                        }
                        continue;
                    }
                    push_unique(&mut required, t);
                }
            }
            Clause::Phrase(words) => {
                // 短语整体分词：保留词序，位置信息是短语查询的命门
                let mut toks = Vec::new();
                for w in &words {
                    for t in super::tokenizers::analyze(analyzer, w, stems) {
                        if is_stop_word(&t.surface) {
                            if !dropped.contains(&t.surface) {
                                dropped.push(t.surface);
                            }
                            continue;
                        }
                        toks.push(t);
                    }
                }
                if !toks.is_empty() {
                    phrases.push(toks);
                }
            }
        }
    }

    ParsedQuery {
        raw: raw.to_string(),
        terms,
        required,
        phrases,
        dropped,
    }
}

/// 往列表里加一个词，已有的词不算重复。
///
/// **去重按词干，保留最先出现的那一个**：
/// query 写 "timeout timeouts" 时，两者的词干都是 "timeout"，
/// 报告里显示哪一个？显示**先写的那个** —— query 是从左往右读的，
/// 第一次出现的那个才是用户最先想说的那个。
/// 后来的那个词面就此丢掉（它与先前的词干等价，报告里多说一遍反而啰嗦）。
fn push_unique(list: &mut Vec<Analyzed>, t: Analyzed) {
    if !list.iter().any(|e| e.stem == t.stem) {
        list.push(t);
    }
}

/// 把解析结果拼成 tantivy 查询。
///
/// 结构：`所有强制词 AND 所有短语 AND (所有普通词的 OR)`。
/// 普通词部分没有时退化成 `AllQuery`（匹配全部），
/// 否则「只有强制词」的 query 会变成空集。
///
/// boost 在这里生效：每个字段上的 term 查询用 `BoostQuery` 乘上字段权重，
/// 同词在 title 的得分因此高于 body。
pub fn build_query(
    parsed: &ParsedQuery,
    fields: &[Field],
    boosts: &[f32],
) -> Box<dyn Query> {
    let mut must: Vec<(Occur, Box<dyn Query>)> = Vec::new();

    for t in &parsed.required {
        must.push((Occur::Must, field_term_query(&t.stem, fields, boosts)));
    }

    for phrase in &parsed.phrases {
        // 短语必须在同一个字段里相邻，所以逐字段建一个 PhraseQuery 再 OR 起来
        let mut per_field: Vec<(Occur, Box<dyn Query>)> = Vec::new();
        for (field, boost) in fields.iter().zip(boosts.iter()) {
            let terms: Vec<Term> = phrase
                .iter()
                .map(|t| Term::from_field_text(*field, &t.stem))
                .collect();
            if terms.is_empty() {
                continue;
            }
            per_field.push((
                Occur::Should,
                Box::new(tantivy::query::BoostQuery::new(
                    Box::new(PhraseQuery::new(terms)),
                    *boost,
                )),
            ));
        }
        if per_field.is_empty() {
            continue;
        }
        must.push((Occur::Must, Box::new(BooleanQuery::new(per_field))));
    }

    if !parsed.terms.is_empty() {
        let mut per_field: Vec<(Occur, Box<dyn Query>)> = Vec::new();
        for (field, boost) in fields.iter().zip(boosts.iter()) {
            for t in &parsed.terms {
                per_field.push((
                    Occur::Should,
                    Box::new(tantivy::query::BoostQuery::new(
                        Box::new(TermQuery::new(
                            Term::from_field_text(*field, &t.stem),
                            tantivy::schema::IndexRecordOption::WithFreqs,
                        )),
                        *boost,
                    )),
                ));
            }
        }
        must.push((Occur::Must, Box::new(BooleanQuery::new(per_field))));
    } else if parsed.required.is_empty() && parsed.phrases.is_empty() {
        // 一个词都没有（例如全是停用词）→ 匹配全部，避免误报成 miss
        must.push((Occur::Must, Box::new(AllQuery)));
    }

    Box::new(BooleanQuery::new(must))
}

/// 带扩展词的查询：原词照旧是 must，扩展词是 should（降权）。
///
/// 为什么这么分层：扩展词的作用是**把候选捞上来**，不是**取代原词**。
/// 放进 must 会让「只命中扩展词」的页面也进结果 —— 那是另一回事（语义搜索）。
///
/// `expansion` 传进来的是**词干** —— 索引里存的就是词干，
/// 拿词面去查等于查一个不存在的 term。
pub fn build_query_with_expansion(
    parsed: &ParsedQuery,
    fields: &[Field],
    boosts: &[f32],
    expansion: &[String],
    expansion_weight: f32,
) -> Box<dyn Query> {
    let base = build_query(parsed, fields, boosts);
    if expansion.is_empty() {
        return base;
    }
    let mut per_field: Vec<(Occur, Box<dyn Query>)> = Vec::new();
    for (field, boost) in fields.iter().zip(boosts.iter()) {
        for term in expansion {
            per_field.push((
                Occur::Should,
                Box::new(tantivy::query::BoostQuery::new(
                    Box::new(TermQuery::new(
                        Term::from_field_text(*field, term),
                        tantivy::schema::IndexRecordOption::WithFreqs,
                    )),
                    *boost * expansion_weight,
                )),
            ));
        }
    }
    Box::new(BooleanQuery::new(vec![
        (Occur::Must, base),
        (Occur::Should, Box::new(BooleanQuery::new(per_field))),
    ]))
}

/// 单个词在所有字段上的 OR 查询，字段各自带 boost。
fn field_term_query(term: &str, fields: &[Field], boosts: &[f32]) -> Box<dyn Query> {
    let mut clauses: Vec<(Occur, Box<dyn Query>)> = Vec::new();
    for (field, boost) in fields.iter().zip(boosts.iter()) {
        clauses.push((
            Occur::Should,
            Box::new(tantivy::query::BoostQuery::new(
                Box::new(TermQuery::new(
                    Term::from_field_text(*field, term),
                    tantivy::schema::IndexRecordOption::WithFreqs,
                )),
                *boost,
            )),
        ));
    }
    Box::new(BooleanQuery::new(clauses))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tantivy::tokenizer::{
        Language, LowerCaser, RemoveLongFilter, SimpleTokenizer, Stemmer, TextAnalyzer,
    };

    /// 不做词干化的链（中日韩那种）。
    fn analyzer() -> TextAnalyzer {
        TextAnalyzer::builder(SimpleTokenizer::default())
            .filter(RemoveLongFilter::limit(40))
            .filter(LowerCaser)
            .build()
    }

    /// 拉丁字母那条链：带英文词干化。
    fn stemming_analyzer() -> TextAnalyzer {
        TextAnalyzer::builder(SimpleTokenizer::default())
            .filter(RemoveLongFilter::limit(40))
            .filter(LowerCaser)
            .filter(Stemmer::new(Language::English))
            .build()
    }

    /// 词干序列（拿去跟索引对的那个）。
    fn stems(q: &ParsedQuery) -> Vec<&str> {
        q.terms.iter().map(|t| t.stem.as_str()).collect()
    }

    /// 词面序列（报告里给人看的那个）。
    fn surfaces(q: &ParsedQuery) -> Vec<&str> {
        q.terms.iter().map(|t| t.surface.as_str()).collect()
    }

    #[test]
    fn plain_terms_are_or_semantics() {
        let mut a = analyzer();
        let q = parse_query("webhook timeout", &mut a, false);
        assert_eq!(stems(&q), vec!["webhook", "timeout"]);
        assert!(q.required.is_empty());
        assert!(q.phrases.is_empty());
    }

    #[test]
    fn plus_prefix_marks_required() {
        let mut a = analyzer();
        let q = parse_query("+webhook +timeout retry", &mut a, false);
        assert_eq!(
            q.required.iter().map(|t| t.stem.as_str()).collect::<Vec<_>>(),
            vec!["webhook", "timeout"]
        );
        assert_eq!(stems(&q), vec!["retry"]);
    }

    #[test]
    fn quotes_make_phrase() {
        let mut a = analyzer();
        let q = parse_query("\"webhook timeout\"", &mut a, false);
        assert_eq!(
            q.phrases[0].iter().map(|t| t.stem.as_str()).collect::<Vec<_>>(),
            vec!["webhook", "timeout"]
        );
        assert!(q.terms.is_empty());
    }

    #[test]
    fn stop_words_are_dropped_and_recorded() {
        let mut a = analyzer();
        let q = parse_query("webhook to timeout", &mut a, false);
        assert_eq!(stems(&q), vec!["webhook", "timeout"]);
        assert_eq!(q.dropped, vec!["to"]);
    }

    #[test]
    fn mixed_syntax_parses_all_three_kinds() {
        let mut a = analyzer();
        let q = parse_query("+webhook \"retry policy\" latency", &mut a, false);
        assert_eq!(
            q.required.iter().map(|t| t.stem.as_str()).collect::<Vec<_>>(),
            vec!["webhook"]
        );
        assert_eq!(
            q.phrases[0].iter().map(|t| t.stem.as_str()).collect::<Vec<_>>(),
            vec!["retry", "policy"]
        );
        assert_eq!(stems(&q), vec!["latency"]);
    }

    #[test]
    fn the_stem_goes_to_the_index_and_the_surface_goes_to_the_report() {
        let mut a = stemming_analyzer();
        let q = parse_query("timeouts", &mut a, true);
        // 匹配用词干：页面上写 "timeouts"、用户查 "timeout"，两边得对上
        assert_eq!(stems(&q), vec!["timeout"]);
        // 报告用词面：用户自己写的那一串
        assert_eq!(surfaces(&q), vec!["timeouts"]);
    }

    #[test]
    fn two_spellings_of_one_stem_keep_the_first() {
        let mut a = stemming_analyzer();
        let q = parse_query("timeout timeouts", &mut a, true);
        // 同一个词干只留一份，词面取先写的那个
        assert_eq!(stems(&q), vec!["timeout"]);
        assert_eq!(surfaces(&q), vec!["timeout"]);
    }

    #[test]
    fn stop_words_are_judged_by_the_surface_not_the_stem() {
        let mut a = stemming_analyzer();
        let q = parse_query("webhook to timeout", &mut a, true);
        assert_eq!(stems(&q), vec!["webhook", "timeout"]);
        assert_eq!(q.dropped, vec!["to"]);
    }
}
