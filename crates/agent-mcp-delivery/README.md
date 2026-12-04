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
  ceiling and the executable permission policy. The home and bin directory
  paths must be absolute, and the launcher directory must already exist.

Install and rollback use Unix launchers. Installation creates private 0700
layout directories and takes an exclusive lock. Activation resolves a single
retained release, verifies its identity and inventory, and refuses a downgrade
below the schema advertised by the active release. Product state migration is
the application's responsibility. Paths should be under directories controlled
by the caller to prevent concurrent changes by other users.

## Migration

Each repository keeps its own `CURRENT_STATE_SCHEMA` and passes it both to the
release tooling and in `InstallOptions`. Continue stamping schema 0 into
stateless manifests and the product's schema into local-state manifests.
Pool, Quota and Stats use the local-state profile. The scaffold defaults to
stateless and uses schema 1 if configured for local state.

| Repository | `current_state_schema` | `product` | `target` at installation | `respect_executable_umask` |
| --- | ---: | --- | --- | --- |
| agent-pool | 15 | `env!("CARGO_PKG_NAME")` | Existing `installation_target()` | `true` |
| agent-quota | 1 | `env!("CARGO_PKG_NAME")` | Running binary's target (macOS arm64 or Linux x86_64 in the bootstrap) | `false` |
| agent-stats | 1 | `env!("CARGO_PKG_NAME")` | Running binary's target (macOS arm64 in the bootstrap) | `false` |
| agent-mcp-template scaffold | 1 | Generated package name via `env!("CARGO_PKG_NAME")` | Running binary's target (macOS arm64 in the scaffold bootstrap) | `false` |

| Repository | Old call → new call |
| --- | --- |
| agent-pool | `install(bundle, home, bin, product, target)` → `install(bundle, home, bin, options)`; `use_version(home, bin, version, product, target)` → `use_version(home, bin, version, options)` |
| agent-quota | `install(bundle, home, bin)` → `install(bundle, home, bin, options)`; `use_version(home, bin, version)` → `use_version(home, bin, version, options)` |
| agent-stats | `install(bundle, home, bin)` → `install(bundle, home, bin, options)`; `use_version(home, bin, version)` → `use_version(home, bin, version, options)` |
| agent-mcp-template scaffold | `install(bundle, home, bin)` → `install(bundle, home, bin, options)`; `use_version(home, bin, version)` → `use_version(home, bin, version, options)` |
| All four | `package(binary, output, manifest)` → `package(binary, output, manifest, schema)`; `verify(bundle)` → `verify(bundle, schema)`; `manifest.validate()` → `manifest.validate(schema)`; `family_delivery::CURRENT_STATE_SCHEMA` → product-local constant. The `Manifest` fields, `digest` and `Result` retain their signatures. |

Pool already required the product and target, exact 0700 layout directories,
an existing lock for an existing layout, and agreement between retained paths
and manifest versions. Quota, Stats and the scaffold adopt those checks. Their
former installers chmodded existing directories and could create layout
directories and locks during rollback. Existing installations with 0700 layout
directories and a regular lock can be reused. Pool's newly created lock uses
0600, while older copies used the default file mode filtered by umask.

Pool already exclusively created and bounded staged copies, rechecked the staged
manifest against the original, and applied the umask to staged executables and
launchers. All callers get the staging checks. Quota, Stats and the scaffold
retain their exact 0755 mode for newly staged executables and launchers. Quota
and Stats have identical delivery sources. The scaffold's implementation was
equivalent and stored its tests in a more compact form.

## Compatibility

An existing input must keep producing the same output. Behaviour changes
require a new major version. New functions require a minor version.
Documentation and internal fixes are patch releases.
