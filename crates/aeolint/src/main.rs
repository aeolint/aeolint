//! AEOLint CLI.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

use aeolint::config::Config;
use aeolint::finding::Preset;
use aeolint::site::Target;
use aeolint::AuditOptions;

#[derive(Debug, Parser)]
#[command(
    name = "aeolint",
    version,
    about = "AEOLint — The all-in-one linter for SEO, AEO, and GEO. Audit your website for Google, ChatGPT, and Perplexity.",
    long_about = None,
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Audit a URL or a local static build directory.
    Check {
        /// The URL or directory to audit.
        target: String,
        /// Which rule set to run: recommended, seo, aeo (alias: geo).
        #[arg(long, default_value = "recommended")]
        preset: String,
        /// Emit a machine-readable JSON report.
        #[arg(long)]
        json: bool,
        /// Emit a Markdown report brief, written for an agent to act on.
        ///
        /// The brief can be pasted straight into another agent session:
        /// every finding carries its fix, its location and an example.
        /// Cannot be combined with --json.
        #[arg(long, conflicts_with = "json")]
        markdown: bool,
        /// Print a share link with the report in it.
        ///
        /// The report is compressed into the URL itself — no server, no
        /// expiry, the same link on every machine. A real report makes a
        /// link of roughly 1 KB; past 3000 characters the CLI says so and
        /// points at the web app, which stores a snapshot instead.
        #[arg(long)]
        share: bool,
        /// Path to aeolint.config.json / aeolint.config.toml.
        #[arg(long)]
        config: Option<PathBuf>,
        /// Exit with code 1 when the score drops below this value.
        #[arg(long)]
        fail_under: Option<u8>,
        /// The question this page is supposed to answer.
        ///
        /// With it, the engine checks whether the page covers the question.
        #[arg(long)]
        query: Option<String>,
        /// Check that the links in /llms.txt actually open.
        ///
        /// Off by default: checking links means going out to the network,
        /// which is not something a linter should do on its own.
        #[arg(long)]
        check_links: bool,
        /// A JSON file mapping each llms.txt link to the HTTP status it
        /// returned, e.g. `{"https://example.com/a": 200}`.
        ///
        /// The engine never fetches anything — the caller does, and hands
        /// the outcome in. A link that is not in the file counts as
        /// "not checked", not as "broken".
        #[arg(long)]
        link_status: Option<PathBuf>,
    },
    /// Crawl a site and audit it as a whole: the link graph, the sitemap,
    /// and the site-level consistency rules.
    Scan {
        /// The site URL to crawl.
        target: String,
        /// Which rule set to run: recommended, seo, aoe (alias: geo).
        ///
        /// The site-level rules only run under `recommended` — they need the
        /// whole site, and they belong to neither the seo nor the aeo family.
        #[arg(long, default_value = "recommended")]
        preset: String,
        /// Emit a machine-readable JSON report.
        #[arg(long)]
        json: bool,
        /// Emit a Markdown report brief, written for an agent to act on.
        #[arg(long, conflicts_with = "json")]
        markdown: bool,
        /// How many pages to crawl at most.
        #[arg(long, default_value_t = 50)]
        max_pages: usize,
        /// How many pages to fetch at the same time.
        #[arg(long, default_value_t = 5)]
        concurrency: usize,
        /// How many levels to follow from the home page.
        #[arg(long, default_value_t = 3)]
        max_depth: usize,
        /// Write the crawled site map to this file (site.json).
        #[arg(long)]
        save_site: Option<PathBuf>,
        /// The questions to check coverage against. Repeatable.
        ///
        /// 给了 query，词面层就上场：在抓下来的页面上建一份 BM25 索引，
        /// 跑这些 query，说清谁被检索到、命中了哪些词、缺哪些词，
        /// 再据此判覆盖面（有没有一篇全覆盖、有没有多篇在抢）。
        ///
        /// 这一层只在原生 CLI 里 —— 索引要词典与 mmap，进不了 wasm。
        #[arg(long = "query")]
        query: Vec<String>,
        /// Where to keep the lexical index.
        ///
        /// 给了就把索引留在那儿，下一次可以接着用（索引谁触发谁建，
        /// 建一次落盘共享）；不给就用临时目录，跑完删掉。
        #[arg(long)]
        index_dir: Option<PathBuf>,
        /// Path to aeolint.config.json / aeolint.config.toml.
        #[arg(long)]
        config: Option<PathBuf>,
        /// Exit with code 1 when the score drops below this value.
        #[arg(long)]
        fail_under: Option<u8>,
    },
    /// Download the dictionaries the lexical layer needs.
    ///
    /// 词典是唯一要按语言付钱的东西（中文 28.8 MB、日文 45.3 MB、韩文 81.6 MB），
    /// 所以「装哪几种」是一个显式的决定 —— 不是编译期顺手带上的。
    ///
    /// 装到缓存目录（$XDG_CACHE_HOME/aeolint/dictionaries/<lang>/），
    /// 运行时从那儿 mmap；要自包含的二进制，用 `--features embed-cjk` 编。
    #[cfg(feature = "lexical")]
    Download {
        /// Download every language we know.
        #[arg(long, short = 'a', conflicts_with_all = ["zh", "ja", "ko"])]
        all: bool,
        /// Chinese (jieba).
        #[arg(long)]
        zh: bool,
        /// Japanese (ipadic).
        #[arg(long)]
        ja: bool,
        /// Korean (ko-dic).
        #[arg(long)]
        ko: bool,
    },
    /// Write a starter aeolint.config.json into the current directory.
    Init {
        /// Overwrite an existing config file.
        #[arg(long)]
        force: bool,
    },
}

/// The starter configuration written by `aeolint init`.
const STARTER_CONFIG: &str = r#"{
  "$schema": "https://aeolint.dev/schema/aeolint.config.json",
  "rules": {
    "seo": true,
    "aeo": true
  },
  "overrides": {
    "seo/img-alt-missing": {
      "severity": "warning"
    }
  },
  "ignore": [
    "node_modules/**",
    "dist/vendor/**"
  ],
  "fail_under": 70
}
"#;

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Command::Check {
            target,
            preset,
            json,
            markdown,
            share,
            config,
            fail_under,
            query,
            check_links,
            link_status,
        } => {
            let preset = Preset::parse(&preset)?;

            // Determine where to search for a config file.
            let search_start = match &target {
                t if t.starts_with("http://") || t.starts_with("https://") => {
                    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
                }
                t => PathBuf::from(t),
            };
            let (config_path, cfg) = match Config::discover(config.as_deref(), &search_start)? {
                Some((p, c)) => (Some(p), c),
                None => (None, Config::default()),
            };

            let target_enum = if target.starts_with("http://") || target.starts_with("https://") {
                Target::Url(target.clone())
            } else {
                let path = PathBuf::from(&target);
                if !path.exists() {
                    anyhow::bail!("`{target}` does not exist (not a URL and not a path)");
                }
                Target::Path(path)
            };

            // The site is loaded here rather than inside the audit, so the
            // llms.txt links can be checked before the rules run.
            let site = aeolint::Site::load(target_enum)?;

            // The engine does no network I/O: whatever the caller checked
            // comes in as an input.
            let opts = AuditOptions {
                query,
                link_status: link_statuses(&site, check_links, link_status.as_deref())?,
            };

            let report = aeolint::audit_site(&site, preset, &cfg, &opts)?;

            if let Some(p) = &config_path {
                eprintln!("config: {}", p.display());
            }

            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report)
                        .map_err(|e| anyhow::anyhow!("cannot serialize report: {e}"))?
                );
            } else if markdown {
                print!(
                    "{}",
                    aeolint::report::render_markdown(&report)
                );
            } else {
                print!("{}", aeolint::report::render_terminal(&report));
            }

            // The share link goes after the report, so `--markdown --share`
            // reads as "the brief, then the link to it".
            if share {
                print_share_link(&report, preset);
            }

            // Exit code: non-zero when there are errors, or the score is below
            // the configured / requested threshold.
            let threshold = fail_under.or(cfg.fail_under);
            if report.counts.error > 0 {
                std::process::exit(1);
            }
            if let Some(min) = threshold {
                if report.score < min {
                    std::process::exit(1);
                }
            }
        }
        Command::Scan {
            target,
            preset,
            json,
            markdown,
            max_pages,
            concurrency,
            max_depth,
            save_site,
            query,
            #[cfg(not(feature = "lexical"))]
            index_dir: _,
            #[cfg(feature = "lexical")]
            index_dir,
            config,
            fail_under,
        } => {
            let preset = Preset::parse(&preset)?;
            if !target.starts_with("http://") && !target.starts_with("https://") {
                anyhow::bail!(
                    "`{target}` is not a URL — `scan` crawls a site; use `check` for a local build"
                );
            }

            let search_start = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let (config_path, cfg) = match Config::discover(config.as_deref(), &search_start)? {
                Some((p, c)) => (Some(p), c),
                None => (None, Config::default()),
            };

            let crawl = aeolint::crawl::crawl(
                &target,
                &aeolint::crawl::CrawlOptions {
                    max_pages,
                    concurrency,
                    max_depth,
                },
            )?;

            if let Some(path) = &save_site {
                let json = serde_json::to_string_pretty(&crawl.map)
                    .map_err(|e| anyhow::anyhow!("cannot serialize the site map: {e}"))?;
                std::fs::write(path, json)
                    .map_err(|e| anyhow::anyhow!("cannot write {}: {e}", path.display()))?;
                eprintln!("site map: {}", path.display());
            }

            let report = if query.is_empty() {
                aeolint::audit_crawl(&crawl, preset, &cfg, &AuditOptions::default())?
            } else {
                // 这一层要索引，索引要词典与 mmap —— 没有编词典的构建里没有它。
                #[cfg(not(feature = "lexical"))]
                {
                    anyhow::bail!(
                        "this build has no lexical layer — rebuild with the `lexical` feature \
                         (it is on by default; the wasm build turns it off)"
                    );
                }
                // 索引目录：给了就留着（落盘共享），不给就用临时目录。
                #[cfg(feature = "lexical")]
                {
                    let temp_dir = index_dir.is_none();
                    let dir = index_dir.clone().unwrap_or_else(|| {
                        std::env::temp_dir().join(format!("aeolint-index-{}", std::process::id()))
                    });
                    let report = aeolint::audit_crawl_with_queries(
                        &crawl,
                        &query,
                        preset,
                        &cfg,
                        &AuditOptions::default(),
                        &dir,
                    )?;
                    if temp_dir {
                        let _ = std::fs::remove_dir_all(&dir);
                    }
                    report
                }
            };

            if let Some(p) = &config_path {
                eprintln!("config: {}", p.display());
            }

            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report)
                        .map_err(|e| anyhow::anyhow!("cannot serialize report: {e}"))?
                );
            } else if markdown {
                print!(
                    "{}",
                    aeolint::report::render_markdown(&report)
                );
            } else {
                print!("{}", aeolint::report::render_terminal(&report));
            }

            let threshold = fail_under.or(cfg.fail_under);
            if report.counts.error > 0 {
                std::process::exit(1);
            }
            if let Some(min) = threshold {
                if report.score < min {
                    std::process::exit(1);
                }
            }
        }
        #[cfg(feature = "lexical")]
        Command::Download { all, zh, ja, ko } => {
            use aeolint::lexical::store::{self, Lang};

            let mut langs: Vec<&Lang> = Vec::new();
            if all {
                langs.extend(store::DOWNLOADABLE);
            }
            if zh {
                langs.push(&store::ZH);
            }
            if ja {
                langs.push(&store::JA);
            }
            if ko {
                langs.push(&store::KO);
            }
            if langs.is_empty() {
                anyhow::bail!("要下哪几种？`--all`，或者 `--zh --ja --ko`");
            }
            for lang in langs {
                let dir = store::dir_for(lang);
                if store::is_complete(&dir) {
                    println!("{}: 已经有了（{}）", lang.code, dir.display());
                    continue;
                }
                println!("{}: 下载中 —— {}", lang.code, lang.url);
                let installed = aeolint::lexical::download::install(lang)?;
                println!("{}: 装好了（{}）", lang.code, installed.display());
            }
        }
        Command::Init { force } => {
            let path = PathBuf::from("aeolint.config.json");
            if path.exists() && !force {
                anyhow::bail!(
                    "{} already exists (use --force to overwrite)",
                    path.display()
                );
            }
            std::fs::write(&path, STARTER_CONFIG)
                .map_err(|e| anyhow::anyhow!("cannot write {}: {e}", path.display()))?;
            println!("Wrote {}", path.display());
            println!("Edit it to tune rule severities, then run `aeolint check <url-or-path>`.");
        }
    }

    Ok(())
}

/// The status of every link in the site's llms.txt.
///
/// Two ways in, and they combine:
///
/// - `--check-links` makes the CLI go out and fetch each link itself;
/// - `--link-status <file>` hands in a JSON map the caller already built.
///
/// `None` when neither was given, and also when there is no llms.txt to
/// check — a file that was never fetched has no links, and reporting every
/// link as dead would be a lie. The rule that reads the map stays quiet in
/// both cases.
fn link_statuses(
    site: &aeolint::Site,
    check_links: bool,
    status_file: Option<&std::path::Path>,
) -> anyhow::Result<Option<std::collections::HashMap<String, u16>>> {
    let mut statuses: Option<std::collections::HashMap<String, u16>> = None;

    if let Some(path) = status_file {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("cannot read {}: {e}", path.display()))?;
        let map: std::collections::HashMap<String, u16> =
            serde_json::from_str(&raw).map_err(|e| {
                anyhow::anyhow!("invalid link status map in {}: {e}", path.display())
            })?;
        statuses = Some(map);
    }

    if check_links {
        let Some(llms) = site.resources.llms_txt.as_deref() else {
            return Ok(statuses);
        };
        if !site.resources.has_llms_content() {
            return Ok(statuses);
        }
        let fetched = aeolint::links::check_llms_links(llms);
        let map = statuses.get_or_insert_with(std::collections::HashMap::new);
        for (url, status) in fetched {
            map.insert(url, status);
        }
    }

    Ok(statuses)
}

/// Print the share link for a report.
///
/// The link carries the report itself, so there is nothing to store and
/// nothing to expire. But a link has to survive being pasted into a chat
/// client or an issue tracker, and very long ones get mangled — so past
/// `MAX_LINK_LENGTH` we say so and point at the web app, which stores a
/// snapshot and hands back a short link (30 days).
fn print_share_link(report: &aeolint::JsonReport, preset: aeolint::Preset) {
    use aeolint::share::{build_share_link, MAX_LINK_LENGTH};

    let rules_total = aeolint::rules::rules_for_preset(preset);
    let link = match build_share_link(report, rules_total, rules_total) {
        Ok(link) => link,
        Err(e) => {
            eprintln!("cannot build the share link: {e}");
            return;
        }
    };

    if link.length > MAX_LINK_LENGTH {
        println!(
            "\nShare link: too long ({} characters, the limit is {MAX_LINK_LENGTH}).",
            link.length
        );
        println!("Run the audit on the web app to get a short link instead:");
        println!(
            "  https://www.x-cmd.com/aeolint/?url={}",
            url_encode(&report.target)
        );
        return;
    }

    println!("\nShare link ({} characters):", link.length);
    println!("{}", link.url);
}

/// Percent-encode a URL for a query string.
///
/// Only the characters that actually matter are escaped — the target is a
/// URL, so its own `:` and `/` are fine and stay readable.
fn url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b':' | b'/' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
