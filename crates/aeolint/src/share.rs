//! The share link: a datalink whose payload is the report itself.
//!
//! The link looks like this:
//!
//! ```text
//! https://www.x-cmd.com/aeolint/report/?r=<payload>
//! ```
//!
//! and `<payload>` is the report, compressed and base64url-encoded. There is
//! no server-side storage, no snapshot, no expiry: the URL *is* the data.
//!
//! That is the datalink idea — a URL that names a document rather than
//! pointing at a program. Open it anywhere and you get the same report;
//! feed it to an agent and it gets the report without an API call.
//!
//! The encoding, fixed so the Rust CLI and the TypeScript one agree byte for
//! byte:
//!
//! ```text
//! report JSON → deflate-raw → base64url → ?r=
//! ```
//!
//! The JSON is **compact** (no whitespace) and its **key order is fixed** by
//! the payload struct below — not by whatever the report struct happens to
//! look like. The TypeScript CLI builds the same JSON with the same key
//! order, and each repo's test pins the encoded bytes of a shared fixture.
//!
//! The compression is our own deterministic DEFLATE encoder (see
//! [`crate::deflate`]) rather than the platform's: zlib's output changed
//! between versions, so "compress it the usual way" is not a stable
//! contract. A share link has to be the same string everywhere.
//!
//! The browser reads it back with the native
//! `DecompressionStream('deflate-raw')` — the payload is a plain raw-DEFLATE
//! stream, so nothing special is needed on that side.

use serde::Serialize;

use crate::deflate::deflate_raw;
use crate::report::JsonReport;

/// Where the report page lives.
pub const SHARE_BASE_URL: &str = "https://www.x-cmd.com/aeolint/report/";

/// The longest share link we will print.
///
/// Long links get mangled by chat clients, mail clients and issue trackers.
/// Past this length the report goes to the web app instead, which stores a
/// snapshot and hands back a short link (30-day expiry).
pub const MAX_LINK_LENGTH: usize = 3000;

/// The share payload — the report, minus everything that does not belong in
/// a link.
///
/// Only the findings travel: no HTML body, no response headers, no version.
/// A link is public, so it carries the conclusions and nothing else.
///
/// The field order here **is** the format. The TypeScript CLI builds the
/// same order; the two must not drift.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharePayload {
    /// The audited URL or path.
    pub target: String,
    /// Overall score, 0-100.
    pub score: u8,
    /// Letter grade.
    pub grade: String,
    /// Counts by severity.
    pub counts: ShareCounts,
    /// All findings.
    pub findings: Vec<ShareFinding>,
    /// How many rules the preset ran in total.
    pub rules_total: usize,
    /// How many rules were actually checked.
    pub rules_checked: usize,
    /// The preset that was applied.
    pub preset: String,
}

/// Counts by severity.
#[derive(Debug, Clone, Serialize)]
pub struct ShareCounts {
    pub error: usize,
    pub warning: usize,
    pub info: usize,
}

/// One finding, as it travels in a link.
#[derive(Debug, Clone, Serialize)]
pub struct ShareFinding {
    /// Stable rule identifier, e.g. `seo/title-length`.
    pub rule_id: String,
    /// Human readable rule family, e.g. `seo` or `aeo`.
    pub rule_family: String,
    /// Severity of this violation.
    pub severity: String,
    /// Short description of what is wrong.
    pub message: String,
    /// How to fix it.
    pub suggestion: String,
    /// Optional code snippet illustrating the fix.
    pub example: Option<String>,
    /// Optional pointer to where the problem lives.
    pub location: Option<String>,
}

/// Build the share payload from a report.
///
/// `rules_total` and `rules_checked` say how much of the rule set ran, so a
/// reader can tell "no findings" from "the rule never ran".
pub fn build_share_payload(
    report: &JsonReport,
    rules_total: usize,
    rules_checked: usize,
) -> SharePayload {
    SharePayload {
        target: report.target.clone(),
        score: report.score,
        grade: report.grade.to_string(),
        counts: ShareCounts {
            error: report.summary.errors,
            warning: report.summary.warnings,
            info: report.summary.infos,
        },
        findings: report
            .findings
            .iter()
            .map(|f| ShareFinding {
                rule_id: f.rule_id.clone(),
                rule_family: f.rule_family.clone(),
                severity: f.severity.as_str().to_string(),
                message: f.message.clone(),
                suggestion: f.suggestion.clone(),
                example: f.example.clone(),
                location: f.location.clone(),
            })
            .collect(),
        rules_total,
        rules_checked,
        preset: report.preset.clone(),
    }
}

/// The payload as the exact JSON string that gets compressed.
///
/// Compact, and with the key order the format fixes.
pub fn payload_json(payload: &SharePayload) -> anyhow::Result<String> {
    Ok(serde_json::to_string(payload)?)
}

/// Encode the payload for a URL: deflate-raw, then base64url.
///
/// base64url, not base64: the standard alphabet has `+` and `/`, which have
/// to be percent-encoded in a URL. The url-safe alphabet has `-` and `_`
/// instead, so the payload can go into the query string untouched.
pub fn encode_payload(json: &str) -> String {
    let compressed = deflate_raw(json.as_bytes());
    base64_url_encode(&compressed)
}

/// base64url without padding.
fn base64_url_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;

        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[n as usize & 63] as char);
        }
    }
    out
}

/// A share link, ready to print.
#[derive(Debug, Clone)]
pub struct ShareLink {
    /// The full URL, including the payload.
    pub url: String,
    /// The payload on its own.
    pub payload: String,
    /// The JSON that was compressed.
    pub json: String,
    /// The length of the full URL.
    pub length: usize,
}

/// Build the share link for a report.
pub fn build_share_link(
    report: &JsonReport,
    rules_total: usize,
    rules_checked: usize,
) -> anyhow::Result<ShareLink> {
    let payload = build_share_payload(report, rules_total, rules_checked);
    let json = payload_json(&payload)?;
    let encoded = encode_payload(&json);
    let url = format!("{SHARE_BASE_URL}?r={encoded}");
    Ok(ShareLink {
        length: url.chars().count(),
        url,
        payload: encoded,
        json,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_has_no_padding_and_no_unsafe_characters() {
        assert_eq!(base64_url_encode(b"a"), "YQ");
        assert_eq!(base64_url_encode(b"ab"), "YWI");
        assert_eq!(base64_url_encode(b"abc"), "YWJj");
        // 0xFB 0xFF encodes to the two characters base64's alphabet spells
        // with `+` and `/`.
        assert_eq!(base64_url_encode(&[0xfb, 0xff]), "-_8");
        for byte in 0u8..=255 {
            let encoded = base64_url_encode(&[byte]);
            assert!(
                encoded.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
                "base64url must not need escaping: {encoded}"
            );
        }
    }
}
