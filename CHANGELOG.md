# Changelog

## Unreleased

## names-v0.1.0 — 2026-12-04

First release of `agent-mcp-names` (crate version 0.1.0).

### Added

- `name(stable_id)`: the "Adjective Noun" generated name from SHA-256 over two fixed 199-word lists, exactly as Bridge, Run and Pool compute it today.
- `display(explicit, stable_id)`: a trimmed non-empty explicit display name wins, otherwise the generated name.
- Parity tests for every hard-coded vector of the three service copies, and a test pinning the word lists to Bridge's.
