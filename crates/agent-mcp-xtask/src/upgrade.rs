//! Three-way, read-only update plans. Never execute code from the proposed template.
//!
//! The product xtask keeps its CLI definition and maps the parsed arguments to
//! [`TemplateCommand`]. The shared code reads the recorded baseline and the
//! candidate scaffold, renders the scaffold for the product, classifies every
//! managed path and returns the JSON report. Nothing is written.

use crate::{Project, Result, files};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

/// Arguments of the template command, identical in every product.
#[derive(Debug)]
pub enum TemplateCommand {
    /// Compare managed infrastructure with another trusted template checkout.
    Diff {
        /// Root of the trusted template checkout to compare against.
        from: PathBuf,
    },
    /// The first implementation deliberately requires dry-run; apply via a reviewed Git change.
    Upgrade {
        /// Root of the trusted template checkout to compare against.
        from: PathBuf,
        /// Must be `true`; the command refuses to write either way.
        dry_run: bool,
    },
}

/// Placeholder of the product package name in scaffold files.
// Assembled, not spelled out: this source was itself generated from the
// scaffold, and a template pass that substitutes tokens rewrote the verbatim
// token into each product's name. A literal token here would be rewritten again.
pub const PRODUCT_TOKEN: &str = concat!("__", "PRODUCT", "__");
/// Placeholder of the owner/repository value of `family.toml` in scaffold files.
/// Assembled for the same reason as [`PRODUCT_TOKEN`].
pub const REPOSITORY_TOKEN: &str = concat!("__", "REPOSITORY", "__");
/// Placeholder of the upper-cased product environment prefix in scaffold files.
/// Assembled for the same reason as [`PRODUCT_TOKEN`].
pub const ENV_PREFIX_TOKEN: &str = concat!("__", "ENV_PREFIX", "__");

/// Outcome for one managed path: baseline, local and candidate compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Local already equals the candidate.
    Unchanged,
    /// Baseline and local are absent, the candidate adds the path.
    Add,
    /// Local equals the baseline and the candidate differs.
    Update,
    /// Local equals the baseline and the candidate dropped the path.
    Delete,
    /// Local was edited and the candidate did not change.
    KeepLocal,
    /// Local and candidate both changed, differently.
    Conflict,
}

impl Decision {
    /// Lower-case name used in the JSON report.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unchanged => "unchanged",
            Self::Add => "add",
            Self::Update => "update",
            Self::Delete => "delete",
            Self::KeepLocal => "keep_local",
            Self::Conflict => "conflict",
        }
    }
}

/// One managed path and its [`Decision`].
#[derive(Debug, PartialEq, Eq)]
pub struct PlannedPath {
    /// Path relative to the product root.
    pub path: PathBuf,
    /// Comparison outcome.
    pub decision: Decision,
}

/// Items a developer must review by hand after applying a plan.
pub const MANUAL_REVIEW: [&str; 4] = [
    "Cargo.toml dependency changes",
    "Cargo.toml test target: `autotests = false` and `[[test]] name = \"it\"` (tests/it/main.rs) are required by xtask `--test it`",
    "family.toml profiles and versions",
    "product source and state migrations",
];

/// Compares the recorded baseline, the local file and the rendered candidate.
/// Absent files are `None`.
pub fn classify(base: Option<&[u8]>, local: Option<&[u8]>, next: Option<&[u8]>) -> Decision {
    if local == next {
        return Decision::Unchanged;
    }
    if local == base {
        return match (base, next) {
            (None, Some(_)) => Decision::Add,
            (Some(_), None) => Decision::Delete,
            _ => Decision::Update,
        };
    }
    if next == base {
        return Decision::KeepLocal;
    }
    Decision::Conflict
}

/// Whether the template owns a path. Product sources and manifests are not managed.
pub fn managed(path: &Path) -> bool {
    path.starts_with("xtask")
        || path.starts_with("crates/mcp-presentation")
        || path.starts_with("crates/family-delivery")
        || path.starts_with(".cargo")
        || path.starts_with(".github")
        || [
            "deny.toml",
            "rust-toolchain.toml",
            "install.sh",
            "tests/protocol.rs",
            "tests/it/main.rs",
            ".config/nextest.toml",
        ]
        .iter()
        .any(|s| path == Path::new(s))
}

/// Substitutes the three scaffold tokens into one scaffold file:
/// [`PRODUCT_TOKEN`] becomes `project_name`, [`REPOSITORY_TOKEN`] becomes
/// `repository` and [`ENV_PREFIX_TOKEN`] becomes the upper-cased project name
/// with `-` turned into `_`. The tokens share no characters that could overlap,
/// so the order of the substitutions does not matter.
///
/// # Errors
///
/// Returns an error when the scaffold file is not UTF-8.
pub fn render(project_name: &str, repository: &str, bytes: &[u8]) -> Result<Vec<u8>> {
    Ok(std::str::from_utf8(bytes)?
        .replace(PRODUCT_TOKEN, project_name)
        .replace(REPOSITORY_TOKEN, repository)
        .replace(
            ENV_PREFIX_TOKEN,
            &project_name.replace('-', "_").to_uppercase(),
        )
        .into_bytes())
}

/// Classifies every managed path present in the baseline or the rendered candidate,
/// sorted by path, and rejects a symlink anywhere below `root` on a managed path.
///
/// # Errors
///
/// Returns an error for a non-relative managed path or a symlink in a managed
/// destination, and when a local file cannot be read.
pub fn plan(
    root: &Path,
    baseline: &BTreeMap<PathBuf, Vec<u8>>,
    next: &BTreeMap<PathBuf, Vec<u8>>,
) -> Result<Vec<PlannedPath>> {
    let mut out = Vec::new();
    for path in managed_paths(baseline, next) {
        let mut prefix = root.to_path_buf();
        for part in path.components() {
            if !matches!(part, std::path::Component::Normal(_)) {
                return Err("invalid managed path".into());
            }
            prefix.push(part);
            // Reject every symlink ancestor, not just the leaf.
            if fs::symlink_metadata(&prefix).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err("symlink in managed destination".into());
            }
        }
        let local = match fs::read(root.join(&path)) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        out.push(PlannedPath {
            decision: classify(
                baseline.get(&path).map(Vec::as_slice),
                local.as_deref(),
                next.get(&path).map(Vec::as_slice),
            ),
            path,
        });
    }
    Ok(out)
}

/// Managed paths present in either tree, sorted.
fn managed_paths(
    baseline: &BTreeMap<PathBuf, Vec<u8>>,
    next: &BTreeMap<PathBuf, Vec<u8>>,
) -> BTreeSet<PathBuf> {
    baseline
        .keys()
        .chain(next.keys())
        .filter(|p| managed(p))
        .cloned()
        .collect()
}

/// Renders [`plan`] output as the pretty JSON report. The command is read-only,
/// so the report always says `dry_run` and zero writes.
///
/// # Errors
///
/// Returns an error when the plan cannot be serialized.
pub fn report(plan: &[PlannedPath]) -> Result<String> {
    let plan: Vec<_> = plan
        .iter()
        .map(|p| serde_json::json!({"path": p.path, "decision": p.decision.as_str()}))
        .collect();
    Ok(serde_json::to_string_pretty(&serde_json::json!({
        "dry_run": true,
        "writes": 0,
        "plan": plan,
        "manual_review": MANUAL_REVIEW,
    }))?)
}

/// Runs the template command against `project` and returns the JSON report
/// for the caller to print. Nothing is written.
///
/// # Errors
///
/// Returns an error when the baseline or the candidate scaffold is missing or
/// empty, `repository` is missing from `family.toml`, a scaffold file is not
/// UTF-8, or [`plan`] fails.
pub fn execute(project: &Project, command: TemplateCommand) -> Result<String> {
    let (from, _dry_run) = match command {
        TemplateCommand::Diff { from } => (from, true),
        TemplateCommand::Upgrade { from, dry_run } => (from, dry_run),
    };
    let baseline = files(&project.root.join(".family/baseline"))?;
    if baseline.is_empty() {
        return Err("no recorded template baseline; refuse to guess ownership".into());
    }
    let mut next = files(&from.join("scaffold"))?;
    if next.is_empty() {
        return Err("candidate scaffold is empty or missing".into());
    }
    let repo = project
        .family
        .get("repository")
        .and_then(toml::Value::as_str)
        .ok_or("repository missing")?;
    for bytes in next.values_mut() {
        *bytes = render(&project.name, repo, bytes)?;
    }
    report(&plan(&project.root, &baseline, &next)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a product root with a baseline, a scaffold and optional local files.
    fn fixture(
        baseline: &[(&str, &str)],
        scaffold: &[(&str, &str)],
        local: &[(&str, &str)],
    ) -> Result<(tempfile::TempDir, Project)> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for (sub, files) in [
            (".family/baseline", baseline),
            ("scaffold", scaffold),
            ("", local),
        ] {
            for (path, body) in files {
                let target = root.join(sub).join(path);
                fs::create_dir_all(target.parent().ok_or("no parent")?)?;
                fs::write(target, body)?;
            }
        }
        let family = toml::from_str("repository = \"DKotsyuba/agent-example\"")?;
        let project = Project {
            root: root.to_path_buf(),
            name: "agent-example".into(),
            version: "0.0.0".into(),
            target_dir: root.join("target"),
            has_features: false,
            has_doctests: false,
            manifest: toml::from_str("")?,
            family,
        };
        Ok((dir, project))
    }

    #[test]
    fn classify_matrix() {
        use Decision::*;
        assert_eq!(classify(Some(b"a"), Some(b"a"), Some(b"a")), Unchanged);
        assert_eq!(classify(Some(b"a"), Some(b"a"), Some(b"b")), Update);
        assert_eq!(classify(Some(b"a"), Some(b"x"), Some(b"a")), KeepLocal);
        assert_eq!(classify(Some(b"a"), Some(b"x"), Some(b"b")), Conflict);
        assert_eq!(classify(None, None, Some(b"a")), Add);
        assert_eq!(classify(Some(b"a"), Some(b"a"), None), Delete);
        assert_eq!(classify(Some(b"a"), None, Some(b"b")), Conflict);
        assert_eq!(classify(None, None, None), Unchanged);
        assert_eq!(
            [Unchanged, Add, Update, Delete, KeepLocal, Conflict].map(|d| d.as_str()),
            [
                "unchanged",
                "add",
                "update",
                "delete",
                "keep_local",
                "conflict"
            ]
        );
    }

    #[test]
    fn product_not_owned() {
        assert!(!managed(Path::new("src/main.rs")));
        assert!(!managed(Path::new("Cargo.toml")));
        assert!(!managed(Path::new("xtask-notes.md")));
        for path in [
            "xtask/src/main.rs",
            "crates/mcp-presentation/src/lib.rs",
            "crates/family-delivery/Cargo.toml",
            ".cargo/config.toml",
            ".github/workflows/ci.yml",
            "deny.toml",
            "rust-toolchain.toml",
            "install.sh",
            "tests/protocol.rs",
            "tests/it/main.rs",
            ".config/nextest.toml",
        ] {
            assert!(managed(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn source_does_not_spell_the_tokens() {
        // A verbatim token in this file would be rewritten by the next scaffold pass.
        assert_eq!(
            [PRODUCT_TOKEN, REPOSITORY_TOKEN, ENV_PREFIX_TOKEN],
            [t("PRODUCT"), t("REPOSITORY"), t("ENV_PREFIX")]
        );
        let source = include_str!("upgrade.rs");
        assert!(!source.contains(PRODUCT_TOKEN), "{PRODUCT_TOKEN}");
        assert!(!source.contains(REPOSITORY_TOKEN), "{REPOSITORY_TOKEN}");
        assert!(!source.contains(ENV_PREFIX_TOKEN), "{ENV_PREFIX_TOKEN}");
    }

    /// Builds a token without spelling it out in this source.
    fn t(word: &str) -> String {
        format!("__{word}__")
    }

    fn text(bytes: Vec<u8>) -> String {
        match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => panic!("not UTF-8"),
        }
    }

    /// Message of a failed result.
    fn message<T>(result: Result<T>) -> String {
        match result {
            Ok(_) => panic!("expected an error"),
            Err(e) => e.to_string(),
        }
    }

    #[test]
    fn render_replaces_all_three_tokens() -> Result<()> {
        // Tokens are built here because the test source must not spell them out either.
        let (product, repository, env) = (t("PRODUCT"), t("REPOSITORY"), t("ENV_PREFIX"));
        let source = format!(
            "name = \"{product}\"\nrepo = {repository}/{product}\n{env}_X={{X}}\n{env}__Y\n{product}/{repository}\n"
        );
        let out = text(render("agent-x_y", "owner/repo", source.as_bytes())?);
        assert_eq!(
            out,
            "name = \"agent-x_y\"\nrepo = owner/repo/agent-x_y\nAGENT_X_Y_X={X}\nAGENT_X_Y__Y\nagent-x_y/owner/repo\n"
        );
        Ok(())
    }

    /// A value that resembles a token must not come from an earlier substitution.
    #[test]
    fn render_is_idempotent_and_order_safe() -> Result<()> {
        let (product, repository, env) = (t("PRODUCT"), t("REPOSITORY"), t("ENV_PREFIX"));
        let source = format!("{env} {repository} {product} {env}_{product}");
        let once = text(render(
            "agent-example",
            "DKotsyuba/agent-example",
            source.as_bytes(),
        )?);
        assert_eq!(
            once,
            "AGENT_EXAMPLE DKotsyuba/agent-example agent-example AGENT_EXAMPLE_agent-example"
        );
        let twice = text(render(
            "agent-example",
            "DKotsyuba/agent-example",
            once.as_bytes(),
        )?);
        assert_eq!(once, twice);
        // Nothing is inserted between characters: token-free text is unchanged.
        assert_eq!(render("p", "R", b"ab")?, b"ab");
        Ok(())
    }

    #[test]
    fn render_rejects_non_utf8() {
        assert!(render("x", "y", b"\xff").is_err());
    }

    #[test]
    fn plan_classifies_every_decision_and_skips_product_files() -> Result<()> {
        let baseline = [
            ("deny.toml", "1"),
            ("install.sh", "1"),
            ("src/lib.rs", "old"),
        ];
        let scaffold = [
            ("deny.toml", "2"),
            ("rust-toolchain.toml", "3"),
            ("src/lib.rs", "new"),
        ];
        let local = [
            ("deny.toml", "1"),
            ("install.sh", "1"),
            ("tests/it/main.rs", "x"),
        ];
        let (_dir, project) = fixture(&baseline, &scaffold, &local)?;
        let next = files(&project.root.join("scaffold"))?;
        let decisions: Vec<_> = plan(
            &project.root,
            &files(&project.root.join(".family/baseline"))?,
            &next,
        )?
        .into_iter()
        .map(|p| (p.path, p.decision))
        .collect();
        assert_eq!(
            decisions,
            [
                (PathBuf::from("deny.toml"), Decision::Update),
                (PathBuf::from("install.sh"), Decision::Delete),
                (PathBuf::from("rust-toolchain.toml"), Decision::Add),
            ]
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn plan_rejects_symlink_ancestor() -> Result<()> {
        let (_dir, project) = fixture(&[("xtask/keep", "1")], &[("xtask/new", "2")], &[])?;
        let real = project.root.join("real");
        fs::create_dir(&real)?;
        std::os::unix::fs::symlink(&real, project.root.join("xtask"))?;
        let baseline = files(&project.root.join(".family/baseline"))?;
        let next = files(&project.root.join("scaffold"))?;
        let result = plan(&project.root, &baseline, &next);
        assert_eq!(message(result), "symlink in managed destination");
        Ok(())
    }

    #[test]
    fn report_is_read_only_json() -> Result<()> {
        let planned = [PlannedPath {
            path: PathBuf::from("a"),
            decision: Decision::Conflict,
        }];
        let value: serde_json::Value = serde_json::from_str(&report(&planned)?)?;
        assert_eq!(value["dry_run"], true);
        assert_eq!(value["writes"], 0);
        assert_eq!(value["plan"][0]["decision"], "conflict");
        assert_eq!(value["plan"][0]["path"], "a");
        assert_eq!(value["manual_review"].as_array().map(Vec::len), Some(4));
        Ok(())
    }

    #[test]
    fn execute_requires_baseline() -> Result<()> {
        let (_dir, project) = fixture(&[], &[("xtask/a", "1")], &[])?;
        let result = execute(
            &project,
            TemplateCommand::Diff {
                from: project.root.clone(),
            },
        );
        assert_eq!(
            message(result),
            "no recorded template baseline; refuse to guess ownership"
        );
        Ok(())
    }

    #[test]
    fn execute_requires_scaffold() -> Result<()> {
        let (_dir, project) = fixture(&[("a", "1")], &[], &[])?;
        let result = execute(
            &project,
            TemplateCommand::Upgrade {
                from: project.root.join("missing"),
                dry_run: true,
            },
        );
        assert_eq!(message(result), "candidate scaffold is empty or missing");
        Ok(())
    }

    #[test]
    fn execute_requires_repository() -> Result<()> {
        let (_dir, mut project) = fixture(&[("a", "1")], &[("a", "2")], &[])?;
        project.family = toml::from_str("")?;
        let result = execute(
            &project,
            TemplateCommand::Diff {
                from: project.root.clone(),
            },
        );
        assert_eq!(message(result), "repository missing");
        Ok(())
    }

    /// Diff and Upgrade read the same inputs and substitute all three tokens.
    #[test]
    fn execute_renders_the_scaffold() -> Result<()> {
        let (product, repository, env) = (t("PRODUCT"), t("REPOSITORY"), t("ENV_PREFIX"));
        let body = format!("{product} {repository} {env}_X");
        let (dir, project) = fixture(
            &[("deny.toml", "old")],
            &[("deny.toml", &body), ("src/lib.rs", &body)],
            &[("deny.toml", "old")],
        )?;
        for command in [
            TemplateCommand::Diff {
                from: project.root.clone(),
            },
            TemplateCommand::Upgrade {
                from: project.root.clone(),
                dry_run: true,
            },
        ] {
            let report = execute(&project, command)?;
            let value: serde_json::Value = serde_json::from_str(&report)?;
            assert_eq!(
                value["plan"],
                serde_json::json!([{"path": "deny.toml", "decision": "update"}])
            );
            assert_eq!(value["dry_run"], true);
            assert_eq!(value["writes"], 0);
        }
        // The command is read-only: local files are untouched, and the scaffold was rendered in memory.
        assert_eq!(fs::read_to_string(project.root.join("deny.toml"))?, "old");
        assert_eq!(
            fs::read_to_string(dir.path().join("scaffold/deny.toml"))?,
            format!("{product} {repository} {env}_X")
        );
        Ok(())
    }
}
