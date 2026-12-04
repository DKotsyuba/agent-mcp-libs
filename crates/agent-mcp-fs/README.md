# agent-mcp-fs

Filesystem primitives for private service state and atomic publication.

```toml
[dependencies]
agent-mcp-fs = { git = "https://github.com/DKotsyuba/agent-mcp-libs", rev = "<commit of fs-v0.1.0>" } # tag fs-v0.1.0
```

## API

- `private_dir(path, policy, action)` returns a readable directory handle.
  `Existing` requires the entire path to exist. `Create` can create the final
  directory. `CreateParents` can also create missing ancestors. Each newly
  created directory is requested with mode 0700 and normalized through its
  descriptor. An umask that masks owner read access can prevent this open.
  Linux uses search-only descriptors for existing ancestors. Other Unix
  targets may require read access on ancestors. Creation leaves durability
  to the caller.
- `rename_noreplace_at(from_dir, from, to_dir, to)` moves an entry within one
  filesystem using single-component names. `rename_noreplace(from, to)` opens
  the two parents. An occupied destination returns `AlreadyExists`.
  Rustix owns the syscall boundary for Linux `renameat2(RENAME_NOREPLACE)`
  and macOS `renameatx_np(RENAME_EXCL)` (the dirfd form of `renamex_np`).
  Unsupported hosts, kernels or filesystems fail closed. These functions
  leave directory synchronization to the caller.
- `atomic_write(path, bytes, mode, publish)` or
  `atomic_write_at(dir, name, bytes, mode, publish)` creates a random sibling
  with exclusive, no-follow open and initial mode 0600 or stricter. It writes
  the bytes, sets the exact requested mode, syncs the file, renames it and
  syncs the directory. Use `PublishMode::Replace` to replace the destination
  entry itself, including a symlink, or `NoReplace` to preserve any existing
  entry. Before successful rename the unpublished temporary is removed on a
  best-effort basis. An error syncing the directory after rename means the
  new entry is visible and its crash durability is unknown.
- `read_bounded(reader, limit)` reads at most one byte beyond the limit and
  returns `InvalidData` for oversized input. Callers keep their file-open,
  type, ownership and timeout checks.
- `effective_uid()` returns the kernel's effective process UID via rustix.

## Existing directory policy

Every policy requires a real directory owned by the effective UID. The mode
rows refer to an existing target. Existing ancestors keep their modes.

| Policy | Accepted existing mode | Changes existing target |
| --- | --- | --- |
| `RefuseUnlessExact` | `mode & 0o7777 == 0o700` | None |
| `OwnerOnly` | `mode & 0o077 == 0` | None |
| `RejectGroupOtherWrite` | `mode & 0o022 == 0` | None |
| `CreateOrRepair` | Any mode that allows the directory to be opened for repair | Sets exact 0700 when needed |

## Trust model

Callers supply stable, trusted directory hierarchies. Relative paths start at
the working directory. Path-based APIs walk existing components using
no-follow directory opens and reject parent traversal. For a trusted system
alias such as macOS `/var`, pass its physical path. When resolving a configured
alias, resolve only the already trusted base before appending the service
components. Reuse opened descriptors for subsequent relative I/O so a pathname
rename cannot redirect operations on the handle.

The caller controls who can modify the ancestor and publication directories.
In particular, a process with write access to the publication directory can
change names between exclusive temporary creation and rename. Mode checks
cover Unix ownership and mode bits. Deployments must also trust applicable
ACLs, filesystem behavior and other processes running as the same UID.
Select repair only for a service-owned layout whose contents are already
trusted. Repair changes mode and leaves existing contents in place.

## Migration

Locations were checked against each service's `origin/main` for the
2026-12-04 duplication survey. The directory substitutions below assume the
caller's expected owner is the effective process UID. Keep configured identity,
device/inode checks, locks, and service-specific error mapping where applicable.
Pool and Stats previously ignored special mode bits on their exact-mode paths.
Using `RefuseUnlessExact` also rejects those bits on existing directories.

| Service and existing call site | New call and policy |
| --- | --- |
| Run · `crates/agent-run-platform/src/fs.rs:59` `private_dir` | `private_dir(path, CreateOrRepair, CreateParents)` preserves explicit home repair. Require effective ownership and create missing ancestors at 0700. |
| Pool · `src/completion_key.rs:58,68` and `src/config.rs:466` | `private_dir(dir, RefuseUnlessExact, Existing)` for checks, `Create` for key-directory creation. Read handle metadata for identity checks and keep parent sync on creation. These directories protect key material and the database. |
| Quota · `src/backoff.rs:41` | `private_dir(dir, OwnerOnly, Existing)` for ledger loads, `Create` for saves. Preserve the existing no-group/other-access mask and treat absence separately on load. |
| Bridge · `crates/bridge-interfaces/src/lifecycle.rs:441` | `private_dir(path, RejectGroupOtherWrite, Existing)` for checks, `CreateParents` when creating. Existing shared read or traversal bits are permitted for lifecycle state. |
| Bridge · `crates/bridge-adapters/src/registry/cold.rs:30,40` | `private_dir(dir, OwnerOnly, Existing)` for journal-parent and claim-directory checks, `Create` when creating the claim directory. Preserve the stronger no-group/other-access mask, parent sync and pinned inode checks. |
| Stats · `src/stats/config.rs:147,157` | `private_dir(path, RefuseUnlessExact, Create)` for SQLite state creation, `Existing` for private-state checks. For the socket parent use `private_dir(path, RejectGroupOtherWrite, Existing)` to retain shared traversal. |
| Run · `crates/agent-run/src/transport/socket.rs:2084–2101` | `rename_noreplace(staged, destination)` after socket identity/permission checks. Keep the startup lock and socket guard. |
| Run · `crates/agent-run-platform/src/fs.rs:1456–1472,1559–1632` | `rename_noreplace_at(from_parent, from_name, to_parent, to_name)` inside the existing flush protocol. Map `AlreadyExists` to `Ok(false)` and preserve Run's unsupported-error mapping, including its legacy `EINVAL` handling. |
| Quota · `src/ipc.rs:683–711` | `rename_noreplace(source, destination)`. Keep `socket_publish_failed` at the service boundary. |
| Run · `crates/agent-run-adapters/src/command_policy.rs:276–294` | `atomic_write(path, content, mode, Replace)` with the existing requested mode. Review the change from an umask-filtered mode and retain checks for unmanaged entries. |
| Bridge · `crates/bridge-interfaces/src/lifecycle.rs:469–490` | Serialize the PID record, then `atomic_write_at(dir, name, bytes, 0o600, Replace)` with the validated state directory handle. |
| Pool · `src/completion_key.rs:129–163` | `atomic_write_at(dir, name, seed, 0o600, NoReplace)` using the checked key directory and keeping zeroization. Existing entries still refuse publication. Review conflict mapping and the switch from hard-link to exclusive rename filesystem support. |
| Quota · `src/backoff.rs:209–258` | Reuse `rename_noreplace_at` on the existing absent-ledger branch. Keep staged writes and the destination-inode recheck for existing ledgers. `atomic_write(…, Replace)` alone would remove that check. |
| Stats · `src/stats/config.rs:137`; Pool · `src/config.rs:453`; Quota · `src/backoff.rs:146–153` | `read_bounded(file, limit)` after each existing open and metadata check. |
| Run · `crates/agent-run-core/src/{native_cache.rs:123,housekeeping.rs:52,storage_gc.rs:186}`; Quota · `src/ipc.rs:430`; Pool · `src/integrations.rs:692`; Bridge · `crates/bridge-sdk/src/transport.rs:273`; Stats · `src/stats/config.rs:122,161` | `effective_uid()` for local effective identity. Pool still compares the configured UID. Bridge SDK keeps its peer credential checks on actual connections. |

The Bridge `publish` functions in `crates/bridge-adapters/src/server/owner_v2.rs:820`
and `crates/bridge-adapters/src/bin/bridge-fixture.rs:1414` publish application
events. Quota `src/main.rs:638` has an absolute descriptor-read deadline and
keeps its timed implementation. Bridge `crates/bridge-interfaces/src/config.rs:382`
reads process facts whose UID field is documented as real
(`crates/bridge-adapters/src/os.rs:218`). Review that identity change explicitly
before switching to `effective_uid()`. Bridge's random helpers
(`crates/bridge-adapters/src/os.rs:571`, `crates/bridge-interfaces/src/config.rs:427`,
`xtask/src/main.rs:341`) also serve non-filesystem uses. The crate provides
random staging names internally.

## Compatibility

An existing input must keep producing the same output. Behaviour changes
require a new major version. New functions require a minor version.
Documentation and internal fixes are patch releases.

## Adoption conditions (independent review, 2026-12-04)

The crate itself fails closed; these findings are about replacing service call sites one-for-one. Each service adoption must
handle its rows and add the named compatibility test before switching a call site.

| Service | Condition before adopting |
| --- | --- |
| Pool | The startup sweep (`completion_key.rs`) must recognise and remove the crate's `.agent-mcp-<hex>` staging files under its store lock; keep the early `Conflict` vs late `Unavailable` distinction; confirm exclusive rename on the state filesystem; `ExactPrivate` refuses today's accepted 02700 (setgid) dirs; keep the configured-UID gate; keep `Fault::Invalid` (overflow) vs `Fault::Unavailable` (I/O) for bounded reads. |
| Run | `CreateOrRepair` opens the directory before `fchmod`, so it cannot repair a mode 0000/0300 home the old pathname `chmod` could: keep the legacy repair or document a pre-migration repair; map the new `Unsupported` kind (wrapped `ENOSYS`/`EOPNOTSUPP`) as well as raw `EINVAL`; policy writes now fsync the parent and may fail after publication: reconcile or keep the old contract. |
| Bridge | Lifecycle and cold registry check the real UID (`config::own_uid`); the crate checks the effective UID: adopt only where they are proven equal. PID-record writes now fsync the parent; a sync error after rename must not kill the child (keep the old contract or distinguish post-publication errors). |
| Quota | Keep the `socket_publish_failed` mapping and the absent-ledger `AlreadyExists` behaviour through an adapter; stage, revalidate, publish and sync relative to the same checked parent. Bounded read keeps its local oversize diagnostic. |
| Stats | `ExactPrivate` refuses 02700 dirs accepted today; keep the fixed outer error strings. |
| All | The crate refuses symlinks in every ancestor; originals allowed trusted intermediate aliases (for example macOS `/var` -> `/private/var`). Resolve pre-established trusted aliases first or keep the legacy helper there. Owner-bit-masking umasks change effective modes of written files versus the old umask-filtered writers. |
