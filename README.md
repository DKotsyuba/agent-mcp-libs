# agent-mcp-libs

Shared libraries for the agent-mcp stack: small, independent Rust crates. Nothing
is published to a registry; services depend on a crate by git tag. CI only runs
the checks.

| Crate | Tag | Purpose |
| --- | --- | --- |
| [`agent-mcp-names`](crates/agent-mcp-names) | `names-vX.Y.Z` | Stable generated display names shared by Run, Pool and Bridge |
| [`agent-mcp-presentation`](crates/agent-mcp-presentation) | `presentation-vX.Y.Z` | Bounded templated MCP text replies shared by Pool, Quota, Stats and the service template |
| [`agent-mcp-delivery`](crates/agent-mcp-delivery) | `delivery-vX.Y.Z` | Single-binary packaging, integrity verification, installation and rollback for Pool, Quota, Stats and the service template |
| [`agent-mcp-fs`](crates/agent-mcp-fs) | `fs-vX.Y.Z` | Private directory policies, atomic publication, bounded reads and effective UID lookup |
| [`agent-mcp-xtask`](crates/agent-mcp-xtask) | `xtask-vX.Y.Z` | Shared workspace discovery, command, gate and release helpers for Pool, Quota, Stats and the service template |

## Use

```toml
[dependencies]
agent-mcp-names = { git = "https://github.com/DKotsyuba/agent-mcp-libs", rev = "e9363cfea62b7930267d64bd30245969fb9a88d7" } # tag names-v0.1.0
agent-mcp-delivery = { git = "https://github.com/DKotsyuba/agent-mcp-libs", rev = "<commit of delivery-v0.1.0>" } # tag delivery-v0.1.0
agent-mcp-fs = { git = "https://github.com/DKotsyuba/agent-mcp-libs", rev = "<commit of fs-v0.1.0>" } # tag fs-v0.1.0
agent-mcp-xtask = { git = "https://github.com/DKotsyuba/agent-mcp-libs", rev = "<commit of xtask-v0.1.0>" } # tag xtask-v0.1.0
```

Pin by `rev` (the commit the tag points to) and keep the tag in a comment; consumers
enforce `required-git-spec = "rev"` in `deny.toml`.

## Develop

Rust 1.98.1 (pinned in `rust-toolchain.toml`), `cargo-nextest` and `cargo-deny`
for the full gate.

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo nextest run --no-fail-fast
cargo test --doc
RUSTDOCFLAGS=-Dwarnings cargo doc --no-deps
cargo deny check
```

## Rules

- Each crate has its own version and is tagged `<crate-short>-vX.Y.Z` on `main`.
- Compatibility is per crate and stated in its README; the default is: never
  change an output for an existing input, and any behaviour change is a new major.
- Dependencies stay minimal and match the versions the stack already uses.

See [AGENTS.md](AGENTS.md) for how to add a crate and [CHANGELOG.md](CHANGELOG.md)
for releases.

## License

[MIT](LICENSE)
