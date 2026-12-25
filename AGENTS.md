# agent-mcp-libs — agent instructions

Library-only Cargo workspace (`resolver = "3"`, edition `2024`, Rust `1.101.0`) of five small, independent crates shared by the `agent-mcp` stack. No service binaries, no packaging, and no crates.io publishing: services depend on each crate by immutable Git `rev` pinned to tag `<crate-short>-vX.Y.Z`, and CI only runs the checks.

Runtime and tooling are Rust; Bash is glue only. No Python or Node tooling.

This repository is a library workspace and has no `.family/family.toml` or `family.toml` (downstream service repositories own those files; `agent-mcp-xtask` reads a consumer's `family.toml` and `.family/baseline/`).

## Repository map

### Root configuration and docs

| Path | Role |
| --- | --- |
| `Cargo.toml`, `Cargo.lock` | Workspace members, shared edition/MSRV/license, strict `[workspace.lints]`, fast dev profiles |
| `rust-toolchain.toml` | Pinned Rust `1.101.0` (`minimal` profile, `rustfmt`, `clippy`) |
| `deny.toml` | License allowlist, yanked/wildcard bans, crates.io-only source policy |
| `.config/nextest.toml` | `fail-fast = false`, 60 s slow-test warning, 10-period termination |
| `.github/workflows/ci.yml` | Canonical Linux `x86_64` verification (`check` and `dependencies` jobs) |
| `README.md` | Product overview, quick start, and consumer integration summary |
| `docs/index.md` | Map of `docs/` guides (`architecture.md`, `crates-and-apis.md`, `development.md`) |
| `CHANGELOG.md` | Unreleased notes and per-crate tagged release history |
| `CLAUDE.md` | Delegates to `AGENTS.md` |

### Workspace crates

| Crate | Entry point | Tests & examples | Version / Tag | Key runtime dependencies |
| --- | --- | --- | --- | --- |
| `agent-mcp-names` | `crates/agent-mcp-names/src/lib.rs` | `tests/parity.rs` | `0.1.0` (`names-vX.Y.Z`) | `sha2` |
| `agent-mcp-presentation` | `crates/agent-mcp-presentation/src/lib.rs` | `src/tests.rs`, `tests/fixtures/*`, `examples/render_page.rs` | `0.1.0` (`presentation-vX.Y.Z`) | `minijinja = "=2.24.0"`, `serde`, `serde_json` |
| `agent-mcp-delivery` | `crates/agent-mcp-delivery/src/lib.rs` | `src/tests.rs` | `0.1.0` (`delivery-vX.Y.Z`) | `fs2`, `serde`, `serde_json`, `sha2`, `tempfile` |
| `agent-mcp-fs` | `crates/agent-mcp-fs/src/lib.rs` (`directory.rs`, `publication.rs`) | `tests/contracts.rs` | `0.1.0` (`fs-vX.Y.Z`) | Unix: `getrandom`, `rustix` |
| `agent-mcp-xtask` | `crates/agent-mcp-xtask/src/lib.rs` (`command.rs`, `project.rs`, `release.rs`, `scratch.rs`, `tree.rs`, `upgrade.rs`) | `tests/contracts.rs`, unit tests in `scratch.rs` & `upgrade.rs` | `0.1.0` (`xtask-vX.Y.Z`) | `serde_json`, `toml` |

Every crate also has a crate-level `README.md` documenting its compatibility contract and downstream migration notes.

## Checks and local loop

### Inner loop

Use a narrow filter on the crate you are editing:

```sh
cargo nextest run -p <crate> --offline --locked -E 'test(<filter>)'
```

### Full gate (matches CI)

Requires Rust `1.101.0`, `cargo-nextest` (CI uses `0.9.149`), and `cargo-deny` (CI uses `0.20.2`). Run once at the end of a change:

```sh
sh scripts/check-bridge-only.sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo nextest run --locked --no-fail-fast
cargo test --locked --doc
RUSTDOCFLAGS=-Dwarnings cargo doc --locked --no-deps
cargo deny --locked --workspace check
```

`sh scripts/check-bridge-only.sh` refuses tracked code that writes text into an agent session without Agent Bridge; reviewed exceptions live in `bridge-only.allow`.

Note: `.github/workflows/ci.yml` runs exclusively on `ubuntu-24.04` (`Linux:x86_64`). macOS code paths (e.g., `renameatx_np` in `agent-mcp-fs` and Unix launchers in `agent-mcp-delivery`) are not exercised in CI.

## Rules and constraints

- **Crate layout:** Each crate lives in `crates/<name>`, sets `publish = false`, carries its own `version`, inherits `[lints] workspace = true`, and keeps dependencies minimal and aligned with the versions the stack already uses (`minijinja` is exact-pinned in `agent-mcp-presentation`).
- **Workspace lints (`Cargo.toml`):** `unsafe_code = "forbid"`, `unsafe_op_in_unsafe_fn = "deny"`, `missing_docs = "deny"`, plus Clippy denials on `undocumented_unsafe_blocks`, `dbg_macro`, `unwrap_used`, `expect_used`, `print_stdout`, `todo`, and `unimplemented`.
- **Compatibility:** An output for an existing input never changes within a major version; any behavior change is a new major version. New functions, constants, or enum variants are minor; documentation and internal fixes are patch. State compatibility rules in the crate's `README.md`.
- **Scaffold token guard (`agent-mcp-xtask`):** Never write verbatim scaffold placeholder tokens inside `crates/agent-mcp-xtask/src/upgrade.rs`; assemble them with `concat!` as enforced by `source_does_not_spell_the_tokens`.
- **Verification honesty:** Never suppress compiler, formatter, or linter failures, and never report a skipped check as a pass.
- **Repository hygiene:** Do not commit secrets, private host paths, internal IDs, private inventory, or Git history from other repositories.

## Runbooks

### Adding a crate

1. Create `crates/<name>` with `Cargo.toml` (`publish = false`, `[lints] workspace = true`), `src/lib.rs`, `README.md` (API, trust model, compatibility rules), and contract tests; add it to `members` in the root `Cargo.toml`.
2. Add the crate to root `README.md`, `AGENTS.md`, `docs/crates-and-apis.md`, `docs/index.md`, and `CHANGELOG.md`.
3. Run the full gate above and confirm `Cargo.lock` is updated cleanly.
4. Tag on `main` as `<crate-short>-vX.Y.Z` (for example `names-v0.1.0`), commit `Cargo.lock`, and update consuming services to pin the tag's commit `rev`.

### Releasing an existing crate

1. Update `version` in `crates/<name>/Cargo.toml` following the compatibility rules and move its notes from `## Unreleased` to a dated `<crate-short>-vX.Y.Z` section in `CHANGELOG.md`.
2. Run the full gate above.
3. Tag the release commit on `main` as `<crate-short>-vX.Y.Z` and update consumers' pinned `rev` values (keeping `# tag <crate-short>-vX.Y.Z` comments).
