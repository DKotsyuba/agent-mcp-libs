# agent-mcp-xtask

Shared Rust helpers for developer gates in Pool, Quota, Stats and the service
template. Each product owns its CLI, gate sequence and release policy.

```toml
[dependencies]
agent-mcp-xtask = { git = "https://github.com/DKotsyuba/agent-mcp-libs", rev = "<commit of xtask-v0.1.0>" } # tag xtask-v0.1.0
```

## API

- `Project::load(Path::new(env!("CARGO_MANIFEST_DIR")))` reads the parent
  workspace's Cargo and family manifests and resolves the effective target
  directory and gate flags from locked Cargo metadata. `Project::binary`
  resolves the project's debug or release executable path.
- `helper` builds a command with the scrubbed environment. `scrub_helper_env`
  applies the same policy to an existing command. `capture` bounds stdout to
  4 MiB and applies a caller-supplied timeout to the direct child and output
  collection. `text` captures trimmed UTF-8 with a 60-second timeout. `run`
  streams inherited I/O and checks exit status.
- `workspace_has_features` and `workspace_has_doctests` evaluate Cargo metadata
  v1. The doctest helper uses Cargo's target eligibility flag. It can keep the
  gate enabled when eligible targets contain zero examples.
- `tool_name_valid`, `check_destination`, `integration_tests_included` and
  `files` validate tool names, generated paths, test registration and managed
  trees. Run file checks against a checkout under the caller's control.
- `TestScratch::create` prefers private executable scratch on `/dev/shm` with
  at least 1 GiB free. `TestScratch::with_config` accepts a `ScratchConfig` to
  keep the inherited temporary directory per product. The environment
  `XTASK_TEST_TMPFS=0` also disables tmpfs. `TestScratch::cargo` applies the
  temporary paths only to Cargo's child environment. The Unix
  `scratch_usable` and `remove_stale_scratch` helpers support the capability
  check and stale directory sweep. `owner_writable` restores directory access
  for cleanup on Unix.
- `repo_valid`, `unreleased_heading` and `bump_workspace_version` validate
  repository arguments and transform release text without I/O.

## Migration

| Product | Old code → shared API | Local code to delete |
| --- | --- | --- |
| agent-pool | `xtask/src/main.rs` → main mappings below. `xtask/src/release.rs` → release mappings below. | Common discovery, command, tree and scratch definitions and their tests. Keep `exec_hash_tests_grouped` and the package output flag. |
| agent-quota | `xtask/src/main.rs` → main mappings below. `xtask/src/release.rs` → release mappings below. | Common definitions and tests, including the legacy scratch sweep. Keep checksum and notice handling. |
| agent-stats | `xtask/src/main.rs` → main mappings below. `xtask/src/release.rs` → release mappings below. | Common definitions and tests, including the substring-based integration test check and legacy scratch sweep. |
| agent-mcp-template | `scaffold/xtask/src/main.rs` → main mappings below. `scaffold/xtask/src/release.rs` → release mappings below. | Common definitions and tests, including the local PID namespace and random-suffix helpers. Keep the scaffold CLI and generator. |

| Location | Old definition | New definition |
| --- | --- | --- |
| Main | `Project::load()`, `Project::binary(release)` | `Project::load(Path::new(env!("CARGO_MANIFEST_DIR")))`, `Project::binary(release)`. Move the product-only methods to a local wrapper around the shared `Project`, or make them local functions that take `&Project`. |
| Main | `helper`, `capture`, `text`, `run` | Same names and call sites from `agent_mcp_xtask`. Use `scrub_helper_env` for custom command construction. |
| Main | `tool_name_valid`, `check_destination`, `workspace_has_features`, `integration_tests_included`, `files` | Same names from `agent_mcp_xtask`. Existing gate code can use the loaded `Project::has_features` field. |
| Main | `TestScratch::create`, `TestScratch::cargo`, `scratch_usable`, `owner_writable` | Same names from `agent_mcp_xtask`. Direct sweep calls use `remove_stale_scratch(base)`, which resolves the namespace internally. |
| Main | Unconditional doctest step | Use `project.has_doctests` to gate the doctest step, or call `workspace_has_doctests` with already-loaded metadata. |
| Release | `repo_valid`, `unreleased_heading`, `bump_workspace_version` | Same names from `agent_mcp_xtask`. |

### Differences in the surveyed origin/main copies

Surveyed Pool `0f0ea62`, Quota `1a5d206`, Stats `1836293` and template
`62a4f55`.

| Helper | Observed difference | Shared decision |
| --- | --- | --- |
| Helper environment | Pool removes four GH credential variables, `ACTIONS_RUNTIME_TOKEN`, `ACTIONS_ID_TOKEN_REQUEST_TOKEN` and the five GitHub command-file paths. The other copies remove the four GH credential variables. All exempt literal `gh`. | Use Pool's complete list and literal `gh` exception. |
| Scratch | Pool and template use PID namespace and a 16-digit random hex suffix. Quota and Stats use subsecond nanoseconds and check PIDs without a namespace. | Use the namespace-aware format, require a canonical positive PID and exact suffix shape, and leave legacy, foreign-namespace and unknown-namespace entries alone. |
| Integration tests | Stats accepts any matching quoted path anywhere in the index. Pool, Quota and template require the exact path attribute and an `autotests = false` line. | Use the stricter check. All four surveyed manifests already set `autotests = false`. |
| Feature and doctest gates | All four have the same conservative feature predicate and run a separate doctest step. The inspected Stats and template refs have no `workspace_has_doctests` helper. | Preserve the feature predicate and add a conservative doctest predicate. Missing or incomplete metadata keeps the gate enabled. |
| Discovery | Each local `load()` derives the product root from its own compile-time manifest directory. | Require that directory from the caller to preserve its meaning across crates. Missing identity returns an error. |
| Capture, run, tool names, generated paths, tree snapshots and release text | The surveyed helper bodies agree apart from formatting. | Keep their contracts. Capture also rejects an unrepresentable deadline before spawning and reaps the direct child on a wait error. |

### Not shared yet

- `check`, `standard` and `exec_hash_tests_grouped` encode product checks, feature
  matrices and nextest groups.
- `package`, `prepare`, `publish` and `wait` encode product asset inventories,
  notices, workflow dispatch, remote release operations and verification.
- `add_tool` and contract commands encode scaffold templates and product
  contracts.

## Template upgrade plans

`agent_mcp_xtask::upgrade` replaces each product's `xtask/src/upgrade.rs`.
The product keeps its `clap` subcommand, maps it to `TemplateCommand`, calls
`execute` and prints the returned JSON report:

```rust
let report = upgrade::execute(&project, match command {
    Template::Diff { from } => upgrade::TemplateCommand::Diff { from },
    Template::Upgrade { from, dry_run } => upgrade::TemplateCommand::Upgrade { from, dry_run },
})?;
println!("{report}");
```

`classify`, `managed`, `render`, `plan` and `report` are the pure and
read-only steps and can be composed without a loaded `Project`. The command
never writes; `Upgrade --dry-run false` is rejected by `clap` in the product.

`render` substitutes the three scaffold tokens, the same ones the service
template uses:

| Token | Replaced with | Constant |
| --- | --- | --- |
| product package name, `__` + `PRODUCT` + `__` | `Project::name` | `PRODUCT_TOKEN` |
| owner/repository, `__` + `REPOSITORY` + `__` | `repository` from `family.toml` | `REPOSITORY_TOKEN` |
| environment prefix, `__` + `ENV_PREFIX` + `__` | upper-cased `Project::name` with `-` as `_` | `ENV_PREFIX_TOKEN` |

The tokens are written in this README in parts and assembled in the crate
source with `concat!`, because this code was generated from the scaffold: a
template pass substituted the verbatim tokens inside the product's xtask
source. That left Pool and Quota with an empty repository pattern, which
interleaved the repository between every character of every scaffold file, and
Stats and Worktree with a repository placeholder that could never match.

## Compatibility

An output for an existing input never changes within a major version.
Behaviour changes require a new major version. New functions are minor
releases. Documentation and internal fixes are patch releases. The crate tag
is `xtask-vX.Y.Z`.
