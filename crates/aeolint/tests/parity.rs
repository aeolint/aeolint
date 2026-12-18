//! 两套 SDK 的对账测试。
//!
//! 语料只有一份：`aeolint/sdk/fixtures/corpus.json`。TypeScript 引擎也读同一个
//! 文件。两边对同一个用例跑出**同样的规则 id 集合**，就说明没有漂移。
//!
//! 用例如果带了 `severities`，两边还要跑出**同样的严重级别** —— 规则 id 相同
//! 但级别不同（比如一边把 llms.txt 缺失降成了 info，另一边还留在 warning），
//! 也是漂移。
//!
//! 为什么要有这个：我们有两套引擎（Rust CLI 与 TypeScript SDK）。两套实现
//! 是有意的选择（nameprice 也是 TS 站 + Go CLI 并排），但代价是规则可能各走
//! 各的。这个测试就是那份代价的对冲 —— 规则 id、命中与否、级别，两边必须一致。
//!
//! 语料不在本仓，跑这个测试需要把兄弟仓 `aeolint/sdk` 一起克隆在同级目录下
//! （`x repo` 的默认布局就是这样）。找不到语料就跳过，不让 CI 因为布局而红。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

use aeolint::rules;
use aeolint::site::{Page, Resources, Site, Target};
use aeolint::{AuditOptions, Config, Preset};

/// 语料路径：crates/aeolint → aeolint → aeolint/ → aeolint/sdk/fixtures/
fn corpus_path() -> Option<PathBuf> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../sdk/fixtures/corpus.json");
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

#[derive(serde::Deserialize)]
struct Corpus {
    cases: Vec<Case>,
}

#[derive(serde::Deserialize)]
struct Case {
    id: String,
    html: String,
    #[serde(default)]
    robots: Option<String>,
    #[serde(default)]
    sitemap: Option<String>,
    #[serde(default)]
    llms: Option<String>,
    /// The body of llms-full.txt, if the site has one.
    #[serde(default, rename = "llmsFull")]
    llms_full: Option<String>,
    /// The question the page is supposed to answer.
    #[serde(default)]
    query: Option<String>,
    /// The HTTP status of each llms.txt link, keyed by URL.
    #[serde(default, rename = "linkStatus")]
    link_status: Option<BTreeMap<String, u16>>,
    /// The HTTP status of the page response. Defaults to 200.
    #[serde(default = "default_status")]
    status: u16,
    /// The response headers, with lowercase keys.
    #[serde(default)]
    headers: BTreeMap<String, String>,
    /// The crawled site, when the case exercises the site-level rules.
    /// Same shape the crawl writes to `site.json`.
    #[serde(default)]
    site: Option<aeolint::site_map::SiteMap>,
    #[serde(default)]
    expect: Vec<String>,
    /// The expected severity per rule id. When present, the severities are
    /// compared too.
    #[serde(default)]
    severities: BTreeMap<String, String>,
    /// The expected report, when the case carries one.
    ///
    /// 规则 id 对上、级别对上、消息对上 —— **报告的形状还没对账过**。
    /// 这一项把两套引擎的 `--json` 输出逐字比一遍：字段名、字段顺序、值。
    /// 版本号不在里面 —— 两边各自报自己的版本，不该被这件事绑住。
    #[serde(default, rename = "expectReport")]
    expect_report: Option<serde_json::Value>,
    /// The expected message per rule id, when the case carries one.
    ///
    /// 规则 id 对上、级别对上，消息还是可能不同 ——
    /// 而消息是用户看到的那句话。两套引擎说的不是同一句话，报告就自相矛盾。
    #[serde(default)]
    messages: BTreeMap<String, String>,
}

fn default_status() -> u16 {
    200
}

#[test]
fn rust_engine_matches_the_shared_corpus() {
    let Some(path) = corpus_path() else {
        eprintln!(
            "跳过：找不到兄弟仓 aeolint/sdk 的 fixture 语料 —— \
             用 x repo 把 aeolint/sdk 克隆到同级目录再跑这个测试"
        );
        return;
    };

    let raw = std::fs::read_to_string(&path).expect("读语料");
    let corpus: Corpus = serde_json::from_str(&raw).expect("解析语料");
    assert!(!corpus.cases.is_empty(), "语料是空的 —— 语料坏了，不是规则坏了");

    let mut failures = Vec::new();
    for case in &corpus.cases {
        let site = Site {
            target: Target::Url("https://example.com/".into()),
            page: Page {
                url: "https://example.com/".into(),
                html: case.html.clone(),
                status: case.status,
                headers: case.headers.clone().into_iter().collect(),
            },
            resources: Resources {
                robots_txt: case.robots.clone(),
                sitemap_xml: case.sitemap.clone(),
                llms_txt: case.llms.clone(),
                llms_full_txt: case.llms_full.clone(),
            },
            root: None,
        };

        // The two optional inputs the engine cannot work out on its own.
        // The corpus carries them so that both engines get the same ones.
        let opts = AuditOptions {
            query: case.query.clone(),
            link_status: case
                .link_status
                .as_ref()
                .map(|m| m.iter().map(|(k, v)| (k.clone(), *v)).collect::<HashMap<String, u16>>()),
        };

        let mut findings = rules::run_all(&site, Preset::Recommended, &Config::default(), &opts);
        // 站点级规则：语料给了整站输入才跑
        if let Some(site_map) = &case.site {
            findings.extend(rules::run_site(site_map, Preset::Recommended, &Config::default()));
        }
        let got: BTreeSet<String> = findings.iter().map(|f| f.rule_id.clone()).collect();
        let want: BTreeSet<String> = case.expect.iter().cloned().collect();

        if got != want {
            let extra: Vec<_> = got.difference(&want).collect();
            let missing: Vec<_> = want.difference(&got).collect();
            failures.push(format!("{}\n    多出: {extra:?}\n    缺少: {missing:?}", case.id));
            continue;
        }

        // 消息对账：语料给了期望消息，就必须逐字一致。
        for (rule_id, expected) in &case.messages {
            let Some(f) = findings.iter().find(|f| &f.rule_id == rule_id) else {
                failures.push(format!("{}\n    {rule_id} 没有命中，消息无从比对", case.id));
                continue;
            };
            if f.message != *expected {
                failures.push(format!(
                    "{}\n    {rule_id} 消息不一致：\n      Rust: {}\n      语料: {}",
                    case.id, f.message, expected
                ));
            }
        }

        // 报告对账：两个 CLI 的 `--json` 输出必须是同一个形状。
        //
        // 走 audit_site 而不是 run_all —— 要比的是**报告**，不只是命中集合。
        if let Some(expected) = &case.expect_report {
            let report = aeolint::audit_site(&site, Preset::Recommended, &Config::default(), &opts)
                .expect("审计能跑完");
            let mut got = serde_json::to_value(&report).expect("报告能序列化");
            if let Some(obj) = got.as_object_mut() {
                obj.remove("version");
            }
            if &got != expected {
                failures.push(format!(
                    "{}\n    报告形状/内容不一致：\n      Rust: {got}\n      语料: {expected}",
                    case.id
                ));
            }
        }

        // 级别对账：语料给了期望级别，就必须一致。
        for (rule_id, expected) in &case.severities {
            let Some(f) = findings.iter().find(|f| &f.rule_id == rule_id) else {
                failures.push(format!("{}\n    {rule_id} 没有命中，级别无从比对", case.id));
                continue;
            };
            if f.severity.as_str() != expected {
                failures.push(format!(
                    "{}\n    {rule_id} 级别不一致：Rust 是 {}，语料期望 {expected}",
                    case.id,
                    f.severity.as_str()
                ));
            }
        }
    }

    assert!(
        failures.is_empty(),
        "与 TypeScript 引擎对不上 —— 两套规则漂了 {} 条:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn every_rule_in_the_corpus_is_covered() {
    let Some(path) = corpus_path() else { return };

    let raw = std::fs::read_to_string(&path).expect("读语料");
    let corpus: Corpus = serde_json::from_str(&raw).expect("解析语料");

    // 语料里出现过的规则 id
    let covered: BTreeSet<String> = corpus
        .cases
        .iter()
        .flat_map(|c| c.expect.iter().cloned())
        .collect();

    // 引擎里存在的规则 id —— 从源码里挑出来：Finding 里的 rule_id 是字面量
    let src = include_str!("../src/rules/seo.rs").to_string() + include_str!("../src/rules/aeo.rs");
    let mut declared = BTreeSet::new();
    for line in src.lines() {
        // 形如  "seo/title-length",  的字面量
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix('"') {
            if let Some(end) = rest.find('"') {
                let id = &rest[..end];
                if id.starts_with("seo/") || id.starts_with("aeo/") {
                    declared.insert(id.to_string());
                }
            }
        }
    }

    let uncovered: Vec<_> = declared.difference(&covered).collect();
    assert!(
        uncovered.is_empty(),
        "这些规则没有语料覆盖（对账就管不到它们）: {uncovered:?}"
    );
}
