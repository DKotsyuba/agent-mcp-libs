//! Checks and snapshots for managed product trees.

use crate::Result;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// With `autotests = false` a `tests/*.rs` file that is not a module of
/// `tests/it/main.rs` would silently never build; reject that, a commented-out
/// module line, and a manifest that lets Cargo build each file separately again.
pub fn integration_tests_included(root: &Path) -> Result<()> {
    let manifest = fs::read_to_string(root.join("Cargo.toml"))?;
    if !manifest
        .lines()
        .any(|line| line.trim() == "autotests = false")
    {
        return Err(
            "Cargo.toml must set `autotests = false` for the single `it` test binary".into(),
        );
    }
    let index = fs::read_to_string(root.join("tests/it/main.rs"))?;
    let modules: Vec<&str> = index
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("#[path = \"../"))
        .collect();
    for entry in fs::read_dir(root.join("tests"))? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == "rs") {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or("non-UTF8 integration-test file name")?;
            if !modules.contains(&format!("#[path = \"../{name}\"]").as_str()) {
                return Err(format!("tests/{name} is not a module of tests/it/main.rs").into());
            }
        }
    }
    Ok(())
}

/// Checks the ASCII tool identifier grammar and 40-byte limit.
pub fn tool_name_valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 40
        && name.as_bytes()[0].is_ascii_lowercase()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}
/// Checks for path traversal and existing symlinks before a generated write.
pub fn check_destination(root: &Path, relative: &Path) -> Result<()> {
    let mut path = root.to_path_buf();
    for component in relative.components() {
        if !matches!(component, std::path::Component::Normal(_)) {
            return Err("invalid generated path".into());
        }
        path.push(component);
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err("generated path has a symlink ancestor".into());
        }
    }
    Ok(())
}
/// Reads managed files by relative path, skipping target and .git entries.
pub fn files(root: &Path) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
    /// Collects regular files in this subtree.
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) -> Result<()> {
        if !dir.exists() {
            return Ok(());
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                return Err("managed trees must not contain symlinks".into());
            }
            if entry.file_name() == "target" || entry.file_name() == ".git" {
                continue;
            }
            if kind.is_dir() {
                walk(base, &path, out)?;
            } else if kind.is_file() {
                if entry.metadata()?.len() > 4 * 1024 * 1024 {
                    return Err("managed file too large".into());
                }
                out.insert(path.strip_prefix(base)?.to_owned(), fs::read(path)?);
            } else {
                return Err("special managed file".into());
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out)?;
    Ok(out)
}
