//! Shared Skill Pack and UI summary byte ceilings for CLI contract tests.
//!
//! Consolidated so Linux and Windows CRLF checks share one source of truth.

/// `SKILL.md` is the always-read entry point.
#[allow(dead_code)]
pub const SKILL_MD_MAX: usize = 1_024;
/// The root agent instructions scaffold template.
#[allow(dead_code)]
pub const ROOT_AGENTS_MAX: usize = 1_024;
/// Any single `references/*.md` file.
#[allow(dead_code)]
pub const REFERENCE_MAX: usize = 6_144;
/// All `references/*.md` files together (Track 0 context budget).
#[allow(dead_code)]
pub const REFERENCES_TOTAL_MAX: usize = 20_480;
/// Whole shipped pack (`SKILL.md` + root agent instructions + `references/*`).
#[allow(dead_code)]
pub const PACK_TOTAL_MAX: usize = 22_528;
/// `mp schema digest` text form.
#[allow(dead_code)]
pub const SCHEMA_DIGEST_MAX: usize = 2_048;
/// One `UiSummary` for a 50-widget screen.
#[allow(dead_code)]
pub const UI_SUMMARY_MAX: usize = 2_048;
/// Minimum CRLF headroom preserved on the combined `references/*.md` budget.
#[allow(dead_code)]
pub const MIN_REFERENCES_CRLF_HEADROOM: usize = 2_048;

/// Normalized CRLF byte length so Linux CI catches Windows line-ending growth.
#[allow(dead_code)]
pub fn crlf_len(text: &str) -> usize {
    let lf = text.replace("\r\n", "\n");
    lf.replace('\n', "\r\n").len()
}
