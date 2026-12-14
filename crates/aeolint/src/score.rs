//! Scoring: turn a set of findings into a 0-100 score and a grade.

use serde::Serialize;

use crate::finding::{Finding, Severity};

/// The result of scoring one audit.
#[derive(Debug, Clone, Serialize)]
pub struct Score {
    /// 0 (broken) .. 100 (perfect).
    pub value: u8,
    /// Letter grade derived from `value`.
    pub grade: &'static str,
    /// Number of errors.
    pub errors: usize,
    /// Number of warnings.
    pub warnings: usize,
    /// Number of info findings.
    pub infos: usize,
}

/// Compute the 0-100 score.
///
/// Errors weigh 8 points, warnings 3 points and infos 1 point, each capped
/// so a single category can never wipe out the whole budget.
pub fn score(findings: &[Finding]) -> Score {
    let errors = findings.iter().filter(|f| f.severity == Severity::Error).count();
    let warnings = findings.iter().filter(|f| f.severity == Severity::Warning).count();
    let infos = findings.iter().filter(|f| f.severity == Severity::Info).count();

    let penalty = (errors as u16 * 8)
        .min(60)
        .saturating_add((warnings as u16 * 3).min(25))
        .saturating_add((infos as u16).min(10));

    let value = 100u16.saturating_sub(penalty) as u8;
    let grade = match value {
        90..=100 => "A",
        80..=89 => "B",
        70..=79 => "C",
        60..=69 => "D",
        _ => "F",
    };

    Score { value, grade, errors, warnings, infos }
}
