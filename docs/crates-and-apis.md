# Crates and API Reference

All five crates are consumed as Git dependencies pinned by immutable commit `rev` (with the matching release tag in a comment, because consumers enforce `required-git-spec = "rev"` in `deny.toml`):

```toml
[dependencies]
agent-mcp-names = { git = "https://github.com/DKotsyuba/agent-mcp-libs", rev = "e9363cfea62b7930267d64bd30245969fb9a88d7" } # tag names-v0.1.0
agent-mcp-presentation = { git = "https://github.com/DKotsyuba/agent-mcp-libs", rev = "<commit of presentation-v0.1.0>" } # tag presentation-v0.1.0
agent-mcp-delivery = { git = "https://github.com/DKotsyuba/agent-mcp-libs", rev = "<commit of delivery-v0.1.0>" } # tag delivery-v0.1.0
agent-mcp-fs = { git = "https://github.com/DKotsyuba/agent-mcp-libs", rev = "<commit of fs-v0.1.0>" } # tag fs-v0.1.0
agent-mcp-xtask = { git = "https://github.com/DKotsyuba/agent-mcp-libs", rev = "<commit of xtask-v0.1.0>" } # tag xtask-v0.1.0
```

---

## `agent-mcp-names`

Stable generated display names (`names-vX.Y.Z`). Source: [`crates/agent-mcp-names/src/lib.rs`](../crates/agent-mcp-names/src/lib.rs).

### Public API

- `name(stable_id: &str) -> String` — hashes raw UTF-8 bytes with SHA-256, interprets bytes `0..4` and `4..8` as big-endian `u32` indices modulo two frozen 199-word lists, and returns `"Adjective Noun"`.
- `display(explicit: Option<&str>, stable_id: &str) -> String` — returns the trimmed `explicit` name if non-empty, otherwise `name(stable_id)`.

### Example

```rust
use agent_mcp_names::{display, name};

assert_eq!(name("example/claude/default/session"), "Shaded Snow");
assert_eq!(display(Some("  My Agent  "), "example/claude/default/session"), "My Agent");
assert_eq!(display(None, "example/claude/default/session"), "Shaded Snow");
```

Pass the canonical agent ID (not a local row ID) without trimming or normalizing it. See [`crates/agent-mcp-names/README.md`](../crates/agent-mcp-names/README.md) for the stack naming table.

---

## `agent-mcp-presentation`

Bounded, templated MCP text replies (`presentation-vX.Y.Z`). Source: [`crates/agent-mcp-presentation/src/lib.rs`](../crates/agent-mcp-presentation/src/lib.rs).

### Constants and types

- `MAX_TEXT_BYTES` (`8 * 1024`), `MAX_SOURCE_BYTES` (`64 * 1024`), `MAX_PAGE_ROWS` (`20`).
- `Renderer::new() -> Result<Renderer, PresentationError>` — parses and registers the four embedded templates (`status`, `jobs`, `ack`, `error`) once for reuse across requests.
  - `identity(product, version, qualification) -> TextReply`
  - `invalid_arguments() -> TextReply`
  - `jobs_json(raw: &[u8]) -> TextReply` — decodes a bounded JSON page (`jobs`, `has_more`, optional `next_cursor`), validates all references, escapes control/bidi characters, truncates labels to 160 bytes, and renders one line per row.
  - `acknowledgement(receipt: &MutationReceipt) -> TextReply` — formats `Committed`, `Noop`, or `OutcomeUnknown` without mutating state.
- `TextReply`: `text() -> &str`, `is_error() -> bool`, `presentation_degraded() -> bool`.
- `Reference::new(value) -> Result<Reference, PresentationError>` — validates non-empty ASCII identifiers up to 128 bytes (`[A-Za-z0-9_.:-]`).
- `PresentationError`: `TemplateSetup`, `InvalidSource`, `BudgetExceeded`, `InvalidReference`, `RenderFailed` (`Display` returns stable machine codes such as `response_too_large` or `presentation_failed`).
- `json_bool_formatter` — MiniJinja formatter outputting `true`/`false` instead of Python-style `True`/`False`.

### Consumer example

```rust
use agent_mcp_presentation::{MutationReceipt, Reference, Renderer};

let renderer = Renderer::new()?;
let status = renderer.identity("agent-example", "0.1.0", "not_verified");
assert!(!status.is_error());

let request = Reference::new("req-19")?;
let ack = renderer.acknowledgement(&MutationReceipt::OutcomeUnknown { request });
assert!(ack.is_error());
```

### CLI example (`render_page`)

`crates/agent-mcp-presentation/examples/render_page.rs` reads up to `MAX_SOURCE_BYTES + 1` bytes from `stdin` and writes the rendered `TextReply` to `stdout` (exit code `0` for normal replies, `2` when `reply.is_error()` is true, `1` for I/O or template setup failure):

```sh
cargo run --locked -p agent-mcp-presentation --example render_page \
  < crates/agent-mcp-presentation/tests/fixtures/jobs.json
```

Expected output:

```text
OK jobs: 2 returned; more=true
ag-17 | running | "Fix token refresh"
ag-18 | failed | "Run integration tests"
Cursor: page-2
```

---

## `agent-mcp-delivery`

Immutable single-binary packaging, integrity verification, locked installation, and rollback (`delivery-vX.Y.Z`). Source: [`crates/agent-mcp-delivery/src/lib.rs`](../crates/agent-mcp-delivery/src/lib.rs).

### Public API

- `Manifest` — JSON schema (`schema_version == 1`, `profile == "single-binary-v1"`, `product` starting with `"agent-"`, `binary == "{product}-{target}"`, 40-hex `source_commit`, 64-hex `sha256`, `1..=512 MiB` `size`, `state_schema`, optional paired non-zero `run_id` / `run_attempt`). `Manifest::validate(&self, current_state_schema: u32) -> Result<()>`.
- `InstallOptions<'a>` — `{ product, target, current_state_schema, respect_executable_umask, recreate_missing_lock }`.
- `digest(path: &Path) -> Result<(u64, String)>` — streaming size and lowercase SHA-256 (bounded to `512 MiB`).
- `package(binary, output, manifest, current_state_schema) -> Result<Manifest>` — stages the binary and `release-manifest.json` into a new bundle directory and verifies it.
- `verify(bundle, current_state_schema) -> Result<Manifest>` — verifies bundle inventory (exactly two files), manifest schema ceiling, and binary digest.
- `install(bundle, home, bin_dir, options) -> Result<Manifest>` — verifies identity/schema, acquires `<home>/standalone/install.lock`, stages `<home>/standalone/releases/<version>/`, updates `<home>/standalone/current`, and writes the managed POSIX launcher `<bin_dir>/<product>`.
- `use_version(home, bin_dir, version, options) -> Result<Manifest>` — activates a retained version after verifying its manifest and rejecting downgrades below the active release's `state_schema`.

### Consumer example

```rust
use agent_mcp_delivery::{InstallOptions, install, use_version};
use std::path::Path;

let options = InstallOptions {
    product: "agent-example",
    target: "x86_64-unknown-linux-gnu",
    current_state_schema: 1,
    respect_executable_umask: false,
    recreate_missing_lock: false,
};

let installed = install(
    Path::new("/abs/path/to/bundle"),
    Path::new("/abs/path/to/home"),
    Path::new("/abs/path/to/bin"),
    options,
)?;
let _rolled_back = use_version(
    Path::new("/abs/path/to/home"),
    Path::new("/abs/path/to/bin"),
    &installed.version,
    options,
)?;
```

Both `home` and `bin_dir` must be absolute, and `bin_dir` must already exist. See [`crates/agent-mcp-delivery/README.md`](../crates/agent-mcp-delivery/README.md) for per-service `InstallOptions` values and legacy layout recovery procedures.

---

## `agent-mcp-fs`

Descriptor-based private directories, atomic publication, bounded reads, and effective UID lookup (`fs-vX.Y.Z`). Source: [`crates/agent-mcp-fs/src/lib.rs`](../crates/agent-mcp-fs/src/lib.rs).

### Public API

- **Cross-platform:**
  - `read_bounded(reader: impl Read, limit: u64) -> io::Result<Vec<u8>>` — reads at most `limit + 1` bytes and returns `ErrorKind::InvalidData` if input exceeds `limit`.
- **Unix (`#[cfg(unix)]`):**
  - `private_dir(path: &Path, policy: DirectoryPolicy, action: DirectoryAction) -> io::Result<File>` — opens a real directory owned by `effective_uid()` without following symlinks.
    - `DirectoryPolicy`: `RefuseUnlessExact` (`mode & 0o7777 == 0o700`), `OwnerOnly` (`mode & 0o077 == 0`), `RejectGroupOtherWrite` (`mode & 0o022 == 0`), `CreateOrRepair` (normalizes target to `0700`).
    - `DirectoryAction`: `Existing`, `Create`, `CreateParents`.
  - `rename_noreplace_at(source_dir, source, destination_dir, destination) -> io::Result<()>` and `rename_noreplace(source, destination) -> io::Result<()>` — atomic exclusive rename (`renameat2(RENAME_NOREPLACE)` on Linux, `renameatx_np(RENAME_EXCL)` on macOS; returns `AlreadyExists` when occupied and `Unsupported` on unsupported targets/filesystems).
  - `atomic_write_at(directory: &File, name: &OsStr, bytes: &[u8], mode: u32, publish: PublishMode) -> io::Result<()>` and `atomic_write(path, bytes, mode, publish) -> io::Result<()>` — stages a random `.agent-mcp-<hex>` sibling at `<= 0600`, sets exact `mode` (`0000..=0777`), `fsync`s file, publishes (`PublishMode::Replace` or `PublishMode::NoReplace`), and `fsync`s the parent directory.
  - `effective_uid() -> u32` — kernel effective UID via `rustix::process::geteuid()`.

### Consumer example

```rust
#[cfg(unix)]
fn write_private_state(dir_path: &std::path::Path, payload: &[u8]) -> std::io::Result<()> {
    use agent_mcp_fs::{DirectoryAction, DirectoryPolicy, PublishMode, atomic_write_at, private_dir};
    use std::ffi::OsStr;

    let dir = private_dir(dir_path, DirectoryPolicy::RefuseUnlessExact, DirectoryAction::Create)?;
    atomic_write_at(&dir, OsStr::new("state.json"), payload, 0o600, PublishMode::Replace)
}
```

See [`crates/agent-mcp-fs/README.md`](../crates/agent-mcp-fs/README.md) for per-service migration mappings and adoption conditions.

---

## `agent-mcp-xtask`

Shared helpers for product-owned Rust `xtask` automation (`xtask-vX.Y.Z`). Source: [`crates/agent-mcp-xtask/src/lib.rs`](../crates/agent-mcp-xtask/src/lib.rs).

### Public API

- **Workspace discovery (`project`):**
  - `Project::load(xtask_manifest_dir: &Path) -> Result<Project>` — reads parent `Cargo.toml`, `family.toml`, and `cargo metadata --locked --no-deps --format-version 1`. Exposes `root`, `name`, `version`, `target_dir`, `has_features`, `has_doctests`, `manifest`, `family`, and `Project::binary(&self, release: bool)`.
  - `workspace_has_features(metadata)` / `workspace_has_doctests(metadata)` — conservative predicates over Cargo metadata v1.
- **Scrubbed commands (`command`):**
  - `helper(root, program) -> Command`, `scrub_helper_env(command)`, `capture(root, program, args, seconds) -> Result<Vec<u8>>` (`4 MiB` cap), `text(root, program, args) -> Result<String>` (`60 s` timeout, trimmed UTF-8), `run(root, program, args) -> Result<()>`.
- **Test scratch (`scratch`):**
  - `TestScratch::create()`, `TestScratch::with_config(ScratchConfig { use_tmpfs })`, `TestScratch::cargo(&self, root, args)` (honors `XTASK_TEST_TMPFS=0`), `owner_writable(dir)`, and on Unix `scratch_usable(dir)` and `remove_stale_scratch(base)`.
- **Managed trees & release text (`tree`, `release`):**
  - `integration_tests_included(root)`, `tool_name_valid(name)`, `check_destination(root, relative)`, `files(root)` (`4 MiB` per-file cap, rejects symlinks, skips `target` and `.git`).
  - `repo_valid(repo)`, `unreleased_heading(changelog)`, `bump_workspace_version(source, from, to)`.
- **Read-only template upgrade plans (`upgrade`):**
  - `TemplateCommand::{Diff { from }, Upgrade { from, dry_run }}`, `Decision::{Unchanged, Add, Update, Delete, KeepLocal, Conflict}`, `PlannedPath`, `MANUAL_REVIEW`, `PRODUCT_TOKEN`, `REPOSITORY_TOKEN`, `ENV_PREFIX_TOKEN`.
  - Pure/read-only pipeline: `classify`, `managed`, `render`, `plan`, `report`, and top-level `execute(&project, command) -> Result<String>` (returns pretty JSON with `dry_run: true`, `writes: 0`, `plan`, and `manual_review`).

### Consumer example

```rust
use agent_mcp_xtask::{Project, TestScratch, upgrade};
use std::path::{Path, PathBuf};

fn run_example(template_checkout: PathBuf) -> agent_mcp_xtask::Result<()> {
    let project = Project::load(Path::new(env!("CARGO_MANIFEST_DIR")))?;
    let scratch = TestScratch::create();
    scratch.cargo(&project.root, &["nextest", "run", "--locked"])?;

    let json = upgrade::execute(
        &project,
        upgrade::TemplateCommand::Diff { from: template_checkout },
    )?;
    eprintln!("{json}");
    Ok(())
}
```
