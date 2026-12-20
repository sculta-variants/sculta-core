//! Cross-tool `.sculta-meta.json` sidecar provenance and anchor metadata.
//!
//! Conforms to `docs/00-suite-charter.md` §4.4.

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};
#[cfg(feature = "native")]
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Current sidecar schema version string.
pub const SCHEMA_VERSION: &str = "1.0";

/// Current version lockfile schema version string.
pub const LOCK_SCHEMA_VERSION: &str = "1.0";

/// Suffix appended to exported artifact paths to form the sidecar path.
pub const SIDECAR_SUFFIX: &str = ".sculta-meta.json";

/// Suffix appended to document source paths to form the version lockfile path.
pub const LOCK_SUFFIX: &str = ".sculta-lock.json";

/// Returns the `.sculta-meta.json` sidecar path associated with `artifact_path`.
#[must_use]
pub fn sidecar_path_for(artifact_path: &Path) -> PathBuf {
    let mut path = artifact_path.as_os_str().to_os_string();
    path.push(SIDECAR_SUFFIX);
    PathBuf::from(path)
}

/// Returns the `.sculta-lock.json` version lockfile path associated with `doc_path`.
#[must_use]
pub fn lock_path_for(doc_path: &Path) -> PathBuf {
    let mut path = doc_path.as_os_str().to_os_string();
    path.push(LOCK_SUFFIX);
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
    #[cfg(feature = "native")]
    Io(std::io::Error),
    /// JSON serialization or deserialization failure.
    Json(serde_json::Error),
    /// Schema or invariant validation failure.
    InvalidSchema(String),
}

impl fmt::Display for MetaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            #[cfg(feature = "native")]
            Self::Io(err) => write!(f, "sidecar I/O error: {err}"),
            Self::Json(err) => write!(f, "sidecar JSON error: {err}"),
            Self::InvalidSchema(msg) => write!(f, "invalid sidecar schema: {msg}"),
        }
    }
}

impl std::error::Error for MetaError {}

#[cfg(feature = "native")]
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

/// Document version and date-lock metadata recorded inside [`ScultaMeta`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionMeta {
    /// Declared document version string (e.g., `"1.0.0"`).
    pub version: String,
    /// Document lifecycle status (`"draft"` or `"final"`).
    pub status: String,
    /// Resolved ISO-8601 UTC date (`YYYY-MM-DD`) used for compilation and PDF metadata.
    pub date: String,
    /// Whether this version is locked/finalized in a `.sculta-lock.json` lockfile or declared final.
    pub finalized: bool,
}

/// Locked entry inside [`VersionLockFile`] binding a finalized version to its date and hashes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionLockEntry {
    /// Pinned ISO-8601 UTC date (`YYYY-MM-DD`).
    pub date: String,
    /// Hex SHA-256 of the primary source document at finalization.
    pub source_sha256: String,
    /// Optional hex SHA-256 digest of sorted referenced external assets and included files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assets_sha256: Option<String>,
}

/// Deterministic version lockfile (`<doc>.sculta-lock.json`) preventing silent mutation
/// of finalized versions and locking `datetime.today()` / PDF timestamps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionLockFile {
    /// Lockfile schema version (must equal [`LOCK_SCHEMA_VERSION`]).
    pub schema_version: String,
    /// Tool identifier that owns this lockfile (e.g., `"sculta-doc"`).
    pub tool: String,
    /// Map of finalized version string -> locked date + provenance hashes.
    #[serde(default)]
    pub versions: BTreeMap<String, VersionLockEntry>,
}

impl VersionLockFile {
    /// Creates an empty version lockfile owned by `tool`.
    #[must_use]
    pub fn new(tool: impl Into<String>) -> Self {
        Self {
            schema_version: String::from(LOCK_SCHEMA_VERSION),
            tool: tool.into(),
            versions: BTreeMap::new(),
        }
    }

    /// Validates lockfile schema version, tool identity, and every locked version entry.
    pub fn validate(&self) -> Result<(), MetaError> {
        if self.schema_version != LOCK_SCHEMA_VERSION {
            return Err(MetaError::InvalidSchema(format!(
                "unsupported lock schema_version `{}`, expected `{LOCK_SCHEMA_VERSION}`",
                self.schema_version
            )));
        }
        if self.tool.trim().is_empty() {
            return Err(MetaError::InvalidSchema(String::from(
                "lockfile tool must not be empty",
            )));
        }
        for (version, entry) in &self.versions {
            if version.trim().is_empty() {
                return Err(MetaError::InvalidSchema(String::from(
                    "locked version key must not be empty",
                )));
            }
            if entry.date.trim().is_empty() {
                return Err(MetaError::InvalidSchema(format!(
                    "locked version `{version}` must specify a non-empty date"
                )));
            }
            if entry.source_sha256.trim().is_empty() {
                return Err(MetaError::InvalidSchema(format!(
                    "locked version `{version}` must specify a non-empty source_sha256"
                )));
            }
        }
        Ok(())
    }

    /// Parses and validates a `.sculta-lock.json` payload from JSON text.
    pub fn from_json_str(raw: &str) -> Result<Self, MetaError> {
        let parsed: Self = serde_json::from_str(raw)?;
        parsed.validate()?;
        Ok(parsed)
    }

    /// Validates and serializes this lockfile as pretty JSON with a trailing newline.
    pub fn to_json_string(&self) -> Result<String, MetaError> {
        self.validate()?;
        let mut json = serde_json::to_string_pretty(self)?;
        json.push('\n');
        Ok(json)
    }

    /// Reads and validates a `.sculta-lock.json` file from `path`.
    #[cfg(feature = "native")]
    pub fn read_from_path(path: &Path) -> Result<Self, MetaError> {
        let raw = fs::read_to_string(path)?;
        Self::from_json_str(&raw)
    }

    /// Validates and writes this lockfile to `path` as pretty JSON with trailing newline.
    #[cfg(feature = "native")]
    pub fn write_to_path(&self, path: &Path) -> Result<(), MetaError> {
        let json = self.to_json_string()?;
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, json)?;
        Ok(())
    }

    /// Records `version` as finalized with `entry`.
    ///
    /// Idempotent when re-finalizing an identical `(date, source_sha256, assets_sha256)` entry,
    /// and rejects silently overwriting an existing finalized version with different content.
    pub fn record_finalized(
        &mut self,
        version: &str,
        entry: VersionLockEntry,
    ) -> Result<(), MetaError> {
        let ver = version.trim();
        if ver.is_empty() {
            return Err(MetaError::InvalidSchema(String::from(
                "version must not be empty when finalizing",
            )));
        }
        if entry.date.trim().is_empty() || entry.source_sha256.trim().is_empty() {
            return Err(MetaError::InvalidSchema(format!(
                "finalized version `{ver}` requires non-empty date and source_sha256"
            )));
        }
        if let Some(existing) = self.versions.get(ver) {
            if existing == &entry {
                return Ok(());
            }
            return Err(MetaError::InvalidSchema(format!(
                "Version `{ver}` is already finalized in lockfile (locked on {}); bump `version` for new edits.",
                existing.date
            )));
        }
        self.versions.insert(ver.to_owned(), entry);
        Ok(())
    }

    /// Verifies active document metadata and provenance hashes against any finalized entry for `version`.
    pub fn verify_against(
        &self,
        version: &str,
        status: &str,
        explicit_date: Option<&str>,
        source_sha256: &str,
        assets_sha256: Option<&str>,
    ) -> Result<Option<&VersionLockEntry>, String> {
        let Some(entry) = self.versions.get(version) else {
            return Ok(None);
        };

        if status != "final" {
            return Err(format!(
                "Version `{version}` is already finalized in lockfile (locked on {}); bump `version` for a new draft.",
                entry.date
            ));
        }

        if let Some(date) = explicit_date
            && date != entry.date
        {
            return Err(format!(
                "Version `{version}` is finalized with locked date `{}`, but source specifies `{date}`; bump `version` to change date.",
                entry.date
            ));
        }

        if entry.source_sha256 != source_sha256 || entry.assets_sha256.as_deref() != assets_sha256 {
            return Err(format!(
                "Version `{version}` is finalized (locked on {}) and its source or referenced assets changed; bump `version` and set status: \"draft\" to make edits.",
                entry.date
            ));
        }

        Ok(Some(entry))
    }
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
    /// Optional version and date-lock provenance for deterministic rebuilds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_version: Option<VersionMeta>,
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

    /// Parses and validates a `.sculta-meta.json` payload from JSON text.
    pub fn from_json_str(raw: &str) -> Result<Self, MetaError> {
        let parsed: Self = serde_json::from_str(raw)?;
        parsed.validate()?;
        Ok(parsed)
    }

    /// Validates and serializes this sidecar as pretty JSON with a trailing newline.
    pub fn to_json_string(&self) -> Result<String, MetaError> {
        self.validate()?;
        let mut json = serde_json::to_string_pretty(self)?;
        json.push('\n');
        Ok(json)
    }

    /// Reads and validates a `.sculta-meta.json` file from `path`.
    #[cfg(feature = "native")]
    pub fn read_from_path(path: &Path) -> Result<Self, MetaError> {
        let raw = fs::read_to_string(path)?;
        Self::from_json_str(&raw)
    }

    /// Validates `meta` and writes `<artifact_path>.sculta-meta.json`.
    #[cfg(feature = "native")]
    pub fn write_for_artifact(artifact_path: &Path, meta: &Self) -> Result<PathBuf, MetaError> {
        let json = meta.to_json_string()?;
        let sidecar_path = sidecar_path_for(artifact_path);
        fs::write(&sidecar_path, json)?;
        Ok(sidecar_path)
    }
}

/// Verification status for a quantitative figure QA gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QaGateStatus {
    /// Gate passed after checking the rendered output.
    #[serde(rename = "PASS")]
    Pass,
    /// Gate failed one or more required checks.
    #[serde(rename = "FAIL")]
    Fail,
    /// Gate has not been verified against rendered output.
    #[serde(rename = "NOT_VERIFIED")]
    NotVerified,
}

/// QA gate status triplet recorded inside [`FigureContract`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QaGates {
    /// Numerical/structural data-to-geometry check status.
    pub data_geometry: QaGateStatus,
    /// Delivery-size and perceptual visual check status.
    pub visual: QaGateStatus,
    /// Format and vector/raster layer integrity check status.
    pub formats: QaGateStatus,
}

/// Standalone quantitative figure provenance and QA contract (`docs/08-viz-tufte-and-web-plan.md` §2.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FigureContract {
    /// Measurement units for quantitative axes or values.
    pub units: String,
    /// Named denominators or sample counts (must be finite and non-negative).
    #[serde(default)]
    pub denominators: BTreeMap<String, f64>,
    /// Scale family identifier (e.g., `"linear_zero_base"`).
    pub scale_type: String,
    /// Optional uncertainty definition (e.g., `"p50_p95_empirical_quantiles"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uncertainty_def: Option<String>,
    /// Optional missing-observation policy (e.g., `"break_gap_and_flag"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_policy: Option<String>,
    /// Optional hex SHA-256 of the frozen source dataset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_data_sha256: Option<String>,
    /// Layers rendered as pure vector geometry.
    #[serde(default)]
    pub vector_layers: Vec<String>,
    /// Layers rendered as rasterized buffers.
    #[serde(default)]
    pub raster_layers: Vec<String>,
    /// Optional accessible alternative text description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alt_text: Option<String>,
    /// Verification status for data/geometry, visual, and format QA gates.
    pub qa_gates: QaGates,
}

impl FigureContract {
    /// Validates non-empty `units` and `scale_type`, finite non-negative non-`-0.0`
    /// denominators, optional 64-hex `source_data_sha256`, non-blank `alt_text`, and
    /// disjoint `vector_layers`/`raster_layers`.
    pub fn validate(&self) -> Result<(), MetaError> {
        if self.units.trim().is_empty() {
            return Err(MetaError::InvalidSchema(String::from(
                "figure_contract.units must not be empty",
            )));
        }
        if self.scale_type.trim().is_empty() {
            return Err(MetaError::InvalidSchema(String::from(
                "figure_contract.scale_type must not be empty",
            )));
        }
        for (name, value) in &self.denominators {
            if !value.is_finite() || value.is_sign_negative() {
                return Err(MetaError::InvalidSchema(format!(
                    "figure_contract.denominators[{name}] must be finite and non-negative"
                )));
            }
        }
        if let Some(hash) = &self.source_data_sha256
            && (hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(MetaError::InvalidSchema(String::from(
                "figure_contract.source_data_sha256 must be exactly 64 hexadecimal characters",
            )));
        }
        if let Some(alt) = &self.alt_text
            && alt.trim().is_empty()
        {
            return Err(MetaError::InvalidSchema(String::from(
                "figure_contract.alt_text must not be blank when provided",
            )));
        }
        for layer in &self.vector_layers {
            if self.raster_layers.contains(layer) {
                return Err(MetaError::InvalidSchema(format!(
                    "figure_contract layer `{layer}` cannot be listed as both vector and raster"
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;

    use super::{
        BoundsMeta, FigureContract, LOCK_SCHEMA_VERSION, LOCK_SUFFIX, MetaError, ProducerMeta,
        QaGateStatus, QaGates, SCHEMA_VERSION, SIDECAR_SUFFIX, ScultaMeta, SemanticAnchor,
        VersionLockEntry, VersionLockFile, VersionMeta, lock_path_for, sha256_hex,
        sidecar_path_for,
    };

    fn sample_meta() -> ScultaMeta {
        let mut anchors = BTreeMap::new();
        anchors.insert(
            String::from("title_slide"),
            SemanticAnchor {
                bbox: [0.0, 0.0, 960.0, 540.0],
                center: Some([480.0, 270.0]),
                ports: BTreeMap::new(),
            },
        );

        ScultaMeta {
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
            document_version: Some(VersionMeta {
                version: String::from("1.0.0"),
                status: String::from("final"),
                date: String::from("2026-12-17"),
                finalized: true,
            }),
        }
    }

    #[test]
    fn sidecar_path_and_sha256_match_spec() {
        assert_eq!(SCHEMA_VERSION, "1.0");
        assert_eq!(LOCK_SCHEMA_VERSION, "1.0");
        assert_eq!(SIDECAR_SUFFIX, ".sculta-meta.json");
        assert_eq!(LOCK_SUFFIX, ".sculta-lock.json");
        assert_eq!(
            sidecar_path_for(Path::new("architecture.svg")),
            Path::new("architecture.svg.sculta-meta.json")
        );
        assert_eq!(
            lock_path_for(Path::new("deck.typ")),
            Path::new("deck.typ.sculta-lock.json")
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn pure_memory_meta_and_lockfile_json_roundtrip() {
        let meta = sample_meta();
        let json = meta.to_json_string().expect("serialize ScultaMeta");
        assert!(json.ends_with('\n'));
        let parsed = ScultaMeta::from_json_str(&json).expect("parse ScultaMeta");
        assert_eq!(parsed, meta);

        let mut bad_meta = meta;
        bad_meta.schema_version = String::from("2.0");
        assert!(matches!(
            bad_meta.to_json_string(),
            Err(MetaError::InvalidSchema(_))
        ));

        let mut lock = VersionLockFile::new("sculta-doc");
        lock.record_finalized(
            "1.0.0",
            VersionLockEntry {
                date: String::from("2026-12-17"),
                source_sha256: sha256_hex(b"v1 source"),
                assets_sha256: None,
            },
        )
        .expect("record finalized version");
        let lock_json = lock.to_json_string().expect("serialize VersionLockFile");
        assert!(lock_json.ends_with('\n'));
        let parsed_lock =
            VersionLockFile::from_json_str(&lock_json).expect("parse VersionLockFile");
        assert_eq!(parsed_lock, lock);

        let mut bad_lock = lock;
        bad_lock.schema_version = String::from("9.9");
        assert!(matches!(
            bad_lock.to_json_string(),
            Err(MetaError::InvalidSchema(_))
        ));
    }

    #[test]
    fn figure_contract_serde_and_validation() {
        let contract = FigureContract {
            units: String::from("ms"),
            denominators: BTreeMap::from([
                (String::from("n_tasks"), 20.0),
                (String::from("warm_runs_per_task"), 5.0),
            ]),
            scale_type: String::from("linear_zero_base"),
            uncertainty_def: Some(String::from("p50_p95_empirical_quantiles")),
            missing_policy: Some(String::from("break_gap_and_flag")),
            source_data_sha256: Some(sha256_hex(b"dataset")),
            vector_layers: vec![String::from("axes"), String::from("intervals")],
            raster_layers: Vec::new(),
            alt_text: Some(String::from(
                "Warm median and p95 latency dot-interval plot.",
            )),
            qa_gates: QaGates {
                data_geometry: QaGateStatus::Pass,
                visual: QaGateStatus::Fail,
                formats: QaGateStatus::NotVerified,
            },
        };
        contract.validate().expect("valid figure contract");

        let value = serde_json::to_value(&contract).expect("serialize FigureContract");
        assert_eq!(value["qa_gates"]["data_geometry"], "PASS");
        assert_eq!(value["qa_gates"]["visual"], "FAIL");
        assert_eq!(value["qa_gates"]["formats"], "NOT_VERIFIED");

        let roundtrip: FigureContract =
            serde_json::from_value(value).expect("deserialize FigureContract");
        assert_eq!(roundtrip, contract);

        let minimal = FigureContract {
            units: String::from("pt"),
            denominators: BTreeMap::new(),
            scale_type: String::from("linear"),
            uncertainty_def: None,
            missing_policy: None,
            source_data_sha256: None,
            vector_layers: Vec::new(),
            raster_layers: Vec::new(),
            alt_text: None,
            qa_gates: QaGates {
                data_geometry: QaGateStatus::NotVerified,
                visual: QaGateStatus::NotVerified,
                formats: QaGateStatus::NotVerified,
            },
        };
        let min_value = serde_json::to_value(&minimal).expect("serialize minimal FigureContract");
        assert!(min_value.get("uncertainty_def").is_none());
        assert!(min_value.get("missing_policy").is_none());
        assert!(min_value.get("source_data_sha256").is_none());
        assert!(min_value.get("alt_text").is_none());

        let mut bad_units = minimal.clone();
        bad_units.units = String::from("   ");
        assert!(matches!(
            bad_units.validate(),
            Err(MetaError::InvalidSchema(_))
        ));

        let mut bad_scale = minimal.clone();
        bad_scale.scale_type = String::new();
        assert!(matches!(
            bad_scale.validate(),
            Err(MetaError::InvalidSchema(_))
        ));

        let mut nan_denom = minimal.clone();
        nan_denom.denominators.insert(String::from("n"), f64::NAN);
        assert!(matches!(
            nan_denom.validate(),
            Err(MetaError::InvalidSchema(_))
        ));

        let mut neg_denom = minimal.clone();
        neg_denom.denominators.insert(String::from("n"), -1.0);
        assert!(matches!(
            neg_denom.validate(),
            Err(MetaError::InvalidSchema(_))
        ));

        let mut inf_denom = minimal.clone();
        inf_denom
            .denominators
            .insert(String::from("n"), f64::INFINITY);
        assert!(matches!(
            inf_denom.validate(),
            Err(MetaError::InvalidSchema(_))
        ));

        let mut neg_zero = minimal.clone();
        neg_zero.denominators.insert(String::from("n"), -0.0);
        assert!(matches!(
            neg_zero.validate(),
            Err(MetaError::InvalidSchema(_))
        ));

        let mut bad_hash = minimal.clone();
        bad_hash.source_data_sha256 = Some(String::from("9f86d081"));
        assert!(matches!(
            bad_hash.validate(),
            Err(MetaError::InvalidSchema(_))
        ));

        let mut bad_alt = minimal.clone();
        bad_alt.alt_text = Some(String::from("   "));
        assert!(matches!(
            bad_alt.validate(),
            Err(MetaError::InvalidSchema(_))
        ));

        let mut overlap = minimal;
        overlap.vector_layers = vec![String::from("points")];
        overlap.raster_layers = vec![String::from("points")];
        assert!(matches!(
            overlap.validate(),
            Err(MetaError::InvalidSchema(_))
        ));
    }

    #[cfg(feature = "native")]
    #[test]
    fn roundtrip_write_and_read_validation() {
        let dir = std::env::temp_dir().join("sculta_meta_roundtrip_test");
        std::fs::create_dir_all(&dir).unwrap();
        let artifact = dir.join("deck.pdf");

        let meta = sample_meta();

        let sidecar = ScultaMeta::write_for_artifact(&artifact, &meta).unwrap();
        let loaded = ScultaMeta::read_from_path(&sidecar).unwrap();
        assert_eq!(loaded, meta);

        let mut bad = meta;
        bad.schema_version = String::from("2.0");
        assert!(matches!(bad.validate(), Err(MetaError::InvalidSchema(_))));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "native")]
    #[test]
    fn version_lockfile_roundtrip_idempotence_and_drift_rejection() {
        let dir = std::env::temp_dir().join("sculta_meta_lockfile_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let lock_path = lock_path_for(&dir.join("deck.typ"));

        let mut lock = VersionLockFile::new("sculta-doc");
        let entry = VersionLockEntry {
            date: String::from("2026-12-17"),
            source_sha256: sha256_hex(b"v1 source"),
            assets_sha256: Some(sha256_hex(b"chart.svg:abc")),
        };

        lock.record_finalized("1.0.0", entry.clone()).unwrap();
        // Idempotent finalize with identical entry succeeds.
        lock.record_finalized("1.0.0", entry.clone()).unwrap();

        // Conflict on date/hash for already-finalized version is rejected.
        let mut modified = entry.clone();
        modified.source_sha256 = sha256_hex(b"mutated");
        assert!(matches!(
            lock.record_finalized("1.0.0", modified),
            Err(MetaError::InvalidSchema(_))
        ));

        lock.write_to_path(&lock_path).unwrap();
        let loaded = VersionLockFile::read_from_path(&lock_path).unwrap();
        assert_eq!(loaded, lock);

        // Clean verification returns locked entry.
        assert_eq!(
            loaded
                .verify_against(
                    "1.0.0",
                    "final",
                    Some("2026-12-17"),
                    &entry.source_sha256,
                    entry.assets_sha256.as_deref(),
                )
                .unwrap(),
            Some(&entry)
        );

        // Draft on already finalized version is rejected.
        assert!(
            loaded
                .verify_against(
                    "1.0.0",
                    "draft",
                    Some("2026-12-17"),
                    &entry.source_sha256,
                    entry.assets_sha256.as_deref(),
                )
                .is_err()
        );

        // Date mismatch is rejected.
        assert!(
            loaded
                .verify_against(
                    "1.0.0",
                    "final",
                    Some("2026-12-18"),
                    &entry.source_sha256,
                    entry.assets_sha256.as_deref(),
                )
                .is_err()
        );

        // Source or asset drift is rejected.
        assert!(
            loaded
                .verify_against(
                    "1.0.0",
                    "final",
                    Some("2026-12-17"),
                    &sha256_hex(b"edited"),
                    entry.assets_sha256.as_deref(),
                )
                .is_err()
        );
        assert!(
            loaded
                .verify_against(
                    "1.0.0",
                    "final",
                    Some("2026-12-17"),
                    &entry.source_sha256,
                    Some(&sha256_hex(b"changed_asset")),
                )
                .is_err()
        );

        // Bumped version passes cleanly until finalized.
        assert_eq!(
            loaded
                .verify_against(
                    "1.0.1",
                    "draft",
                    None,
                    &sha256_hex(b"edited"),
                    entry.assets_sha256.as_deref(),
                )
                .unwrap(),
            None
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
