# agent-mcp-names

Stable generated display names for the agent-mcp stack. One implementation of
the code previously copied in Bridge (`framing/names.rs`), Run and Pool, so all
three produce the same name for the same input.

Use as a git dependency, pinned to a tag:

```toml
[dependencies]
agent-mcp-names = { git = "https://github.com/DKotsyuba/agent-mcp-libs", rev = "e9363cfea62b7930267d64bd30245969fb9a88d7" } # tag names-v0.1.0
```

## API

```rust
use agent_mcp_names::{display, name};

// "Adjective Noun": SHA-256 of the stable id, first two big-endian u32 words,
// each reduced modulo a fixed list of 199 words.
name("example/claude/default/session"); // "Shaded Snow"

// An explicit display name wins when it is non-empty after trimming.
display(Some("  My Agent "), "example/claude/default/session"); // "My Agent"
display(None, "example/claude/default/session"); // "Shaded Snow"
```

## Stack naming rule

Pass the id of the agent the name refers to, not the id of the row that stores it:

| Service | Record | Stable id to pass |
| --- | --- | --- |
| Run | agent | the lineage root `agent_id` |
| Pool | seat of a Run agent | that Run agent id |
| Bridge | session bound to a Run agent | that Run agent id |
| any | anything not tied to a Run agent | the service's own stable id |

Plain ids are passed as they are. A service that names a composite key formats it
itself before hashing; Pool's historical key is `"{pool_id}/{member_id}"`.
The string is hashed as UTF-8 with no normalisation, so callers must not trim,
case-fold or otherwise rewrite it.

## Compatibility

- A name already generated for an input never changes: the word lists, their
  order and the digest mapping are frozen.
- Any behaviour change is a new major version.
- Adding a function is a minor version; fixes to documentation are a patch.
