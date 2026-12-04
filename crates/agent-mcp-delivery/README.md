# agent-mcp-delivery

Package, verify, install and roll back immutable single-binary releases. The
bundle contains `release-manifest.json` and one executable. The caller
authenticates the download and supplies the product's maximum state schema.

```toml
[dependencies]
agent-mcp-delivery = { git = "https://github.com/DKotsyuba/agent-mcp-libs", rev = "<commit of delivery-v0.1.0>" } # tag delivery-v0.1.0
```

## API

- `Manifest::validate(schema)` validates manifest fields. `digest(path)` returns
  a bounded byte count and lowercase SHA-256.
- `package(binary, output, manifest, schema)` creates a bundle and fills in its
  executable length and digest. `verify(bundle, schema)` checks the inventory and
  bytes without selecting an installation identity, so release tooling can
  verify candidates for multiple targets.
- `install(bundle, home, bin_dir, options)` stages an immutable version and
  activates it. `use_version(home, bin_dir, version, options)` selects a retained
  version. `InstallOptions` carries the expected product and target, the schema
  ceiling, executable permission policy and missing-lock recovery policy. The home and bin directory
  paths must be absolute, and the launcher directory must already exist.

Install and rollback use Unix launchers. Installation creates private 0700
layout directories and takes an exclusive lock. Activation resolves a single
retained release, verifies its identity and inventory, and refuses a downgrade
below the schema advertised by the active release. A retained executable must
have owner read and execute permission. Product state migration is the
application's responsibility.

## Trust model

Run delivery as the intended installation owner. Use an owner-controlled home,
bundle, and launcher directory reached through trusted path ancestors. Keep
other users and tools from modifying those paths during a delivery operation.
The lock coordinates cooperating installers. Pathname checks assume those
paths and their owners are trusted throughout the operation. Authenticate the
release source before delivery. The digest verifies bytes against the manifest.

## Migration

Each repository keeps its own `CURRENT_STATE_SCHEMA` and passes it both to the
release tooling and in `InstallOptions`. Continue stamping schema 0 into
stateless manifests and the product's schema into local-state manifests.
Pool, Quota and Stats use the local-state profile. The scaffold defaults to
stateless and uses schema 1 if configured for local state.

| Repository | `current_state_schema` | `product` | `target` at installation | `respect_executable_umask` | `recreate_missing_lock` |
| --- | ---: | --- | --- | --- | --- |
| agent-pool | 23 | `env!("CARGO_PKG_NAME")` | Existing `installation_target()` | `true` | `false` |
| agent-quota | 1 | `env!("CARGO_PKG_NAME")` | Running binary's target (macOS arm64 or Linux x86_64 in the bootstrap) | `false` | `false` by default |
| agent-stats | 1 | `env!("CARGO_PKG_NAME")` | Running binary's target (macOS arm64 in the bootstrap) | `false` | `false` by default |
| agent-mcp-template scaffold | 1 | Generated package name via `env!("CARGO_PKG_NAME")` | Running binary's target (macOS arm64 in the scaffold bootstrap) | `false` | `false` by default |

Treat lock recreation as a per-recovery decision for every consumer. Set
`recreate_missing_lock` to `true` for that recovery only after ruling out
holders of the old lock inode.

| Repository | Old call → new call |
| --- | --- |
| agent-pool | `install(bundle, home, bin, product, target)` → `install(bundle, home, bin, options)`; `use_version(home, bin, version, product, target)` → `use_version(home, bin, version, options)` |
| agent-quota | `install(bundle, home, bin)` → `install(bundle, home, bin, options)`; `use_version(home, bin, version)` → `use_version(home, bin, version, options)` |
| agent-stats | `install(bundle, home, bin)` → `install(bundle, home, bin, options)`; `use_version(home, bin, version)` → `use_version(home, bin, version, options)` |
| agent-mcp-template scaffold | `install(bundle, home, bin)` → `install(bundle, home, bin, options)`; `use_version(home, bin, version)` → `use_version(home, bin, version, options)` |
| All four | `package(binary, output, manifest)` → `package(binary, output, manifest, schema)`; `verify(bundle)` → `verify(bundle, schema)`; `manifest.validate()` → `manifest.validate(schema)`; `family_delivery::CURRENT_STATE_SCHEMA` → product-local constant. The `Manifest` fields, `digest` and `Result` retain their signatures. |

When removing the vendored package, update the delivery test command in each
consumer. Its `cargo test --frozen -p family-delivery` selector must become a
test selector for consumer-owned delivery integration tests. Shared unit tests
run in the library workspace CI.

| Consumer | Delivery test command to update |
| --- | --- |
| Pool | `xtask/src/main.rs:946` |
| Quota | `xtask/src/main.rs:884` |
| Stats | `xtask/src/main.rs:815` |
| Scaffold | `scaffold/xtask/src/main.rs:636` |

Update any local scripts that select `-p family-delivery` in the same way.
Pass the product ceiling to release observer validation too, including Pool's
`xtask/src/release.rs` validation calls.

### Legacy layout preflight and recovery

- Check ownership and exact mode 0700 on the home, `standalone`, and
  `standalone/releases` directories. Quiesce installers and verify the layout
  before correcting drift on those directories. Newly created layout
  directories are normalized to 0700, including under setgid parents. An
  interruption before normalization can leave the inherited setgid bit.
  After verifying ownership and quiescing installers, restore exact mode
  0700 on the affected layout directories before retrying.
- Confirm `standalone/install.lock` is a regular file readable and writable
  by the installer. Legacy 0644 locks are accepted and new locks use 0600.
  Keep the lock pathname in place during use. Before recreating an absent
  lock, confirm that no installer holds the former inode. Then use the
  recovery option for that operation or exclusively create a regular 0600
  lock. Resolve unexpected lock types after verifying ownership and
  quiescing installers.
- Verify that `current` is a symlink to `releases/<version>`, that retained
  inventories match their manifests and paths, and that the product, target
  and schemas match the intended install. Use a separate trusted layout for a
  genuine identity or target change. Restore trusted matching release data if
  an inventory has drifted. Verify the retained binary against a trusted
  manifest before restoring missing owner read or execute bits. Pool honors the
  umask for new binaries and launchers. The other callers request exact 0755.
- A missing `current` blocks rollback and any install with an existing
  release inventory. State may already have migrated. Restore the relative
  pointer to the trusted previously active release based on deployment and
  state records before retrying. Clearing both the release inventory and
  `current` makes delivery treat the home as fresh. The operator is
  responsible for ensuring that any remaining application state is compatible
  with the next release.
- An activation failure during an upgrade can leave a verified inactive
  release for retry. A process killed during a first install can leave a
  release before `current` is published. If deployment records establish
  that activation never occurred and no release ever used this layout's
  state, move the inactive release out of the inventory before retrying.
  A first install can also be interrupted after publishing `current` and
  before publishing the launcher. The schema recorded by `current` already
  sets the floor. Verify its target and retry with the same trusted bundle
  or a compatible bundle at that schema or higher to publish the launcher.
  If launcher restoration fails, the error gives the retained backup path
  for operator recovery.
  Interrupted staging can leave uniquely named temporary paths. Inspect
  them after quiescing installers before cleaning them up.

## Compatibility

An existing input must keep producing the same output. Behaviour changes
require a new major version. New functions require a minor version.
Documentation and internal fixes are patch releases.
