//! Configuration file handling (`aeolint.config.json` / `aeolint.config.toml`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::finding::{Preset, Severity};

/// A user configuration file, all fields optional.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Optional JSON-schema reference, kept for editor tooling.
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// Rule families to run: `seo`, `aeo`, `geo`.
    pub rules: RuleConfig,
    /// Per-rule overrides.
    #[serde(default)]
    pub overrides: BTreeMap<String, RuleOverride>,
    /// Paths (relative to the audited root) that should be skipped.
    #[serde(default)]
    pub ignore: Vec<String>,
    /// Minimum acceptable score before `aeolint check` exits non-zero.
    pub fail_under: Option<u8>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RuleConfig {
    /// Turn an entire rule family on or off.
    pub seo: Option<bool>,
    /// Turn an entire rule family on or off.
    pub aeo: Option<bool>,
    /// Turn an entire rule family on or off (alias of `aeo`).
    pub geo: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RuleOverride {
    /// Set to `false` to disable a single rule.
    pub enabled: Option<bool>,
    /// Override the severity of a single rule.
    pub severity: Option<String>,
}

impl Config {
    /// Locate a config file: explicit path, or `aeolint.config.json` / `aeolint.config.toml`
    /// walking up from `start`.
    pub fn discover(explicit: Option<&Path>, start: &Path) -> anyhow::Result<Option<(PathBuf, Config)>> {
        if let Some(path) = explicit {
            let cfg = Config::load(path)?;
            return Ok(Some((path.to_path_buf(), cfg)));
        }
        let mut dir = Some(start);
        while let Some(d) = dir {
            for name in ["aeolint.config.json", "aeolint.config.toml"] {
                let candidate = d.join(name);
                if candidate.is_file() {
                    let cfg = Config::load(&candidate)?;
                    return Ok(Some((candidate, cfg)));
                }
            }
            dir = d.parent();
        }
        Ok(None)
    }

    /// Load a config file, dispatching on extension.
    pub fn load(path: &Path) -> anyhow::Result<Config> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("cannot read config {}: {e}", path.display()))?;
        match path.extension().and_then(|e| e.to_str()) {
            Some("toml") => Ok(toml::from_str(&raw)
                .map_err(|e| anyhow::anyhow!("invalid TOML in {}: {e}", path.display()))?),
            _ => Ok(serde_json::from_str(&raw)
                .map_err(|e| anyhow::anyhow!("invalid JSON in {}: {e}", path.display()))?),
        }
    }

    /// Whether a rule family is enabled, taking the config into account.
    pub fn family_enabled(&self, family: &str, preset: Preset) -> bool {
        let configured = match family {
            "seo" => self.rules.seo,
            "aeo" => self.rules.aeo.or(self.rules.geo),
            _ => None,
        };
        match configured {
            Some(v) => v && preset.includes_family(family),
            None => preset.includes_family(family),
        }
    }

    /// Whether a specific rule is enabled, taking overrides into account.
    pub fn rule_enabled(&self, rule_id: &str) -> bool {
        self.overrides
            .get(rule_id)
            .and_then(|o| o.enabled)
            .unwrap_or(true)
    }

    /// Apply a configured severity override, if any.
    pub fn severity_override(&self, rule_id: &str) -> Option<Severity> {
        self.overrides
            .get(rule_id)?
            .severity
            .as_deref()
            .and_then(|s| match s.to_ascii_lowercase().as_str() {
                "error" => Some(Severity::Error),
                "warning" => Some(Severity::Warning),
                "info" => Some(Severity::Info),
                _ => None,
            })
    }
}
