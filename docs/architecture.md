# Architecture and Platform Support

`agent-mcp-libs` consolidates low-level primitives that were previously duplicated across independent `agent-mcp` services (Run, Pool, Bridge, Quota, Stats, and the service template). Keeping them in one workspace of small, independent crates prevents subtle drift while letting every service opt in crate by crate.

## Workspace design

- **Five independent crates, zero inter-crate dependencies:** Each crate in `crates/<name>` compiles on its own and pulls in only the dependencies required for its domain. A service that only needs deterministic names (`agent-mcp-names`) does not inherit MiniJinja, `rustix`, `toml`, or `fs2`.
- **No registry publishing (`publish = false`):** Nothing is published to crates.io. Consumers pin a crate in `Cargo.toml` by immutable Git `rev` pointing to a release tag `<crate-short>-vX.Y.Z` (downstream `deny.toml` files enforce `required-git-spec = "rev"`).
- **Per-crate semantic versioning:** There is no shared workspace version. Each crate carries its own `version` in `crates/<name>/Cargo.toml` and its own tag namespace (`names-vX.Y.Z`, `presentation-vX.Y.Z`, `delivery-vX.Y.Z`, `fs-vX.Y.Z`, `xtask-vX.Y.Z`).
- **Frozen-output compatibility contract:** Within a major version, existing inputs must keep producing identical outputs. Behavior changes require a new major version; additive public items are minor; documentation and internal fixes are patch.

| Crate | Domain | Direct runtime dependencies | Consumers |
| --- | --- | --- | --- |
| `agent-mcp-names` | Deterministic `"Adjective Noun"` display names | `sha2` | Run, Pool, Bridge |
| `agent-mcp-presentation` | Bounded MCP text replies via embedded templates | `minijinja = "=2.24.0"`, `serde`, `serde_json` | Pool, Quota, Stats, service template |
| `agent-mcp-delivery` | Immutable `single-binary-v1` packaging, install, rollback | `fs2`, `serde`, `serde_json`, `sha2`, `tempfile` | Pool, Quota, Stats, service template |
| `agent-mcp-fs` | Private directories, exclusive rename, atomic writes, bounded reads, effective UID | Unix only: `getrandom`, `rustix` | Run, Pool, Bridge, Quota, Stats |
| `agent-mcp-xtask` | Workspace metadata, scrubbed commands, tmpfs scratch, release text, upgrade plans | `serde_json`, `toml` | Pool, Quota, Stats, service template |

## Safety invariants and trust boundaries

Workspace lints in the root `Cargo.toml` enforce `#![forbid(unsafe_code)]` (`unsafe_code = "forbid"`), `missing_docs = "deny"`, `unwrap_used = "deny"`, `expect_used = "deny"`, `dbg_macro = "deny"`, `print_stdout = "deny"`, `todo = "deny"`, and `unimplemented = "deny"` across all crates.

Each crate defines its own explicit trust boundary:

- **`agent-mcp-names`**: Pure and total. Hashes raw UTF-8 bytes with SHA-256 without trimming or case-folding; callers choose which stable ID to pass (see [`crates/agent-mcp-names/README.md`](../crates/agent-mcp-names/README.md)).
- **`agent-mcp-presentation`**: Pure and offline — embeds four MiniJinja templates via `include_str!` with strict undefined behavior, fuel cap (`50_000`), recursion limit (`16`), and bounded output (`8 KiB`). External provider DTOs do not implement `Serialize`, so unknown fields cannot leak into templates. Rendering failures discard partial output and emit fixed degraded text (or receipt facts for acknowledgements) without echoing source bytes. The crate never performs mutations or authorization.
- **`agent-mcp-delivery`**: Assumes the caller authenticates release downloads and operates as the installation owner on owner-controlled paths with trusted ancestors. `verify` checks exact two-file bundle inventory (`release-manifest.json` + binary) and SHA-256 against `single-binary-v1` limits (`16 KiB` manifest, `512 MiB` binary). `install` and `use_version` enforce private `0700` layout directories (`<home>/standalone/`), take an exclusive `install.lock`, refuse unmanaged launchers, and refuse state-schema downgrades below the active `current` release.
- **`agent-mcp-fs`**: Walks path components via descriptor-relative no-follow opens (`O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC`) and rejects `..` and NUL bytes. `private_dir` validates effective UID ownership and exact/masked Unix permissions before returning an open directory handle. `atomic_write_at` stages exclusively into a random sibling (`.agent-mcp-<32 hex>`, mode `<= 0600`), applies the exact target mode, `fsync`s the file, renames (`Replace` or `NoReplace`), and `fsync`s the parent directory. Callers must trust processes running as the same UID and any process with write access to the publication directory.
- **`agent-mcp-xtask`**: `helper` and `scrub_helper_env` strip 11 GitHub/Actions credential and command-file variables (`GH_TOKEN`, `GITHUB_TOKEN`, `GH_ENTERPRISE_TOKEN`, `GITHUB_ENTERPRISE_TOKEN`, `ACTIONS_RUNTIME_TOKEN`, `ACTIONS_ID_TOKEN_REQUEST_TOKEN`, `GITHUB_OUTPUT`, `GITHUB_ENV`, `GITHUB_PATH`, `GITHUB_STATE`, `GITHUB_STEP_SUMMARY`) from every program except literal `gh`. `capture` caps stdout at `4 MiB` and kills hung direct children after the caller's deadline. `upgrade::execute` is strictly read-only (`dry_run: true`, `writes: 0`) and rejects symlinks in managed destinations.

## Platform support and verification limits

CI (`.github/workflows/ci.yml`) runs exclusively on `ubuntu-24.04` and asserts `Linux:x86_64`. Platforms outside Linux `x86_64` are **untested in CI** even where conditional compilation exists.

| Platform | Verification status | Crate behavior and known limits |
| --- | --- | --- |
| **Linux (`x86_64`)** | **Supported & CI-verified** | Full support for all five crates. `agent-mcp-fs` uses `O_PATH` for ancestor traversal and `renameat2(RENAME_NOREPLACE)`. `agent-mcp-xtask` uses `/dev/shm` tmpfs scratch (when executable and `>= 1 GiB` free) and `/proc/self/ns/pid` namespace-aware stale cleanup. |
| **Linux (non-`x86_64`, e.g., `aarch64`)** | **Implemented, untested in CI** | Same Linux code paths (`O_PATH`, `renameat2`, `/dev/shm`, `/proc`), but CI only runs `x86_64`. |
| **macOS (`arm64` / `x86_64`)** | **Implemented (Unix/macOS paths), untested in CI** | `agent-mcp-names` and `agent-mcp-presentation` are pure Rust. `agent-mcp-delivery` uses POSIX `/bin/sh` launchers (`readlink` + `exec`). `agent-mcp-fs` uses `renameatx_np(RENAME_EXCL)` via `rustix`; ancestor opens omit `O_PATH` (so existing ancestors may require read permission) and callers must resolve trusted system symlink aliases such as `/var` → `/private/var` before calling path-based APIs. `agent-mcp-xtask` works, except `/dev/shm` and `/proc/self/ns/pid` do not exist: `TestScratch::create()` cleanly falls back to inherited `TMPDIR`, and `remove_stale_scratch` is a no-op. |
| **Other Unix (BSD, etc.)** | **Partial, untested in CI** | `agent-mcp-fs::rename_noreplace_at` fails closed with `ErrorKind::Unsupported` (and `atomic_write*` with `PublishMode::NoReplace` inherits that error). `TestScratch` falls back to inherited `TMPDIR`. |
| **Non-Unix (e.g., Windows)** | **Unsupported, untested in CI** | `agent-mcp-fs` only exports `read_bounded` (Unix directory, publication, and `effective_uid` APIs are `#[cfg(unix)]`). `agent-mcp-delivery` `install`/`use_version` fail closed with `"installer supports Unix only"`. |

### Filesystem and kernel caveats

- **Exclusive rename (`agent-mcp-fs`):** Even on Linux or macOS, a kernel or filesystem that returns `ENOSYS` or `EOPNOTSUPP` causes `rename_noreplace_at` to fail closed with `io::ErrorKind::Unsupported`.
- **Umask interaction (`agent-mcp-fs` & `agent-mcp-delivery`):** An umask that strips owner read/execute bits prevents opening newly created directories in `private_dir` and causes `agent-mcp-delivery` executable permission checks (`mode & 0o500 == 0o500`) to fail when `respect_executable_umask` is `true`.
- **Post-rename sync (`agent-mcp-fs`):** If parent directory `fsync` fails after a successful rename in `atomic_write_at`, the file is already visible and its crash durability is unknown.
