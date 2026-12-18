# `sculta-core` Repository Instructions

Shared Rust protocol workspace for the `sculta-variants` suite (`AGPL-3.0-only`).

## Invariants

- **4-Tool MCP Budget:** `sculta-mcp` enforces the exact 4-tool contract (`eval`, `inspect`, `tx`, `export`) under `<1,000` tokens/tool.
- **Exit Codes:** `0` = clean/warnings, `1` = eval/kernel error, `2` = CLI/IO error, `3` = strict lint failure.
- **CoW Rollback:** `TxStack::apply(true, ...)` rolls back state atomically on any `Err`.
- **Silent-When-Clean Lint Envelope:** `LintReport::to_compact_json()` omits `errors`/`warnings`/`tool` arrays when both counts are zero.
- **Sidecars:** `ScultaMeta::write_for_artifact` writes `<artifact>.sculta-meta.json` (`schema_version = "1.0"`).

## Verification Gate

```bash
nix develop --command sh -c 'cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace'
```
