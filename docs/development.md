# Development and Releases

This guide covers local setup, verification gates, dependency rules, and per-crate release tagging for `agent-mcp-libs`.

## Prerequisites and host setup

### Supported (CI-verified): Linux (`x86_64`)

CI (`.github/workflows/ci.yml`) runs on `ubuntu-24.04` (`Linux:x86_64`) with:

- **Rust `1.101.0`** (edition `2024`, pinned in `rust-toolchain.toml` with `rustfmt` and `clippy` components)
- **`cargo-nextest`** (CI pins `0.9.149`)
- **`cargo-deny`** (CI pins `0.20.2`)

With `rustup`, entering the repository automatically selects `1.101.0` via `rust-toolchain.toml`.

### Untested in CI: macOS (`arm64` / `x86_64`)

macOS uses the same `rust-toolchain.toml`, `cargo-nextest`, and `cargo-deny` setup, but is **not currently exercised in CI**. Keep these verified platform differences in mind when developing or testing on macOS:

- `agent-mcp-fs`: `rename_noreplace_at` uses `renameatx_np(RENAME_EXCL)` via `rustix`. Path-based helpers reject symlinks in ancestor components, so pass physical paths (for example `/private/var/...` rather than `/var/...`).
- `agent-mcp-xtask`: Linux-only stale-scratch tests in `crates/agent-mcp-xtask/src/scratch.rs` are gated with `#[cfg(all(test, target_os = "linux"))]`; on macOS, `TestScratch::create()` falls back to the inherited `TMPDIR`.

## Running checks

### Fast inner loop

Filter to the single crate and test you are editing:

```sh
cargo nextest run -p agent-mcp-fs --offline --locked -E 'test(private_dir)'
```

`.config/nextest.toml` configures `fail-fast = false`, marks tests slower than `60s`, and terminates after 10 periods (`10 minutes`).

### Full verification gate

Run the same sequence executed by `.github/workflows/ci.yml`:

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

To exercise the read-only presentation example directly:

```sh
cargo run --locked -p agent-mcp-presentation --example render_page \
  < crates/agent-mcp-presentation/tests/fixtures/jobs.json
```

## Dependency and lint policy

- **`Cargo.toml` lints:** Every workspace crate inherits `[lints] workspace = true`, forbidding `unsafe_code` and denying `missing_docs`, `unwrap_used`, `expect_used`, `dbg_macro`, `print_stdout`, `todo`, `unimplemented`, `unsafe_op_in_unsafe_fn`, and `undocumented_unsafe_blocks`.
- **Fast dev builds:** `[profile.dev]` uses `debug = "line-tables-only"` and sets `debug = false` for dependencies to keep test binaries small and fast to link.
- **`deny.toml`:** Allows only `MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Unicode-3.0`, and `Zlib` licenses (`confidence-threshold = 0.9`); denies yanked crates, wildcard versions (except workspace path deps because crates are `publish = false`), unknown registries, and unknown Git sources; warns on multiple crate versions.
- **Stack alignment:** Keep dependencies minimal and aligned with versions already used by consuming services (for example, `agent-mcp-presentation` pins `minijinja = "=2.24.0"` with `default-features = false`).

## Tagging releases and updating consumers

Because crates are `publish = false`, releases are immutable Git tags on `main` using the crate's short name:

| Crate | Tag format |
| --- | --- |
| `agent-mcp-names` | `names-vX.Y.Z` |
| `agent-mcp-presentation` | `presentation-vX.Y.Z` |
| `agent-mcp-delivery` | `delivery-vX.Y.Z` |
| `agent-mcp-fs` | `fs-vX.Y.Z` |
| `agent-mcp-xtask` | `xtask-vX.Y.Z` |

Release steps:

1. Bump `version` in `crates/<name>/Cargo.toml` according to the compatibility rules (behavior change = major, additive public API = minor, docs/internal fix = patch).
2. Move the crate's entries in `CHANGELOG.md` from `## Unreleased` into a dated `## <crate-short>-vX.Y.Z — YYYY-MM-DD` section.
3. Run the full verification gate and commit the changes along with `Cargo.lock`.
4. Tag the commit on `main` as `<crate-short>-vX.Y.Z`.
5. In each consuming service's `Cargo.toml`, update `rev = "<40-char-commit-sha>"` and keep `# tag <crate-short>-vX.Y.Z` as an inline comment so `cargo deny` (`required-git-spec = "rev"`) stays satisfied.
