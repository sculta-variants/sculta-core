//! Cross-tool `.sculta-meta.json` sidecar provenance and anchor metadata.
//!
//! Conforms to `docs/00-suite-charter.md` §4.4.

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Current sidecar schema version string.
pub const SCHEMA_VERSION: &str = "1.0";

/// Suffix appended to exported artifact paths to form the sidecar path.
pub const SIDECAR_SUFFIX: &str = ".sculta-meta.json";

/// Returns the `.sculta-meta.json` sidecar path associated with `artifact_path`.
#[must_use]
pub fn sidecar_path_for(artifact_path: &Path) -> PathBuf {
    let mut path = artifact_path.as_os_str().to_os_string();
    path.push(SIDECAR_SUFFIX);
    PathBuf::from(path)
}

/// Computes lowercase hex SHA-256 of raw input bytes.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// Errors produced when reading, validating, or writing `.sculta-meta.json`.
#[derive(Debug)]
pub enum MetaError {
    /// Filesystem I/O failure.
    Io(std::io::Error),
    /// JSON serialization or deserialization failure.
    Json(serde_json::Error),
    /// Schema or invariant validation failure.
    InvalidSchema(String),
}

impl fmt::Display for MetaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "sidecar I/O error: {err}"),
            Self::Json(err) => write!(f, "sidecar JSON error: {err}"),
            Self::InvalidSchema(msg) => write!(f, "invalid sidecar schema: {msg}"),
        }
    }
}

impl std::error::Error for MetaError {}

impl From<std::io::Error> for MetaError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<serde_json::Error> for MetaError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

/// Producer metadata identifying the tool and source hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProducerMeta {
    /// Tool identifier (e.g., `"sculta-doc"`).
    pub tool: String,
    /// Producer crate or tool version string.
    pub version: String,
    /// Hex SHA-256 of the source specification.
    pub source_sha256: String,
}

/// Overall artifact dimensions in declared units and optional intrinsic pixel dimensions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundsMeta {
    /// Width in `units`.
    pub width: f64,
    /// Height in `units`.
    pub height: f64,
    /// Optional intrinsic raster pixel dimensions `[width_px, height_px]`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intrinsic_px: Option<[u32; 2]>,
}

/// Named semantic element anchor exposed to downstream `Sculta-*` tools.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SemanticAnchor {
    /// Axis-aligned bounding box `[x0, y0, x1, y1]`.
    pub bbox: [f64; 4],
    /// Optional center point `[cx, cy]`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<[f64; 2]>,
    /// Named connection ports (e.g., `"east": [180.0, 155.0]`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ports: BTreeMap<String, [f64; 2]>,
}

/// Named safe-zone rectangle within the exported artifact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SafeZone {
    /// Safe-zone identifier.
    pub name: String,
    /// Safe-zone bounding box `[x0, y0, x1, y1]`.
    pub bbox: [f64; 4],
}

/// Audio timing cue consumed by downstream motion tools (`Sculta-Audio` -> `Sculta-Motion`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimingCue {
    /// Cue identifier.
    pub id: String,
    /// Timestamp in seconds.
    pub t_sec: f64,
    /// Optional descriptive label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Optional measured RMS level in dB.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rms_db: Option<f64>,
}

/// 3D keepout volume emitted by `Sculta-EDA` for 3D `sculta` enclosure cutouts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Keepout3D {
    /// Reference designator (e.g., `"USB_C1"`).
    pub refdes: String,
    /// 3D bounding box in millimeters `[x0, y0, z0, x1, y1, z1]`.
    pub bbox_mm: [f64; 6],
    /// Board layer name (e.g., `"top"`).
    pub layer: String,
}

/// Canonical `.sculta-meta.json` cross-tool handoff sidecar (§4.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScultaMeta {
    /// Sidecar schema version (must equal [`SCHEMA_VERSION`]).
    pub schema_version: String,
    /// Producing tool and SHA-256 source provenance.
    pub producer: ProducerMeta,
    /// Relative or file name path of the paired artifact.
    pub artifact_path: String,
    /// Artifact format identifier (e.g., `"pdf"`, `"svg"`, `"png"`).
    pub format: String,
    /// Coordinate unit (e.g., `"pt"`, `"px"`, `"mm"`).
    pub units: String,
    /// Overall bounds in declared units.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<BoundsMeta>,
    /// Named semantic element anchors.
    #[serde(default)]
    pub semantic_anchors: BTreeMap<String, SemanticAnchor>,
    /// Named color palette tokens.
    #[serde(default)]
    pub palette_tokens: BTreeMap<String, String>,
    /// Safe zones for overlays and captions.
    #[serde(default)]
    pub safe_zones: Vec<SafeZone>,
    /// Audio beat/transition cues.
    #[serde(default)]
    pub timing_cues: Vec<TimingCue>,
    /// PCB 3D keepout boxes.
    #[serde(default)]
    pub keepouts_3d: Vec<Keepout3D>,
}

impl ScultaMeta {
    /// Validates mandatory sidecar fields and schema invariants.
    pub fn validate(&self) -> Result<(), MetaError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(MetaError::InvalidSchema(format!(
                "unsupported schema_version `{}`, expected `{SCHEMA_VERSION}`",
                self.schema_version
            )));
        }
        if self.producer.tool.trim().is_empty() {
            return Err(MetaError::InvalidSchema(String::from(
                "producer.tool must not be empty",
            )));
        }
        if self.producer.version.trim().is_empty() {
            return Err(MetaError::InvalidSchema(String::from(
                "producer.version must not be empty",
            )));
        }
        if self.producer.source_sha256.trim().is_empty() {
            return Err(MetaError::InvalidSchema(String::from(
                "producer.source_sha256 must not be empty",
            )));
        }
        if self.artifact_path.trim().is_empty() {
            return Err(MetaError::InvalidSchema(String::from(
                "artifact_path must not be empty",
            )));
        }
        if self.format.trim().is_empty() {
            return Err(MetaError::InvalidSchema(String::from(
                "format must not be empty",
            )));
        }
        if self.units.trim().is_empty() {
            return Err(MetaError::InvalidSchema(String::from(
                "units must not be empty",
            )));
        }
        if let Some(bounds) = &self.bounds
            && (!bounds.width.is_finite()
                || !bounds.height.is_finite()
                || bounds.width < 0.0
                || bounds.height < 0.0)
        {
            return Err(MetaError::InvalidSchema(String::from(
                "bounds width and height must be finite and non-negative",
            )));
        }
        Ok(())
    }

    /// Reads and validates a `.sculta-meta.json` file from `path`.
    pub fn read_from_path(path: &Path) -> Result<Self, MetaError> {
        let raw = fs::read_to_string(path)?;
        let parsed: Self = serde_json::from_str(&raw)?;
        parsed.validate()?;
        Ok(parsed)
    }

    /// Validates `meta` and writes `<artifact_path>.sculta-meta.json`.
    pub fn write_for_artifact(artifact_path: &Path, meta: &Self) -> Result<PathBuf, MetaError> {
        meta.validate()?;
        let sidecar_path = sidecar_path_for(artifact_path);
        let mut json = serde_json::to_string_pretty(meta)?;
        json.push('\n');
        fs::write(&sidecar_path, json)?;
        Ok(sidecar_path)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;

    use super::{
        BoundsMeta, MetaError, ProducerMeta, SCHEMA_VERSION, SIDECAR_SUFFIX, ScultaMeta,
        SemanticAnchor, sha256_hex, sidecar_path_for,
    };

    #[test]
    fn sidecar_path_and_sha256_match_spec() {
        assert_eq!(SCHEMA_VERSION, "1.0");
        assert_eq!(SIDECAR_SUFFIX, ".sculta-meta.json");
        assert_eq!(
            sidecar_path_for(Path::new("architecture.svg")),
            Path::new("architecture.svg.sculta-meta.json")
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn roundtrip_write_and_read_validation() {
        let dir = std::env::temp_dir().join("sculta_meta_roundtrip_test");
        std::fs::create_dir_all(&dir).unwrap();
        let artifact = dir.join("deck.pdf");

        let mut anchors = BTreeMap::new();
        anchors.insert(
            String::from("title_slide"),
            SemanticAnchor {
                bbox: [0.0, 0.0, 960.0, 540.0],
                center: Some([480.0, 270.0]),
                ports: BTreeMap::new(),
            },
        );

        let meta = ScultaMeta {
            schema_version: String::from(SCHEMA_VERSION),
            producer: ProducerMeta {
                tool: String::from("sculta-doc"),
                version: String::from("0.1.0"),
                source_sha256: sha256_hex(b"#slide[]"),
            },
            artifact_path: String::from("deck.pdf"),
            format: String::from("pdf"),
            units: String::from("pt"),
            bounds: Some(BoundsMeta {
                width: 960.0,
                height: 540.0,
                intrinsic_px: None,
            }),
            semantic_anchors: anchors,
            palette_tokens: BTreeMap::from([(String::from("bg"), String::from("#FFFFFF"))]),
            safe_zones: Vec::new(),
            timing_cues: Vec::new(),
            keepouts_3d: Vec::new(),
        };

        let sidecar = ScultaMeta::write_for_artifact(&artifact, &meta).unwrap();
        let loaded = ScultaMeta::read_from_path(&sidecar).unwrap();
        assert_eq!(loaded, meta);

        let mut bad = meta;
        bad.schema_version = String::from("2.0");
        assert!(matches!(bad.validate(), Err(MetaError::InvalidSchema(_))));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
