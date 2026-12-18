# `sculta-core`

Shared pure-Rust protocol foundation for the [Sculta Variants](https://github.com/sculta-variants/sculta-variants) suite.

## Workspace Crates

| Crate | Responsibility |
| :--- | :--- |
| `crates/sculta-tx` | Generic Copy-on-Write snapshot stack (`TxStack`, `TxAction`, `strict=true` atomic rollback) |
| `crates/sculta-lint` | Standardized `LintReport`, silent-when-clean JSON envelope, WCAG 2.1 luminance/contrast, and `rstar` 2D spatial overlap helpers |
| `crates/sculta-meta` | `.sculta-meta.json` sidecar read/write/validation (`schema_version = "1.0"`) with SHA-256 provenance |
| `crates/sculta-proof` | Pure-Rust RGBA PNG encoding/decoding, premultiplied RGBA conversion, contact-sheet composition, and RFC 4648 base64 |
| `crates/sculta-mcp` | JSON-RPC 2.0 / stdio MCP server, 4-tool `<1,000`-token schema budget guard, and standardized `ExitCode` (`0/1/2/3`) |
| `crates/sculta-core` | Unified facade re-exporting all five protocol crates |

## Verification

```bash
nix develop --command sh -c 'cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace'
```

## License

Licensed under [AGPL-3.0-only](./LICENSE).
