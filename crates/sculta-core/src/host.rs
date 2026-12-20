//! Host environment abstractions for virtual asset loading and UTC/monotonic clocks.
//!
//! Pure-memory implementations ([`MemoryAssetStore`], [`FixedClock`]) compile on
//! `wasm32-unknown-unknown` with `--no-default-features`. Filesystem and system
//! clock implementations ([`FsAssetStore`], [`SystemClock`]) require the `native` feature.

use std::collections::BTreeMap;
use std::fmt;

/// Errors returned by [`AssetStore`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetError {
    /// Requested virtual path was not found in the asset store.
    NotFound(String),
    /// Requested path escaped or violated the store root boundary.
    OutsideRoot(String),
    /// Underlying I/O or UTF-8 decoding failure.
    Io(String),
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(path) => write!(f, "asset not found: {path}"),
            Self::OutsideRoot(path) => write!(f, "asset path outside root: {path}"),
            Self::Io(msg) => write!(f, "asset I/O error: {msg}"),
        }
    }
}

impl std::error::Error for AssetError {}

/// Validates and normalizes a relative virtual asset path.
///
/// Rejects empty paths, leading `/` or `\`, Windows drive prefixes (e.g. `C:`),
/// NUL bytes, and any `..` traversal segment with [`AssetError::OutsideRoot`].
/// Normalizes backslashes to `/` and drops `.` and duplicate `/` segments.
pub fn normalize_rel_path(rel_path: &str) -> Result<String, AssetError> {
    if rel_path.is_empty()
        || rel_path.contains('\0')
        || rel_path.starts_with('/')
        || rel_path.starts_with('\\')
    {
        return Err(AssetError::OutsideRoot(rel_path.to_owned()));
    }

    let bytes = rel_path.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(AssetError::OutsideRoot(rel_path.to_owned()));
    }

    let mut parts = Vec::new();
    for segment in rel_path.split(['/', '\\']) {
        match segment {
            "" | "." => continue,
            ".." => return Err(AssetError::OutsideRoot(rel_path.to_owned())),
            other => parts.push(other),
        }
    }

    if parts.is_empty() {
        return Err(AssetError::OutsideRoot(rel_path.to_owned()));
    }

    Ok(parts.join("/"))
}

/// Read-only virtual asset lookup shared between native and WASM hosts.
pub trait AssetStore {
    /// Reads raw bytes for a relative path inside the store root.
    fn read_bytes(&self, rel_path: &str) -> Result<Vec<u8>, AssetError>;

    /// Reads `<artifact_rel_path>.sculta-meta.json` if present.
    ///
    /// Maps [`AssetError::NotFound`] to `Ok(None)` and invalid UTF-8 to [`AssetError::Io`].
    fn read_sidecar_json(&self, artifact_rel_path: &str) -> Result<Option<String>, AssetError> {
        let sidecar_path = format!("{artifact_rel_path}.sculta-meta.json");
        match self.read_bytes(&sidecar_path) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|err| AssetError::Io(format!("invalid UTF-8 in {sidecar_path}: {err}"))),
            Err(AssetError::NotFound(_)) => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Returns sorted relative paths known to the store (empty if unsupported).
    fn list_paths(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Pure-memory [`AssetStore`] backed by a sorted `BTreeMap`.
#[derive(Debug, Clone, Default)]
pub struct MemoryAssetStore {
    files: BTreeMap<String, Vec<u8>>,
}

impl MemoryAssetStore {
    /// Creates an empty in-memory asset store.
    #[must_use]
    pub fn new() -> Self {
        Self {
            files: BTreeMap::new(),
        }
    }

    /// Inserts or replaces bytes at a validated relative path.
    pub fn insert(&mut self, rel_path: &str, bytes: Vec<u8>) -> Result<(), AssetError> {
        let key = normalize_rel_path(rel_path)?;
        self.files.insert(key, bytes);
        Ok(())
    }
}

impl AssetStore for MemoryAssetStore {
    fn read_bytes(&self, rel_path: &str) -> Result<Vec<u8>, AssetError> {
        let key = normalize_rel_path(rel_path)?;
        self.files
            .get(&key)
            .cloned()
            .ok_or(AssetError::NotFound(key))
    }

    fn list_paths(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }
}

/// Root-jailed filesystem [`AssetStore`].
///
/// Requires the `native` feature.
#[cfg(feature = "native")]
#[derive(Debug, Clone)]
pub struct FsAssetStore {
    root: std::path::PathBuf,
}

#[cfg(feature = "native")]
impl FsAssetStore {
    /// Creates a store rooted at the canonicalized path of `root`.
    pub fn new(root: impl Into<std::path::PathBuf>) -> Result<Self, AssetError> {
        let raw = root.into();
        let canonical = std::fs::canonicalize(&raw).map_err(|err| {
            AssetError::Io(format!(
                "failed to canonicalize root {}: {err}",
                raw.display()
            ))
        })?;
        Ok(Self { root: canonical })
    }
}

#[cfg(feature = "native")]
impl AssetStore for FsAssetStore {
    fn read_bytes(&self, rel_path: &str) -> Result<Vec<u8>, AssetError> {
        let normalized = normalize_rel_path(rel_path)?;
        let mut candidate = self.root.clone();
        for segment in normalized.split('/') {
            candidate.push(segment);
        }

        let canonical = std::fs::canonicalize(&candidate).map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                AssetError::NotFound(normalized.clone())
            } else {
                AssetError::Io(format!("failed to resolve {normalized}: {err}"))
            }
        })?;

        if !canonical.starts_with(&self.root) {
            return Err(AssetError::OutsideRoot(normalized));
        }

        std::fs::read(&canonical).map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                AssetError::NotFound(normalized)
            } else {
                AssetError::Io(format!("failed to read {normalized}: {err}"))
            }
        })
    }
}

/// Injectable UTC date and optional monotonic elapsed-time provider.
pub trait Clock {
    /// Returns the UTC calendar date formatted as ISO-8601 `YYYY-MM-DD`.
    fn utc_date(&self) -> String;

    /// Returns elapsed milliseconds since clock creation, or `None` when deterministic.
    fn elapsed_ms(&self) -> Option<u64>;
}

/// Deterministic [`Clock`] returning a fixed ISO-8601 date and `None` elapsed time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixedClock {
    date: String,
}

impl FixedClock {
    /// Creates a fixed clock returning `date` (`YYYY-MM-DD`).
    #[must_use]
    pub fn new(date: impl Into<String>) -> Self {
        Self { date: date.into() }
    }
}

impl Clock for FixedClock {
    fn utc_date(&self) -> String {
        self.date.clone()
    }

    fn elapsed_ms(&self) -> Option<u64> {
        None
    }
}

/// Converts days since the Unix epoch (`1970-01-01` = `0`) to proleptic Gregorian `(year, month, day)`.
///
/// Uses Howard Hinnant's `civil_from_days` integer algorithm.
#[cfg(any(feature = "native", test))]
fn civil_from_days(days_since_unix_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_unix_epoch + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}

/// System-backed [`Clock`] using `SystemTime` UTC date and `Instant` elapsed duration.
///
/// Requires the `native` feature.
#[cfg(feature = "native")]
#[derive(Debug, Clone)]
pub struct SystemClock {
    started: std::time::Instant,
}

#[cfg(feature = "native")]
impl SystemClock {
    /// Creates a system clock anchored at the current monotonic instant.
    #[must_use]
    pub fn new() -> Self {
        Self {
            started: std::time::Instant::now(),
        }
    }
}

#[cfg(feature = "native")]
impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "native")]
impl Clock for SystemClock {
    fn utc_date(&self) -> String {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0_i64, |d| i64::try_from(d.as_secs()).unwrap_or(0));
        let days = secs.div_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        format!("{year:04}-{month:02}-{day:02}")
    }

    fn elapsed_ms(&self) -> Option<u64> {
        Some(u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AssetError, AssetStore, Clock, FixedClock, MemoryAssetStore, civil_from_days,
        normalize_rel_path,
    };

    #[test]
    fn normalize_rel_path_accepts_valid_and_normalizes() {
        assert_eq!(normalize_rel_path("a/b/c.svg").unwrap(), "a/b/c.svg");
        assert_eq!(normalize_rel_path("./a/b").unwrap(), "a/b");
        assert_eq!(normalize_rel_path("a\\./b//c.png").unwrap(), "a/b/c.png");
    }

    #[test]
    fn normalize_rel_path_rejects_escapes_and_invalid_forms() {
        for bad in [
            "",
            ".",
            "./",
            "/abs",
            "\\abs",
            "../escape",
            "a/../../b",
            "a/..",
            "C:/foo",
            "c:\\bar",
            "d:baz",
            "a\0b",
        ] {
            assert!(
                matches!(normalize_rel_path(bad), Err(AssetError::OutsideRoot(_))),
                "expected OutsideRoot for {bad:?}, got {:?}",
                normalize_rel_path(bad)
            );
        }
    }

    #[test]
    fn memory_asset_store_reads_sidecars_lists_and_rejects_traversal() {
        let mut store = MemoryAssetStore::new();
        store.insert("z/last.svg", b"<svg/>".to_vec()).unwrap();
        store
            .insert("./a/fig.svg.sculta-meta.json", br#"{"ok":true}"#.to_vec())
            .unwrap();
        store
            .insert("a/bad.svg.sculta-meta.json", vec![0xff, 0xfe])
            .unwrap();

        assert_eq!(
            store.list_paths(),
            vec![
                "a/bad.svg.sculta-meta.json",
                "a/fig.svg.sculta-meta.json",
                "z/last.svg"
            ]
        );
        assert_eq!(store.read_bytes("./z/last.svg").unwrap(), b"<svg/>");
        assert_eq!(
            store.read_bytes("missing.svg"),
            Err(AssetError::NotFound("missing.svg".to_owned()))
        );
        assert_eq!(
            store.read_sidecar_json("a/fig.svg").unwrap().as_deref(),
            Some(r#"{"ok":true}"#)
        );
        assert_eq!(store.read_sidecar_json("z/last.svg").unwrap(), None);
        assert!(matches!(
            store.read_sidecar_json("a/bad.svg"),
            Err(AssetError::Io(_))
        ));
        assert!(matches!(
            store.read_bytes("../secret"),
            Err(AssetError::OutsideRoot(_))
        ));
        assert!(matches!(
            store.insert("../secret", vec![]),
            Err(AssetError::OutsideRoot(_))
        ));
    }

    #[test]
    fn fixed_clock_is_deterministic() {
        let clock = FixedClock::new("2026-12-20");
        assert_eq!(clock.utc_date(), "2026-12-20");
        assert_eq!(clock.elapsed_ms(), None);
    }

    #[test]
    fn civil_from_days_matches_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        assert_eq!(civil_from_days(20_807), (2026, 12, 20));
    }

    #[cfg(feature = "native")]
    #[test]
    fn system_clock_returns_iso_date_and_elapsed_ms() {
        let clock = super::SystemClock::new();
        let date = clock.utc_date();
        let bytes = date.as_bytes();
        assert_eq!(bytes.len(), 10, "unexpected date format: {date}");
        assert_eq!(bytes[4], b'-');
        assert_eq!(bytes[7], b'-');
        let year: i32 = date[0..4].parse().unwrap();
        let month: u32 = date[5..7].parse().unwrap();
        let day: u32 = date[8..10].parse().unwrap();
        assert!(year >= 2025, "unexpected year: {year}");
        assert!((1..=12).contains(&month), "unexpected month: {month}");
        assert!((1..=31).contains(&day), "unexpected day: {day}");
        assert!(clock.elapsed_ms().is_some());
    }

    #[cfg(feature = "native")]
    mod fs_tests {
        use std::path::PathBuf;
        use std::sync::atomic::{AtomicU64, Ordering};

        use super::super::{AssetError, AssetStore, FsAssetStore};

        static COUNTER: AtomicU64 = AtomicU64::new(0);

        struct TempDir(PathBuf);

        impl TempDir {
            fn new(prefix: &str) -> Self {
                let id = COUNTER.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!(
                    "sculta-core-host-{prefix}-{}-{id}",
                    std::process::id()
                ));
                let _ = std::fs::remove_dir_all(&path);
                std::fs::create_dir_all(&path).unwrap();
                Self(path)
            }
        }

        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        #[test]
        fn fs_asset_store_reads_handles_missing_and_blocks_escapes() {
            let root = TempDir::new("root");
            let outside = TempDir::new("outside");

            let nested = root.0.join("sub");
            std::fs::create_dir_all(&nested).unwrap();
            std::fs::write(nested.join("fig.svg"), b"<svg/>").unwrap();
            std::fs::write(
                nested.join("fig.svg.sculta-meta.json"),
                br#"{"schema_version":"1.0"}"#,
            )
            .unwrap();
            std::fs::write(outside.0.join("secret.txt"), b"nope").unwrap();

            let store = FsAssetStore::new(&root.0).unwrap();
            assert_eq!(store.read_bytes("./sub/fig.svg").unwrap(), b"<svg/>");
            assert_eq!(
                store.read_sidecar_json("sub/fig.svg").unwrap().as_deref(),
                Some(r#"{"schema_version":"1.0"}"#)
            );
            assert_eq!(store.read_sidecar_json("sub/missing.svg").unwrap(), None);
            assert!(matches!(
                store.read_bytes("sub/missing.svg"),
                Err(AssetError::NotFound(_))
            ));
            assert!(matches!(
                store.read_bytes("../outside/secret.txt"),
                Err(AssetError::OutsideRoot(_))
            ));

            #[cfg(unix)]
            {
                let link = root.0.join("escape-link");
                std::os::unix::fs::symlink(outside.0.join("secret.txt"), &link).unwrap();
                assert!(matches!(
                    store.read_bytes("escape-link"),
                    Err(AssetError::OutsideRoot(_))
                ));
            }
        }
    }
}
