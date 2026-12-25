# Changelog

## Unreleased

### Added

- `agent-mcp-xtask`: `upgrade` module with the shared template upgrade plan
  (`TemplateCommand`, `classify`, `managed`, `render`, `plan`, `report`,
  `execute`). Read-only; no new dependencies.
- `agent-mcp-xtask`: `render` substitutes the scaffold's product, repository
  and environment-prefix tokens for every product. This fixes the product
  copies, which never substituted the repository and, in Pool and Quota,
  interleaved it between every character of each scaffold file.
- CI and the full gate now run `scripts/check-bridge-only.sh`, which refuses
  tracked code that writes text into an agent session without Agent Bridge.

### Changed

- Rust 1.101.0 builds and checks the project. New dependency releases are resolved only
  after they are a week old. Unused dependencies fail the lint check.
- `agent-mcp-xtask`: `toml` 0.8 → 1.x. Parsed manifests expose the same `toml::Value`
  structure; consumers index the same keys.
- `agent-mcp-delivery`, `agent-mcp-names`: `sha2` 0.10 → 0.11. Digests and generated
  names are unchanged.

## fs-v0.1.0 — 2026-12-04

First release of `agent-mcp-fs`. Adds descriptor-based private directory checks
and creation with explicit mode policies, exclusive rename on Linux and macOS,
synced atomic file writes, bounded reads and effective UID lookup.

## xtask-v0.1.0 — 2026-12-04

First release of `agent-mcp-xtask`, shared by Pool, Quota, Stats and the service
template. It provides workspace discovery, scrubbed command helpers, test scratch
and gate checks, managed-tree checks and pure release text helpers. Product
command sequences stay in their respective xtasks.

## delivery-v0.1.0 — 2026-12-04

First release of `agent-mcp-delivery` (crate version 0.1.0). It consolidates
the delivery libraries from Pool, Quota, Stats and the service template.

### Added

- Single-binary manifest validation, SHA-256 verification and bundle packaging.
- Locked installation and rollback with explicit product, target, schema
  ceiling and executable permission policy.
- Tests from the service copies and coverage of the caller-specific policies.

## presentation-v0.1.0 — 2026-12-04

First release of `agent-mcp-presentation` (crate version 0.1.0). It is the
`mcp-presentation` crate copied into Pool, Quota, Stats and the service
template, unchanged; the services switch to it with import changes only.

### Added

- `Renderer`: `identity(product, version, qualification)`, `invalid_arguments()`, `jobs_json(raw)` and `acknowledgement(&MutationReceipt)`, each returning a `TextReply` bounded by `MAX_TEXT_BYTES`.
- `MutationReceipt`, `Reference`, `PresentationError`, `json_bool_formatter`, `MAX_SOURCE_BYTES` and `MAX_PAGE_ROWS`.
- The 26 contract tests of the service copies, with their snapshot fixtures, and the `render_page` example.

## names-v0.1.0 — 2026-12-04

First release of `agent-mcp-names` (crate version 0.1.0).

### Added

- `name(stable_id)`: the "Adjective Noun" generated name from SHA-256 over two fixed 199-word lists, exactly as Bridge, Run and Pool compute it today.
- `display(explicit, stable_id)`: a trimmed non-empty explicit display name wins, otherwise the generated name.
- Parity tests for every hard-coded vector of the three service copies, and a test pinning the word lists to Bridge's.
