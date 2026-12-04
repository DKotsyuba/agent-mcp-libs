//! Text transformations and validation for release preparation.

use crate::Result;

/// Checks the owner/repository form accepted for release commands.
///
/// ```
/// use agent_mcp_xtask::repo_valid;
///
/// assert!(repo_valid("example/project"));
/// assert!(!repo_valid("example/project/extra"));
/// ```
pub fn repo_valid(repo: &str) -> bool {
    let parts: Vec<_> = repo.split('/').collect();
    parts.len() == 2
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.len() <= 100
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
}
/// Accepts both `## Unreleased` and the bracketed Keep-a-Changelog heading form.
///
/// # Errors
///
/// Returns an error when neither spelling occurs exactly once.
pub fn unreleased_heading(changelog: &str) -> Result<&'static str> {
    ["## Unreleased", "## [Unreleased]"]
        .into_iter()
        .find(|h| changelog.matches(h).count() == 1)
        .ok_or("expected exactly one Unreleased section".into())
}
/// Replaces the first matching standalone version line in `[workspace.package]`.
/// Returns `None` if no line matches. Other line contents are preserved, with
/// line endings normalized to LF.
pub fn bump_workspace_version(source: &str, from: &str, to: &str) -> Option<String> {
    let mut in_package = false;
    let mut bumped = false;
    let mut out = source
        .lines()
        .map(|line| {
            if line.trim_start().starts_with('[') {
                in_package = line.trim() == "[workspace.package]";
            }
            if in_package && !bumped && line.trim() == format!("version = \"{from}\"") {
                bumped = true;
                format!("version = \"{to}\"")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    if source.ends_with('\n') {
        out.push('\n');
    }
    bumped.then_some(out)
}
