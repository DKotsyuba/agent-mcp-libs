# Documentation Index

Documentation map for **Agent MCP Libraries** (`agent-mcp-libs`), a library-only workspace of five independent Rust crates shared across the `agent-mcp` stack.

## Guides

- [Architecture and platform support](architecture.md) — workspace boundaries, zero-`unsafe` invariants, per-crate trust models, compatibility guarantees, and Linux vs macOS support status.
- [Crates and API reference](crates-and-apis.md) — verified public APIs, limits, consumer examples, and the `render_page` CLI example.
- [Development and releases](development.md) — local setup, verification gates, `deny.toml` policy, and per-crate tagging and consumer pinning.

## Workspace references

- [README](../README.md) — product overview, quick start, and consumer integration table
- [AGENTS.md](../AGENTS.md) — repository map, checks, workspace constraints, and runbooks
- [CHANGELOG.md](../CHANGELOG.md) — unreleased changes and per-crate release history
- [LICENSE](../LICENSE) — MIT license

## Per-crate READMEs and migration notes

Each crate maintains its own `README.md` with compatibility rules and service-by-service migration checklists:

- [`agent-mcp-names`](../crates/agent-mcp-names/README.md) — stable generated display names and the stack naming rule
- [`agent-mcp-presentation`](../crates/agent-mcp-presentation/README.md) — bounded MiniJinja MCP text replies and local-copy migration steps
- [`agent-mcp-delivery`](../crates/agent-mcp-delivery/README.md) — single-binary packaging, verification, installation, rollback, and legacy layout recovery
- [`agent-mcp-fs`](../crates/agent-mcp-fs/README.md) — descriptor-based private directories, atomic writes, exclusive renames, and service adoption conditions
- [`agent-mcp-xtask`](../crates/agent-mcp-xtask/README.md) — shared developer-gate helpers, `/dev/shm` scratch, and read-only template upgrade plans
