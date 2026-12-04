//! Product workspace discovery and gate selection.

use crate::{Result, capture};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// Workspace identity and gate inputs loaded once for a developer command.
#[derive(Debug)]
pub struct Project {
    /// Product root containing the Cargo and family manifests.
    pub root: PathBuf,
    /// Root application package and executable name.
    pub name: String,
    /// Shared application version declared by the workspace.
    pub version: String,
    /// Cargo's effective build output directory, including environment overrides.
    pub target_dir: PathBuf,
    /// Whether workspace features or incomplete metadata require both feature gates.
    pub has_features: bool,
    /// Whether Cargo metadata permits doctests or is incomplete.
    pub has_doctests: bool,
    /// Parsed root Cargo manifest used for structural checks.
    pub manifest: toml::Value,
    /// Parsed product profiles, identity and qualification declarations.
    pub family: toml::Value,
}
/// Detect whether default and all-feature gates can differ from Cargo metadata v1.
/// Only nonempty, complete workspace membership with empty feature maps returns false;
/// dependency features are irrelevant, while implicit optional features count as features.
pub fn workspace_has_features(metadata: &Value) -> bool {
    workspace_requires_gate(metadata, |package| {
        package["features"]
            .as_object()
            .is_some_and(|features| features.is_empty())
    })
}

/// Returns false only when metadata is complete and every workspace target
/// explicitly disables doctests.
/// Cargo metadata describes target eligibility, so this does not scan Rust source.
pub fn workspace_has_doctests(metadata: &Value) -> bool {
    workspace_requires_gate(metadata, |package| {
        package["targets"].as_array().is_some_and(|targets| {
            !targets.is_empty()
                && targets
                    .iter()
                    .all(|target| target["doctest"].as_bool() == Some(false))
        })
    })
}

/// Keeps the gate enabled unless all workspace members are known to be exempt.
fn workspace_requires_gate(metadata: &Value, exempt: impl Fn(&Value) -> bool) -> bool {
    let Some(members) = metadata["workspace_members"]
        .as_array()
        .filter(|members| !members.is_empty())
    else {
        return true;
    };
    let Some(packages) = metadata["packages"].as_array() else {
        return true;
    };
    members.iter().any(|member| {
        member.as_str().is_none()
            || !packages
                .iter()
                .find(|package| package["id"] == *member)
                .is_some_and(&exempt)
    })
}

impl Project {
    /// Read product manifests and locked Cargo metadata without changing the lockfile.
    /// Pass the absolute directory containing the consumer's xtask manifest.
    ///
    /// # Errors
    ///
    /// Returns an error when the xtask manifest directory has no parent, a manifest
    /// cannot be read or parsed, or required identity or Cargo metadata is missing.
    pub fn load(xtask_manifest_dir: &Path) -> Result<Self> {
        let root = xtask_manifest_dir
            .parent()
            .ok_or("missing project root")?
            .to_path_buf();
        let manifest: toml::Value = toml::from_str(&fs::read_to_string(root.join("Cargo.toml"))?)?;
        let family: toml::Value = toml::from_str(&fs::read_to_string(root.join("family.toml"))?)?;
        let name = manifest
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(toml::Value::as_str)
            .ok_or("package name missing")?
            .to_owned();
        let version = manifest
            .get("workspace")
            .and_then(|w| w.get("package"))
            .and_then(|p| p.get("version"))
            .and_then(toml::Value::as_str)
            .ok_or("workspace version missing")?
            .to_owned();
        let metadata: Value = serde_json::from_slice(&capture(
            &root,
            "cargo",
            &["metadata", "--locked", "--no-deps", "--format-version", "1"],
            120,
        )?)?;
        let target_dir = PathBuf::from(
            metadata["target_directory"]
                .as_str()
                .ok_or("target_directory missing")?,
        );
        let has_features = workspace_has_features(&metadata);
        Ok(Self {
            root,
            name,
            version,
            target_dir,
            has_features,
            has_doctests: workspace_has_doctests(&metadata),
            manifest,
            family,
        })
    }
    /// Returns the expected executable path for the debug or release profile.
    pub fn binary(&self, release: bool) -> PathBuf {
        self.target_dir
            .join(if release { "release" } else { "debug" })
            .join(&self.name)
    }
}
