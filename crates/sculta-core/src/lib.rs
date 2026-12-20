//! Unified `sculta-core` foundation crate re-exporting shared protocol modules.
//!
//! Conforms to `docs/00-suite-charter.md` §4.

pub mod host;

pub use sculta_lint as lint;
pub use sculta_mcp as mcp;
pub use sculta_meta as meta;
pub use sculta_proof as proof;
pub use sculta_tx as tx;

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{lint, mcp, meta, proof, tx};

    #[test]
    fn reexports_are_accessible() {
        assert_eq!(mcp::ExitCode::Success.code(), 0);
        assert_eq!(tx::TxAction::Checkpoint.as_str(), "checkpoint");
        assert_eq!(lint::DiagnosticCode::Overflow.as_str(), "OVERFLOW");
        assert_eq!(proof::DEFAULT_PROOF_SIZE_PX, 1200);
        assert_eq!(
            meta::sidecar_path_for(Path::new("slide.pdf")),
            Path::new("slide.pdf.sculta-meta.json")
        );
    }
}
