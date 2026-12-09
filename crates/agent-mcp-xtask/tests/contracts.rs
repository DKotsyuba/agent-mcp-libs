//! Public contracts for the shared product helpers.

use agent_mcp_xtask::*;
use serde_json::{Value, json};
use std::{fs, path::Path};

/// Skip duplicate gates only when every workspace member is provably featureless.
#[test]
fn workspace_feature_gates_are_conservative() {
    let mut metadata = json!({
        "workspace_members": ["application", "xtask"],
        "packages": [
            {"id": "application", "features": {}},
            {"id": "xtask", "features": {}},
            {"id": "dependency", "features": {"default": ["serde"]}}
        ]
    });
    assert!(!workspace_has_features(&metadata));
    for features in [
        json!({"default": []}),
        json!({"optional_dep": ["dep:optional_dep"]}),
    ] {
        metadata["packages"][1]["features"] = features;
        assert!(workspace_has_features(&metadata));
    }
    metadata["packages"][1]["features"] = Value::Null;
    assert!(workspace_has_features(&metadata));
    metadata["packages"][1]["features"] = json!({});
    metadata["workspace_members"] = json!(["missing-member"]);
    assert!(workspace_has_features(&metadata));
    metadata["workspace_members"] = json!([]);
    assert!(workspace_has_features(&metadata));
    assert!(workspace_has_features(&json!({})));
}

#[test]
fn tool_identifiers() {
    for name in ["list_items", "match", "self"] {
        assert!(tool_name_valid(name));
    }
    for name in ["", "../../x", "X", "1x", "x;bad"] {
        assert!(!tool_name_valid(name));
    }
}
#[test]
fn unsafe_relative_paths_rejected() -> Result<()> {
    let dir = tempfile::tempdir()?;
    assert!(check_destination(dir.path(), Path::new("../escape")).is_err());
    assert!(check_destination(dir.path(), Path::new("/absolute")).is_err());
    Ok(())
}
#[cfg(unix)]
#[test]
fn linked_destination_parent_rejected() -> Result<()> {
    let dir = tempfile::tempdir()?;
    std::os::unix::fs::symlink("missing", dir.path().join("src"))?;
    assert!(check_destination(dir.path(), Path::new("src/tools/x.rs")).is_err());
    Ok(())
}
#[test]
fn repository_scope() {
    assert!(repo_valid("DKotsyuba/agent-example"));
    for r in ["x", "x/y/z", "x/y?token=a", "/x", "https://github.com/x/y"] {
        assert!(!repo_valid(r));
    }
}
#[test]
fn unreleased_heading_forms() -> Result<()> {
    assert_eq!(
        unreleased_heading("# C\n\n## Unreleased\n\n### Added\n- x\n")?,
        "## Unreleased"
    );
    assert_eq!(
        unreleased_heading("# C\n\n## [Unreleased]\n\n### Added\n- x\n")?,
        "## [Unreleased]"
    );
    assert!(unreleased_heading("# C\nno headings\n").is_err());
    Ok(())
}
#[test]
fn version_bump_changes_exactly_one_line() {
    let source = "# top comment\n[workspace]\nmembers = [\"xtask\"]\n\n[workspace.package]\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nclap = { version = \"4.5\", features = [\"derive\"] }\n";
    let bumped = bump_workspace_version(source, "0.1.0", "0.1.1").unwrap_or_default();
    assert_eq!(
        bumped
            .lines()
            .zip(source.lines())
            .filter(|(a, b)| a != b)
            .count(),
        1
    );
    assert_eq!(
        bumped,
        source.replacen("version = \"0.1.0\"", "version = \"0.1.1\"", 1)
    );
    assert!(bump_workspace_version(source, "9.9.9", "1.0.0").is_none());
}

/// Only the literal GitHub CLI gets the inherited release environment.
#[test]
fn transport_environment() {
    let dir = Path::new(".");
    let command = helper(dir, "cargo");
    assert_eq!(command.get_current_dir(), Some(dir));
    for variable in [
        "GH_TOKEN",
        "GITHUB_TOKEN",
        "GH_ENTERPRISE_TOKEN",
        "GITHUB_ENTERPRISE_TOKEN",
        "ACTIONS_RUNTIME_TOKEN",
        "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
        "GITHUB_OUTPUT",
        "GITHUB_ENV",
        "GITHUB_PATH",
        "GITHUB_STATE",
        "GITHUB_STEP_SUMMARY",
    ] {
        assert!(
            command
                .get_envs()
                .any(|(name, value)| name == variable && value.is_none())
        );
    }
    assert_eq!(helper(dir, "gh").get_envs().count(), 0);
    assert!(helper(dir, "/path/to/gh").get_envs().count() > 0);
}

/// Missing metadata must keep the doctest gate enabled.
#[test]
fn conservative_doctest_gate() {
    let mut metadata = json!({
        "workspace_members": ["app"],
        "packages": [
            {"id": "app", "targets": [{"doctest": false}]},
            {"id": "dependency", "targets": [{"doctest": true}]}
        ]
    });
    assert!(!workspace_has_doctests(&metadata));
    for targets in [
        json!([{"doctest": true}]),
        json!([{}]),
        json!([]),
        Value::Null,
    ] {
        metadata["packages"][0]["targets"] = targets;
        assert!(workspace_has_doctests(&metadata));
    }
    metadata["workspace_members"] = json!(["missing"]);
    assert!(workspace_has_doctests(&metadata));
}

/// Discovery uses the consumer's manifest directory and real locked Cargo metadata.
#[test]
fn consumer_project_discovery() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::create_dir(dir.path().join("xtask"))?;
    fs::write(dir.path().join("main.rs"), "fn main() {}\n")?;
    fs::write(dir.path().join("family.toml"), "product = 'fixture'\n")?;
    fs::write(
        dir.path().join("Cargo.toml"),
        r#"
[package]
name = "fixture"
version.workspace = true
[workspace.package]
version = "1.2.3"
[[bin]]
name = "fixture"
path = "main.rs"
"#,
    )?;
    run(dir.path(), "cargo", &["generate-lockfile", "--offline"])?;
    let project = Project::load(&dir.path().join("xtask"))?;
    assert_eq!(project.name, "fixture");
    assert_eq!(project.version, "1.2.3");
    assert_eq!(
        project.binary(true),
        project.target_dir.join("release/fixture")
    );
    assert!(!project.has_features);
    assert!(!project.has_doctests);
    fs::write(dir.path().join("Cargo.toml"), "[workspace]\n")?;
    assert!(Project::load(&dir.path().join("xtask")).is_err());
    Ok(())
}

/// Parsed manifests keep their shape and typed access: consumers index these values.
#[test]
fn project_manifests_parse_to_the_same_values() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::create_dir(dir.path().join("xtask"))?;
    fs::write(dir.path().join("main.rs"), "fn main() {}\n")?;
    fs::write(
        dir.path().join("family.toml"),
        "product = 'fixture'\n[pool]\nquota = 7\nflags = [\"a\", \"b\"]\n",
    )?;
    fs::write(
        dir.path().join("Cargo.toml"),
        r#"
[package]
name = "fixture"
version.workspace = true
[workspace.package]
version = "1.2.3"
[workspace.metadata.family]
release = "pool"
[[bin]]
name = "fixture"
path = "main.rs"
"#,
    )?;
    run(dir.path(), "cargo", &["generate-lockfile", "--offline"])?;
    let project = Project::load(&dir.path().join("xtask"))?;
    assert_eq!(project.name, "fixture");
    assert_eq!(project.version, "1.2.3");
    assert_eq!(
        project.manifest["workspace"]["metadata"]["family"]["release"].as_str(),
        Some("pool")
    );
    assert_eq!(
        project.manifest["package"]["name"].as_str(),
        Some("fixture")
    );
    assert_eq!(project.manifest["bin"][0]["path"].as_str(), Some("main.rs"));
    assert_eq!(project.family["product"].as_str(), Some("fixture"));
    assert_eq!(project.family["pool"]["quota"].as_integer(), Some(7));
    assert_eq!(
        project.family["pool"]["flags"].as_array().map(|flags| flags
            .iter()
            .filter_map(toml::Value::as_str)
            .collect::<Vec<_>>()),
        Some(vec!["a", "b"])
    );
    assert!(project.manifest.get("missing").is_none());
    fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = \"fixture\"\nversion = broken\n",
    )?;
    assert!(Project::load(&dir.path().join("xtask")).is_err());
    Ok(())
}

/// A commented-out path attribute cannot satisfy the inclusion check.
#[test]
fn checks_test_index_and_autotests() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("tests/it"))?;
    fs::write(root.join("tests/case.rs"), "")?;
    fs::write(root.join("Cargo.toml"), "[package]\nautotests = false\n")?;
    let index = root.join("tests/it/main.rs");
    fs::write(&index, "// #[path = \"../case.rs\"]\nmod case;\n")?;
    assert!(integration_tests_included(root).is_err());
    fs::write(&index, "#[path = \"../case.rs\"]\nmod case;\n")?;
    integration_tests_included(root)?;
    fs::write(root.join("Cargo.toml"), "[package]\nautotests = true\n")?;
    assert!(integration_tests_included(root).is_err());
    Ok(())
}

/// Captures trimmed output and rejects unsuccessful, oversized, or timed-out helpers.
#[cfg(unix)]
#[test]
fn capture_bounds() -> Result<()> {
    let root = Path::new(".");
    assert_eq!(text(root, "sh", &["-c", "printf ' value\\n'"])?, "value");
    assert!(capture(root, "sh", &["-c", "exit 4"], 5).is_err());
    assert!(capture(root, "sh", &["-c", "exec head -c 4194305 /dev/zero"], 5).is_err());
    assert!(capture(root, "sh", &["-c", "exec sleep 30"], 0).is_err());
    Ok(())
}

/// Snapshots ordinary files and skips Cargo output and Git metadata.
#[test]
fn managed_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for path in ["src", "target", ".git"] {
        fs::create_dir(root.join(path))?;
        fs::write(root.join(path).join("file"), b"content")?;
    }
    let entries = files(root)?;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[Path::new("src/file")], b"content");
    fs::File::create(root.join("large"))?.set_len(4 * 1024 * 1024 + 1)?;
    assert!(files(root).is_err());
    Ok(())
}
