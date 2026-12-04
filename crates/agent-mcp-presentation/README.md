# agent-mcp-presentation

Compact MCP text presentation for the agent-mcp stack: bounded, templated text
replies for a status (identity) tool, read-only job pages, mutation receipts and
fixed error replies. One implementation of the `mcp-presentation` crate that was
copied into Pool, Quota, Stats and the service template, so every service prints
the same text for the same input.

The crate is pure: four MiniJinja templates embedded with `include_str!`, no
network, no filesystem access at run time, no `unsafe`. It never performs a
mutation; the application supplies the receipt after execution.

Use as a git dependency, pinned to a tag:

```toml
[dependencies]
agent-mcp-presentation = { git = "https://github.com/DKotsyuba/agent-mcp-libs", rev = "<commit of presentation-v0.1.0>" } # tag presentation-v0.1.0
```

## Switching a service from its local copy

1. Delete `crates/mcp-presentation` and its workspace entries (`members`, the
   path dependency, and `minijinja`/`serde`/`serde_json` in
   `[workspace.dependencies]` if nothing else uses them).
2. Add the git dependency above and drop the crate's own `serde`, `serde_json`
   and `minijinja` dependencies if the service has no other use for them.
3. Replace `mcp_presentation::` with `agent_mcp_presentation::` in imports
   (`Renderer`, `MAX_SOURCE_BYTES`, `json_bool_formatter`). No call changes.

## API

```rust
use agent_mcp_presentation::{MutationReceipt, PresentationError, Reference, Renderer};

let renderer = Renderer::new()?; // parses every embedded template up front

// Status tool: product, version, release qualification.
renderer.identity("agent-example", "0.1.0", "not_verified");

// Fixed reply for a parameterless tool that received arguments.
renderer.invalid_arguments();

// Bounded provider JSON page -> one line per job.
renderer.jobs_json(br#"{"jobs":[],"has_more":false}"#);

// Receipt of a mutation the application already executed.
let request = Reference::new("req-19")?;
renderer.acknowledgement(&MutationReceipt::OutcomeUnknown { request });
```

| Item | Purpose |
| --- | --- |
| `Renderer` | Immutable template environment; create once, share across requests |
| `Renderer::identity(product, version, qualification)` | `get_status` text |
| `Renderer::invalid_arguments()` | fixed `invalid_arguments` error text |
| `Renderer::jobs_json(raw)` | decode a bounded provider page and render its rows |
| `Renderer::acknowledgement(&MutationReceipt)` | render `Committed`, `Noop` or `OutcomeUnknown` |
| `TextReply` | `text()`, `is_error()` (MCP `isError`), `presentation_degraded()` |
| `MutationReceipt` | What the application confirmed, independent of formatting |
| `Reference` | Validated ASCII identifier (at most 128 bytes) |
| `PresentationError` | Safe category; `Display` gives the stable code |
| `json_bool_formatter` | JSON-style `true`/`false` for a service's own templates |
| `MAX_TEXT_BYTES`, `MAX_SOURCE_BYTES`, `MAX_PAGE_ROWS` | 8 KiB reply, 64 KiB page, 20 rows |

Every call returns a `TextReply`. When a template fails, the reply is a fixed
degraded text (or the receipt's own facts for an acknowledgement), the partial
output is discarded and nothing from the source data is echoed.

`examples/render_page.rs` reads a page from stdin and prints the text (exit
status 2 for an error reply).

## Compatibility

- The text produced for an existing input never changes: templates, constants,
  fallback texts and error codes are frozen.
- Any behaviour change is a new major version.
- New functions, constants and enum variants are a minor version; fixes to
  documentation are a patch.
- Dependencies stay at the versions the services use (`minijinja` is pinned).

## License

MIT.
