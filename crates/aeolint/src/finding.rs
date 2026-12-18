//! The unified finding type produced by every rule.

use serde::Serialize;

/// Severity of a rule violation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// A violation that clearly breaks search / answer-engine visibility.
    Error,
    /// A violation that degrades performance but is not fatal.
    Warning,
    /// An advisory note or best-practice suggestion.
    Info,
}

impl Severity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
        }
    }
}

/// A single rule violation found on the audited page.
#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    /// Stable rule identifier, e.g. `seo/title-length`.
    ///
    /// 线上叫 `rule` —— 与 TypeScript 引擎一致。两个 CLI 的 `--json`
    /// 输出必须是同一个形状，接 JSON 的脚本才不用写两套适配。
    #[serde(rename = "rule")]
    pub rule_id: String,
    /// Human readable rule family, e.g. `seo` or `aeo`.
    #[serde(rename = "family")]
    pub rule_family: String,
    /// Severity of this violation.
    pub severity: Severity,
    /// Short description of what is wrong.
    pub message: String,
    /// How to fix it.
    #[serde(rename = "fix")]
    pub suggestion: String,
    /// Optional code snippet illustrating the fix.
    ///
    /// 没有就**不出现**，不是 `null` —— 与 TypeScript 引擎一致
    /// （那边是可选字段，缺了就省掉）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<String>,
    /// Optional pointer to where the problem lives (CSS selector, URL, ...).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
}

impl Finding {
    pub fn new(
        rule_id: impl Into<String>,
        rule_family: impl Into<String>,
        severity: Severity,
        message: impl Into<String>,
        suggestion: impl Into<String>,
    ) -> Self {
        Self {
            rule_id: rule_id.into(),
            rule_family: rule_family.into(),
            severity,
            message: message.into(),
            suggestion: suggestion.into(),
            example: None,
            location: None,
        }
    }

    pub fn with_example(mut self, example: impl Into<String>) -> Self {
        self.example = Some(example.into());
        self
    }

    pub fn with_location(mut self, location: impl Into<String>) -> Self {
        self.location = Some(location.into());
        self
    }
}

/// Which rule families a preset enables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// SEO rules plus the AEO/GEO increment.
    Recommended,
    /// Technical SEO only.
    Seo,
    /// AEO / GEO increment only (also selected by `--preset geo`).
    Aeo,
}

impl Preset {
    /// Parse a preset name.
    ///
    /// Deliberately not called `from_str`: this is not the
    /// `std::str::FromStr` trait, and implementing that trait would pull
    /// the `FromStr` bound into every call site for no gain.
    pub fn parse(s: &str) -> anyhow::Result<Self> {
        match s.to_ascii_lowercase().as_str() {
            "recommended" => Ok(Preset::Recommended),
            "seo" => Ok(Preset::Seo),
            "aeo" | "geo" => Ok(Preset::Aeo),
            other => anyhow::bail!("unknown preset `{other}` (expected: recommended, seo, aeo, geo)"),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Preset::Recommended => "recommended",
            Preset::Seo => "seo",
            Preset::Aeo => "aeo",
        }
    }

    /// Whether the given rule family is enabled under this preset.
    pub fn includes_family(&self, family: &str) -> bool {
        match self {
            Preset::Recommended => true,
            Preset::Seo => family == "seo",
            Preset::Aeo => family == "aeo",
        }
    }
}
