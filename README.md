# Agent MCP Libraries

When independent MCP services copy the same utility code for naming, text formatting, file safety, and updates, small bugs and silent drift multiply. **Agent MCP Libraries** (`agent-mcp-libs`) replaces those copies with five small, independent Rust crates that each service pins by exact Git commit—delivering identical, predictable behavior without pulling in a shared framework.

## What you can do

- **Keep agent names consistent** — turn any stable agent ID into the same readable name across every service, or keep an explicit user-chosen label.
- **Return compact, safe tool replies** — format status, list, and confirmation messages from embedded templates without echoing raw upstream data.
- **Ship updates and protect private files** — package, verify, install, and roll back single-binary releases and write local state atomically on Unix.
- **Share repository automation** — run consistent workspace checks, isolated test scratch, and read-only template upgrade diffs across services.

## Quick start

**Prerequisites:** Rust `1.101.0` (pinned in `rust-toolchain.toml`). CI verifies Linux `x86_64`; macOS Unix paths are implemented but currently untested in CI.

Pin the crate you need by commit in your consumer `Cargo.toml` (nothing is published to crates.io):

```toml
[dependencies]
agent-mcp-names = { git = "https://github.com/DKotsyuba/agent-mcp-libs", rev = "e9363cfea62b7930267d64bd30245969fb9a88d7" } # tag names-v0.1.0
```

Use it in your service (the exact tested doctest in `crates/agent-mcp-names/src/lib.rs`):

```rust
use agent_mcp_names::{display, name};

assert_eq!(name("example/claude/default/session"), "Shaded Snow");
assert_eq!(display(Some("  My Agent  "), "example/claude/default/session"), "My Agent");
assert_eq!(display(None, "example/claude/default/session"), "Shaded Snow");
```

Verify the example in a checkout of this repository:

```sh
cargo test --locked --doc -p agent-mcp-names
```

Expected first result: `cargo test` compiles `agent-mcp-names` and reports `1 passed; 0 failed`.

## How it fits

When Agent Run starts a worker, Agent Pool assigns it a seat, and Agent Bridge binds its session, all three pass the same agent ID into `agent-mcp-names` so operators see one consistent name everywhere. Each service pins only the crates it needs, keeping builds small and behavior frozen within each crate's major version.

| Crate | Tag | Benefit | Used by |
| --- | --- | --- | --- |
| [`agent-mcp-names`](crates/agent-mcp-names/README.md) | `names-vX.Y.Z` | Generates one repeatable display name per agent across services | Run, Pool, Bridge |
| [`agent-mcp-presentation`](crates/agent-mcp-presentation/README.md) | `presentation-vX.Y.Z` | Produces compact, bounded text replies from embedded templates | Pool, Quota, Stats, service template |
| [`agent-mcp-delivery`](crates/agent-mcp-delivery/README.md) | `delivery-vX.Y.Z` | Packages, verifies, installs, and rolls back single-binary releases | Pool, Quota, Stats, service template |
| [`agent-mcp-fs`](crates/agent-mcp-fs/README.md) | `fs-vX.Y.Z` | Guards private directories and writes local files atomically | Run, Pool, Bridge, Quota, Stats |
| [`agent-mcp-xtask`](crates/agent-mcp-xtask/README.md) | `xtask-vX.Y.Z` | Shares workspace checks, test scratch, and read-only upgrade plans | Pool, Quota, Stats, service template |

## Documentation

- [Documentation index](docs/index.md) — map of workspace guides and per-crate READMEs
- [Architecture and platform support](docs/architecture.md) — trust boundaries, safety invariants, compatibility rules, and Linux/macOS status
- [Crates and API reference](docs/crates-and-apis.md) — public APIs, pin snippets, consumer examples, and the `render_page` CLI example
- [Development and releases](docs/development.md) — local setup, verification gates, dependency policy, and tagging workflow
- [Agent instructions](AGENTS.md) — repository map, checks, workspace rules, and runbooks
- [Changelog](CHANGELOG.md) and [MIT License](LICENSE)
