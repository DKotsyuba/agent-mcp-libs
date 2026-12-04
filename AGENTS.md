# agent-mcp-libs — agent instructions

Library-only Cargo workspace of small independent crates for the agent-mcp stack.
No binaries, no packaging, no releases: services depend on a crate by git tag,
CI only runs the checks.

Runtime and tooling are Rust; Bash is glue only. No Python/Node tooling.

## Rules

- Each crate lives in `crates/<name>`, is `publish = false`, carries its own
  `version` and `[lints] workspace = true`, and keeps dependencies minimal and at
  the versions the stack already uses.
- Compatibility: an output for an existing input never changes; any behaviour
  change is a new major version. New functions are minor, documentation and
  internal fixes are patch. State the rules in the crate README.
- Never suppress compiler, formatter or linter failures, and never call a skipped
  check a pass.
- Do not commit secrets, private inventory or Git history from other repositories.

## Adding a crate

1. Create `crates/<name>` with `src/lib.rs`, `README.md` (API, compatibility rules)
   and tests; add it to `members` in the root `Cargo.toml`.
2. Add a row to the root `README.md` and an entry to `CHANGELOG.md`.
3. Run the full gate (same as CI):

   ```sh
   cargo fmt --check
   cargo clippy --all-targets -- -D warnings
   cargo nextest run --no-fail-fast
   cargo test --doc
   RUSTDOCFLAGS=-Dwarnings cargo doc --no-deps
   cargo deny check
   ```

4. Tag on `main` as `<crate-short>-vX.Y.Z` (for example `names-v0.1.0`) and point
   the services at that tag. Commit `Cargo.lock`.

## Local loop

`cargo nextest run -p <crate> --offline --locked` with a narrow filter while
iterating; the full gate once at the end.
