//! 检索与结果组装：跑 BM25、算每篇文档命中了哪些词、标出缺哪些词。
//!
//! 关键区分：**召回**由 Boolean 树决定，**排序**才由 BM25 决定。
//! 候选集 = 至少命中一个 query term 的文档；Top-K 从候选里排，
//! 不塞入未命中的文档，不凑数。

use tantivy::collector::TopDocs;
use tantivy::query::Query;
use tantivy::schema::{Field, Value};
use tantivy::{Index, IndexReader, TantivyDocument};

use super::config::LexicalConfig;
use super::schema::{LexicalSchema, TextKind};
use super::tokenizers::Analyzed;

use super::query::{build_query, build_query_with_expansion, parse_query, ParsedQuery};

/// 一条 query 的命中结果。
pub struct QueryResult {
    pub parsed: ParsedQuery,
    /// 命中的文档（按分数降序）。
    pub hits: Vec<Hit>,
    /// 整个候选集里都没出现过的词。
    pub missing_global: Vec<String>,
    /// 整个候选集里「只在正文出现」的词。
    pub weak_global: Vec<String>,
}

/// 一篇命中文档。
pub struct Hit {
    pub url: String,
    pub score: f32,
    pub matched_terms: Vec<String>,
    pub missing_terms: Vec<String>,
    /// 只在正文（body，含图片 alt 文本）里出现的词。
    ///
    /// 与 `missing_terms` 是两回事：这些词确实出现了，弱不是缺。
    pub weak_terms: Vec<String>,
}

/// 一段文档文本的两种看法。
///
/// **词干集合**是分词 + 词干化之后的全部词：页面上写 "timeouts"、
/// 用户查 "timeout"，靠它对上。
/// **原文**留着是为了那个粗判断：「读者在这页上能不能直接看到这个词」。
/// 两者取并集 —— 词干集合负责变形，原文负责字面。
struct Haystack {
    /// 分词 + 词干化之后的词干集合。
    stems: std::collections::HashSet<String>,
    /// 原文（小写）。
    text: String,
}

/// 检索器：持有 index、schema 与各语言的 analyzer。
pub struct Ranker {
    index: Index,
    reader: IndexReader,
    hs: LexicalSchema,
    config: LexicalConfig,
}

impl Ranker {
    pub fn new(index: Index, hs: LexicalSchema, config: LexicalConfig) -> tantivy::Result<Self> {
        let reader = index.reader()?;
        Ok(Self {
            index,
            reader,
            hs,
            config,
        })
    }

    /// 跑一条 query。
    ///
    /// `lang` 决定用哪套字段与哪个分词器 —— 必须与文档语言一致，
    /// 否则中文 query 会去英文字段里找词，永远 miss。
    pub fn search(&self, raw_query: &str, lang: &str) -> tantivy::Result<QueryResult> {
        let lang = super::config::normalize_lang(lang);
        let fields = self.hs.fields_for(&lang);
        let Some(fields) = fields else {
            // 索引里没有这个语言的字段 → 这条 query 一定全部 miss
            return Ok(QueryResult {
                parsed: ParsedQuery {
                    raw: raw_query.to_string(),
                    terms: Vec::new(),
                    required: Vec::new(),
                    phrases: Vec::new(),
                    dropped: Vec::new(),
                },
                hits: Vec::new(),
                missing_global: Vec::new(),
                weak_global: Vec::new(),
            });
        };

        // 分词器：从 index 的 TokenizerManager 取，保证与建索引时是同一个实例配置
        let mut analyzer = self
            .index
            .tokenizers()
            .get(fields.family.name())
            .expect("tokenizer 未注册，建索引时必然已注册");

        // 这条链有没有做过词干化 —— 决定报告里给用户看的是不是他自己写的那一串
        let parsed = parse_query(raw_query, &mut analyzer, fields.family.stems());

        let boost_list = [
            self.config.boosts.title,
            self.config.boosts.h1,
            self.config.boosts.h2,
            self.config.boosts.body,
        ];
        let field_list = fields.all();

        let query: Box<dyn Query> = build_query(&parsed, &field_list, &boost_list);

        let searcher = self.reader.searcher();
        let top = searcher.search(&query, &TopDocs::with_limit(self.config.top_k).order_by_score())?;

        let mut hits = Vec::new();
        let mut global_matched: Vec<String> = Vec::new();
        // 候选集里「只在正文出现过」的词（每篇文档各记一份，取并集）
        let mut global_body_only: Vec<String> = Vec::new();
        // 候选集里「在标题/小标题出现过」的词 —— 有它在就不是弱词
        let mut global_strong: Vec<String> = Vec::new();

        for (rank, (score, doc_address)) in top.into_iter().enumerate() {
            let doc: TantivyDocument = searcher.doc(doc_address)?;
            let url = super::schema::url_of(&doc, self.hs.url);

            // 逐词检查这篇文档是否命中，并区分强弱：
            // 出现在 title/小标题里是强信号，只出现在正文里是弱信号。
            let (matched, missing, weak) = self.match_terms(&parsed, fields, &doc)?;

            for t in &matched {
                if !global_matched.contains(&t.stem) {
                    global_matched.push(t.stem.clone());
                }
            }
            for t in &weak {
                if !global_body_only.contains(&t.stem) {
                    global_body_only.push(t.stem.clone());
                }
            }
            // 强词 = 命中但不在弱词里
            for t in &matched {
                if !weak.iter().any(|w| w.stem == t.stem) && !global_strong.contains(&t.stem) {
                    global_strong.push(t.stem.clone());
                }
            }

            hits.push(Hit {
                url,
                score,
                matched_terms: matched.into_iter().map(|t| t.surface).collect(),
                missing_terms: missing.into_iter().map(|t| t.surface).collect(),
                weak_terms: weak.into_iter().map(|t| t.surface).collect(),
            });
            let _ = rank;
        }

        // 候选集里都没出现的词 = 全局缺失词
        //
        // 这里比的是**词干**，报出去的是**词面** ——
        // 用户写 "timeouts"，缺了就是缺 "timeouts"，不是缺 "timeout"。
        let all_terms = all_query_terms(&parsed);
        let missing_global: Vec<String> = all_terms
            .iter()
            .filter(|t| !global_matched.contains(&t.stem))
            .map(|t| t.surface.clone())
            .collect();

        // 全局弱词：候选集里没有任何一篇文档把它放进标题/小标题。
        // 只要有一篇放了，它就不是弱词 —— 词的位置是这一批文档的性质，不是个别文档的。
        let weak_global: Vec<String> = all_terms
            .iter()
            .filter(|t| global_body_only.contains(&t.stem) && !global_strong.contains(&t.stem))
            .map(|t| t.surface.clone())
            .collect();

        Ok(QueryResult {
            parsed,
            hits,
            missing_global,
            weak_global,
        })
    }

    /// 带扩展词再查一遍（站内共现）。
    ///
    /// 扩展词是**should**：原词仍是 must。这样只命中扩展词的页面进不来 ——
    /// 扩展的作用是把候选捞上来，不是替原词做决定。
    pub fn search_expanded(
        &self,
        raw_query: &str,
        lang: &str,
        expansion: &[super::expand::Expansion],
        expansion_weight: f32,
    ) -> tantivy::Result<QueryResult> {
        let lang = super::config::normalize_lang(lang);
        let Some(fields) = self.hs.fields_for(&lang) else {
            return self.search(raw_query, &lang);
        };
        let mut analyzer = self
            .index
            .tokenizers()
            .get(fields.family.name())
            .expect("tokenizer 未注册，建索引时必然已注册");
        let parsed = parse_query(raw_query, &mut analyzer, fields.family.stems());
        let boost_list = [
            self.config.boosts.title,
            self.config.boosts.h1,
            self.config.boosts.h2,
            self.config.boosts.body,
        ];
        let field_list = fields.all();
        // 扩展词用**词干**去查 —— 索引里存的是词干
        let expansion_stems: Vec<String> = expansion.iter().map(|e| e.stem.clone()).collect();
        let query: Box<dyn Query> = build_query_with_expansion(
            &parsed,
            &field_list,
            &boost_list,
            &expansion_stems,
            expansion_weight,
        );
        let searcher = self.reader.searcher();
        let top = searcher.search(&query, &TopDocs::with_limit(self.config.top_k).order_by_score())?;

        let mut hits = Vec::new();
        let mut global_matched: Vec<String> = Vec::new();
        let mut global_body_only: Vec<String> = Vec::new();
        let mut global_strong: Vec<String> = Vec::new();
        for (rank, (score, doc_address)) in top.into_iter().enumerate() {
            let doc: TantivyDocument = searcher.doc(doc_address)?;
            let url = super::schema::url_of(&doc, self.hs.url);
            let (matched, missing, weak) = self.match_terms(&parsed, fields, &doc)?;
            for t in &matched {
                if !global_matched.contains(&t.stem) {
                    global_matched.push(t.stem.clone());
                }
            }
            for t in &weak {
                if !global_body_only.contains(&t.stem) {
                    global_body_only.push(t.stem.clone());
                }
            }
            for t in &matched {
                if !weak.iter().any(|w| w.stem == t.stem) && !global_strong.contains(&t.stem) {
                    global_strong.push(t.stem.clone());
                }
            }
            hits.push(Hit {
                url,
                score,
                matched_terms: matched.into_iter().map(|t| t.surface).collect(),
                missing_terms: missing.into_iter().map(|t| t.surface).collect(),
                weak_terms: weak.into_iter().map(|t| t.surface).collect(),
            });
            let _ = rank;
        }

        let all_terms = all_query_terms(&parsed);
        let missing_global: Vec<String> = all_terms
            .iter()
            .filter(|t| !global_matched.contains(&t.stem))
            .map(|t| t.surface.clone())
            .collect();
        let weak_global: Vec<String> = all_terms
            .iter()
            .filter(|t| global_body_only.contains(&t.stem) && !global_strong.contains(&t.stem))
            .map(|t| t.surface.clone())
            .collect();

        Ok(QueryResult {
            parsed,
            hits,
            missing_global,
            weak_global,
        })
    }

    /// 用某个语言的分词器切一段文本，返回（词干，词面）成对的列表。
    ///
    /// 为什么对外暴露：蚕食检测要比较「两篇标题的词集重合度」，
    /// 它必须与索引、查询用同一套分词 —— 否则中文标题被切成另一种粒度，
    /// 「同一批词」这件事就判错了。
    ///
    /// **词干与词面都留着**：词干拿去跟索引里的 term 对（索引里存的是词干），
    /// 词面拿去写报告（用户看见的应该是他自己写的那一串）。
    pub fn analyze(&self, text: &str, lang: &str) -> Vec<Analyzed> {
        let lang = super::config::normalize_lang(lang);
        let family = match self.hs.fields_for(&lang) {
            Some(f) => f.family,
            // 语言不在索引里 → 用默认家族；文档没有语言标记时会走到这里
            None => self.config.family_for(&lang),
        };
        let mut analyzer = self
            .index
            .tokenizers()
            .get(family.name())
            .expect("tokenizer 未注册，建索引时必然已注册");
        super::tokenizers::analyze(&mut analyzer, text, family.stems())
    }

    /// 判断一篇文档命中了哪些词、缺哪些词、哪些词只是弱命中。
    ///
    /// 直接看文档的 stored 文本里有没有这个词，而不是再跑一次检索 ——
    /// 报告里的「命中」必须与「读者在页面上看得见这个词」一致，
    /// 而 BM25 分数只说明排序，不说明字面是否出现。
    ///
    /// **比对用词干**：页面上写 "timeouts"、用户查 "timeout"，
    /// 这是同一件事，报告不能反过来叫用户去补一个他已经写了的词。
    /// 报告出去的是**词面** —— 用户自己写的那一串。
    ///
    /// 为什么还要分强弱：字段权重不同（title ×3 / h1 ×2 / h2 ×1.5 / body ×1），
    /// 「词在标题」与「词只在正文」对能不能被检索到不是一回事。
    /// 把两者拍平成「出现即命中」，报告就看不出这个差别。
    /// 但「弱」不等于「缺」—— 出现了就是出现了，status 语义不变。
    fn match_terms(
        &self,
        parsed: &ParsedQuery,
        fields: &super::schema::LangFields,
        doc: &TantivyDocument,
    ) -> tantivy::Result<(Vec<Analyzed>, Vec<Analyzed>, Vec<Analyzed>)> {
        let mut all_terms = all_query_terms(parsed);

        // 短语里的词也算 query 的词
        for phrase in &parsed.phrases {
            for t in phrase {
                if !all_terms.iter().any(|e| e.stem == t.stem) {
                    all_terms.push(t.clone());
                }
            }
        }

        let strong = self.haystack(
            fields,
            doc,
            &[TextKind::Title, TextKind::H1, TextKind::H2],
        );
        let body = self.haystack(fields, doc, &[TextKind::Body]);

        let mut matched = Vec::new();
        let mut missing = Vec::new();
        let mut weak = Vec::new();
        for t in &all_terms {
            if strong.has(&t.stem, &t.surface) {
                matched.push(t.clone());
            } else if body.has(&t.stem, &t.surface) {
                // 只在正文里：算命中，但强度弱，单独标出来
                matched.push(t.clone());
                weak.push(t.clone());
            } else {
                missing.push(t.clone());
            }
        }
        Ok((matched, missing, weak))
    }

    /// 把文档的若干文本字段收成一段「词干集合 + 原文」。
    fn haystack(
        &self,
        fields: &super::schema::LangFields,
        doc: &TantivyDocument,
        kinds: &[TextKind],
    ) -> Haystack {
        let mut analyzer = self
            .index
            .tokenizers()
            .get(fields.family.name())
            .expect("tokenizer 未注册，建索引时必然已注册");

        let mut stems = std::collections::HashSet::new();
        let mut parts = Vec::new();
        for kind in kinds {
            let field: Field = fields.get(*kind);
            if let Some(v) = doc.get_first(field) {
                if let Some(s) = v.as_str() {
                    parts.push(s.to_ascii_lowercase());
                    // 词干集合：与索引里存的是同一套切法（同一套分词器 + 同一套词干化），
                    // 所以「这个词在不在」这件事与检索结果是一致的。
                    for w in super::tokenizers::analyze(&mut analyzer, s, fields.family.stems()) {
                        stems.insert(w.stem);
                    }
                }
            }
        }
        Haystack {
            stems,
            text: parts.join(" "),
        }
    }
}

impl Haystack {
    /// 这个词在这段文本里出现过吗？
    ///
    /// 两条路取并集：
    /// - **词干在集合里**：页面上写 "timeouts"、用户查 "timeout"，算出现过。
    /// - **原文里有这个词面**：字面上就写着。
    ///
    /// 为什么两条都要：词干那一条管变形（"retry" 与 "retries"），
    /// 原文那一条管**切词粒度对不上的情况** ——
    /// 中文「数据库」被切成「数据」「库」时，按词查不到，按原文查得到。
    fn has(&self, stem: &str, surface: &str) -> bool {
        self.stems.contains(stem) || self.text.contains(surface)
    }
}

/// 收集 query 里所有参与判定的词（普通词 + 强制词 + 短语里的词）。
///
/// 短语里的词也要算：否则一条纯短语 query 缺失时，报告里会显示
/// 「无缺失词」却 top10 为空 —— 自相矛盾，读者会以为是自己看错了。
fn all_query_terms(parsed: &ParsedQuery) -> Vec<Analyzed> {
    let mut out: Vec<Analyzed> = Vec::new();
    for t in parsed
        .terms
        .iter()
        .chain(parsed.required.iter())
        .chain(parsed.phrases.iter().flatten())
    {
        if !out.iter().any(|e| e.stem == t.stem) {
            out.push(t.clone());
        }
    }
    out
}
