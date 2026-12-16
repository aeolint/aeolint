//! AEOLint CLI.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

use aeolint::config::Config;
use aeolint::finding::Preset;
use aeolint::site::Target;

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
        /// Path to aeolint.config.json / aeolint.config.toml.
        #[arg(long)]
        config: Option<PathBuf>,
        /// Exit with code 1 when the score drops below this value.
        #[arg(long)]
        fail_under: Option<u8>,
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
        Command::Check { target, preset, json, markdown, config, fail_under } => {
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

            let report = aeolint::audit(target_enum, preset, &cfg)?;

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
                    aeolint::report::render_markdown(&report, aeolint::rules::rules_for_preset(preset))
                );
            } else {
                print!("{}", aeolint::report::render_terminal(&report));
            }

            // Exit code: non-zero when there are errors, or the score is below
            // the configured / requested threshold.
            let threshold = fail_under.or(cfg.fail_under);
            if report.summary.errors > 0 {
                std::process::exit(1);
            }
            if let Some(min) = threshold {
                if report.score < min {
                    std::process::exit(1);
                }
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
