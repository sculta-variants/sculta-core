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

fn has_windows_drive_prefix(segment: &str) -> bool {
    let bytes = segment.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Validates and normalizes a relative virtual asset path.
///
/// Rejects empty paths, leading `/` or `\`, Windows drive prefixes (e.g. `C:` in any
/// path component), NUL bytes, and any `..` traversal segment with
/// [`AssetError::OutsideRoot`]. Normalizes backslashes to `/` and drops `.` and
/// duplicate `/` segments.
pub fn normalize_rel_path(rel_path: &str) -> Result<String, AssetError> {
    if rel_path.is_empty()
        || rel_path.contains('\0')
        || rel_path.starts_with('/')
        || rel_path.starts_with('\\')
    {
        return Err(AssetError::OutsideRoot(rel_path.to_owned()));
    }

    let mut parts = Vec::new();
    for segment in rel_path.split(['/', '\\']) {
        match segment {
            "" | "." => continue,
            ".." => return Err(AssetError::OutsideRoot(rel_path.to_owned())),
            other if has_windows_drive_prefix(other) => {
                return Err(AssetError::OutsideRoot(rel_path.to_owned()));
            }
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
    /// Normalizes and validates `artifact_rel_path` before appending the sidecar
    /// suffix, maps [`AssetError::NotFound`] to `Ok(None)`, and maps invalid UTF-8
    /// to [`AssetError::Io`].
    fn read_sidecar_json(&self, artifact_rel_path: &str) -> Result<Option<String>, AssetError> {
        let normalized = normalize_rel_path(artifact_rel_path)?;
        let sidecar_path = format!("{normalized}.sculta-meta.json");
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
/// On Unix, holds an open directory descriptor and traverses each path segment with
/// `openat` + `O_NOFOLLOW`, binding containment directly to the opened file handle
/// without a check-then-read symlink race. On non-Unix targets, falls back to
/// canonicalized path prefix verification (which is vulnerable to concurrent symlink
/// replacement between canonicalization and read).
///
/// Requires the `native` feature.
#[cfg(all(feature = "native", unix))]
#[derive(Debug, Clone)]
pub struct FsAssetStore {
    root_fd: std::sync::Arc<std::os::fd::OwnedFd>,
}

#[cfg(all(feature = "native", unix))]
impl FsAssetStore {
    /// Opens `root` as a directory descriptor anchoring all subsequent relative reads.
    pub fn new(root: impl Into<std::path::PathBuf>) -> Result<Self, AssetError> {
        use std::ffi::CString;
        use std::os::fd::{FromRawFd, OwnedFd};
        use std::os::unix::ffi::OsStrExt;

        let raw = root.into();
        let c_root = CString::new(raw.as_os_str().as_bytes())
            .map_err(|err| AssetError::Io(format!("root path contains NUL byte: {err}")))?;
        let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC;
        // SAFETY: `c_root` is a valid NUL-terminated path string.
        let fd = unsafe { libc::open(c_root.as_ptr(), flags) };
        if fd < 0 {
            let err = std::io::Error::last_os_error();
            return Err(AssetError::Io(format!(
                "failed to open root directory {}: {err}",
                raw.display()
            )));
        }
        // SAFETY: `open` returned a valid, newly owned file descriptor.
        let owned = unsafe { OwnedFd::from_raw_fd(fd) };
        Ok(Self {
            root_fd: std::sync::Arc::new(owned),
        })
    }
}

#[cfg(all(feature = "native", unix))]
fn is_symlink_at(dir_fd: std::os::fd::RawFd, name: &std::ffi::CStr) -> bool {
    let mut stat_buf = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: `dir_fd` is an open directory descriptor, `name` is NUL-terminated, and `stat_buf`
    // is a valid writable output buffer.
    let rc = unsafe {
        libc::fstatat(
            dir_fd,
            name.as_ptr(),
            stat_buf.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if rc != 0 {
        return false;
    }
    // SAFETY: `fstatat` succeeded and initialized `stat_buf`.
    let stat = unsafe { stat_buf.assume_init() };
    (stat.st_mode & libc::S_IFMT) == libc::S_IFLNK
}

#[cfg(all(feature = "native", unix))]
fn open_segment_nofollow(
    dir_fd: std::os::fd::RawFd,
    segment: &str,
    is_final: bool,
    normalized: &str,
) -> Result<std::os::fd::OwnedFd, AssetError> {
    use std::ffi::CString;
    use std::os::fd::{FromRawFd, OwnedFd};

    let c_seg =
        CString::new(segment).map_err(|_| AssetError::OutsideRoot(normalized.to_owned()))?;
    let flags = if is_final {
        libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK
    } else {
        libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC
    };

    // SAFETY: `dir_fd` is a valid open directory descriptor and `c_seg` is NUL-terminated.
    let fd = unsafe { libc::openat(dir_fd, c_seg.as_ptr(), flags) };
    if fd < 0 {
        let err = std::io::Error::last_os_error();
        let errno = err.raw_os_error();
        if errno == Some(libc::ELOOP) {
            return Err(AssetError::OutsideRoot(normalized.to_owned()));
        }
        if errno == Some(libc::ENOENT) {
            return Err(AssetError::NotFound(normalized.to_owned()));
        }
        // On macOS/BSD, `openat` with `O_DIRECTORY | O_NOFOLLOW` on a symlink returns `ENOTDIR`
        // instead of `ELOOP`; disambiguate symlinks via `fstatat(..., AT_SYMLINK_NOFOLLOW)`.
        if !is_final && errno == Some(libc::ENOTDIR) && is_symlink_at(dir_fd, &c_seg) {
            return Err(AssetError::OutsideRoot(normalized.to_owned()));
        }
        return Err(AssetError::Io(format!(
            "failed to open {normalized}: {err}"
        )));
    }

    // SAFETY: `openat` returned a valid, newly owned file descriptor.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

#[cfg(all(feature = "native", unix))]
impl AssetStore for FsAssetStore {
    fn read_bytes(&self, rel_path: &str) -> Result<Vec<u8>, AssetError> {
        use std::io::Read;
        use std::os::fd::AsRawFd;

        let normalized = normalize_rel_path(rel_path)?;
        let segments: Vec<&str> = normalized.split('/').collect();
        let mut current_owned: Option<std::os::fd::OwnedFd> = None;

        for (idx, segment) in segments.iter().enumerate() {
            let is_final = idx + 1 == segments.len();
            let dir_fd = current_owned
                .as_ref()
                .map_or_else(|| self.root_fd.as_raw_fd(), AsRawFd::as_raw_fd);
            let next_fd = open_segment_nofollow(dir_fd, segment, is_final, &normalized)?;
            current_owned = Some(next_fd);
        }

        let Some(leaf_fd) = current_owned else {
            return Err(AssetError::OutsideRoot(normalized));
        };
        let mut file = std::fs::File::from(leaf_fd);
        let meta = file
            .metadata()
            .map_err(|err| AssetError::Io(format!("failed to stat {normalized}: {err}")))?;
        if !meta.is_file() {
            return Err(AssetError::Io(format!(
                "asset path is not a regular file: {normalized}"
            )));
        }

        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)
            .map_err(|err| AssetError::Io(format!("failed to read {normalized}: {err}")))?;
        Ok(bytes)
    }
}

/// Root-jailed filesystem [`AssetStore`].
///
/// Non-Unix fallback using canonicalized path prefix checking (note: concurrent
/// symlink replacement between canonicalization and read cannot be prevented
/// without platform-specific handle-relative opens).
///
/// Requires the `native` feature.
#[cfg(all(feature = "native", not(unix)))]
#[derive(Debug, Clone)]
pub struct FsAssetStore {
    root: std::path::PathBuf,
}

#[cfg(all(feature = "native", not(unix)))]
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

#[cfg(all(feature = "native", not(unix)))]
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

#[cfg(feature = "native")]
fn system_time_to_utc_date(time: std::time::SystemTime) -> String {
    let days = match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(dur) => i64::try_from(dur.as_secs()).unwrap_or(0).div_euclid(86_400),
        Err(err) => {
            let dur = err.duration();
            let secs = i64::try_from(dur.as_secs()).unwrap_or(0);
            let signed_secs = if dur.subsec_nanos() > 0 {
                -secs - 1
            } else {
                -secs
            };
            signed_secs.div_euclid(86_400)
        }
    };
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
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
        system_time_to_utc_date(std::time::SystemTime::now())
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
    fn normalize_rel_path_accepts_valid_and_is_idempotent() {
        for (input, expected) in [
            ("a/b/c.svg", "a/b/c.svg"),
            ("./a/b", "a/b"),
            ("a\\./b//c.png", "a/b/c.png"),
        ] {
            let once = normalize_rel_path(input).unwrap();
            assert_eq!(once, expected);
            assert_eq!(normalize_rel_path(&once).unwrap(), once);
        }
    }

    #[test]
    fn normalize_rel_path_rejects_escapes_drives_and_invalid_forms() {
        for bad in [
            "",
            ".",
            "./",
            "/",
            "/abs",
            "\\abs",
            "../escape",
            "a/../../b",
            "a/..",
            "..",
            "C:/foo",
            "c:\\bar",
            "d:baz",
            "./C:/fig.svg",
            "dir/C:fig.svg",
            "a/b/D:\\x",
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
        store
            .insert(".sculta-meta.json", br#"{"root":true}"#.to_vec())
            .unwrap();

        let keys = store.list_paths();
        assert_eq!(
            keys,
            vec![
                ".sculta-meta.json",
                "a/bad.svg.sculta-meta.json",
                "a/fig.svg.sculta-meta.json",
                "z/last.svg"
            ]
        );
        // Every listed key must normalize and read back cleanly.
        for key in keys {
            assert!(store.read_bytes(&key).is_ok(), "failed to read key {key}");
        }

        assert_eq!(store.read_bytes("./z/last.svg").unwrap(), b"<svg/>");
        assert_eq!(
            store.read_bytes("missing.svg"),
            Err(AssetError::NotFound("missing.svg".to_owned()))
        );
        assert_eq!(
            store.read_sidecar_json("./a/fig.svg").unwrap().as_deref(),
            Some(r#"{"ok":true}"#)
        );
        assert_eq!(store.read_sidecar_json("z/last.svg").unwrap(), None);
        assert!(matches!(
            store.read_sidecar_json("a/bad.svg"),
            Err(AssetError::Io(_))
        ));
        for bad in ["", ".", "..", "a/..", "/", "../x", "./C:/fig.svg"] {
            assert!(
                matches!(
                    store.read_sidecar_json(bad),
                    Err(AssetError::OutsideRoot(_))
                ),
                "expected OutsideRoot for sidecar {bad:?}, got {:?}",
                store.read_sidecar_json(bad)
            );
        }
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
    fn system_time_to_utc_date_handles_pre_epoch_boundaries() {
        use std::time::{Duration, UNIX_EPOCH};

        assert_eq!(super::system_time_to_utc_date(UNIX_EPOCH), "1970-01-01");
        assert_eq!(
            super::system_time_to_utc_date(UNIX_EPOCH - Duration::from_nanos(1)),
            "1969-12-31"
        );
        assert_eq!(
            super::system_time_to_utc_date(UNIX_EPOCH - Duration::from_secs(86_400)),
            "1969-12-31"
        );
        assert_eq!(
            super::system_time_to_utc_date(
                UNIX_EPOCH - Duration::from_secs(86_400) - Duration::from_nanos(1)
            ),
            "1969-12-30"
        );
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
            let sibling_prefix = PathBuf::from(format!("{}2", root.0.display()));
            let _ = std::fs::remove_dir_all(&sibling_prefix);
            std::fs::create_dir_all(&sibling_prefix).unwrap();
            let outside = TempDir::new("outside");

            let nested = root.0.join("sub");
            std::fs::create_dir_all(&nested).unwrap();
            std::fs::write(nested.join("fig.svg"), b"<svg/>").unwrap();
            std::fs::write(
                nested.join("fig.svg.sculta-meta.json"),
                br#"{"schema_version":"1.0"}"#,
            )
            .unwrap();
            std::fs::write(root.0.join(".sculta-meta.json"), br#"{"root":true}"#).unwrap();
            std::fs::write(outside.0.join("secret.txt"), b"nope").unwrap();
            std::fs::write(sibling_prefix.join("secret.txt"), b"sibling").unwrap();

            // File as root must fail cleanly.
            assert!(matches!(
                FsAssetStore::new(nested.join("fig.svg")),
                Err(AssetError::Io(_))
            ));

            let store = FsAssetStore::new(&root.0).unwrap();
            assert_eq!(store.read_bytes("./sub/fig.svg").unwrap(), b"<svg/>");
            assert_eq!(
                store.read_sidecar_json("./sub/fig.svg").unwrap().as_deref(),
                Some(r#"{"schema_version":"1.0"}"#)
            );
            assert_eq!(store.read_sidecar_json("sub/missing.svg").unwrap(), None);
            for bad in ["", ".", "..", "sub/..", "/", "../outside/secret.txt"] {
                assert!(
                    matches!(
                        store.read_sidecar_json(bad),
                        Err(AssetError::OutsideRoot(_))
                    ),
                    "expected OutsideRoot for sidecar {bad:?}, got {:?}",
                    store.read_sidecar_json(bad)
                );
            }
            assert!(matches!(
                store.read_bytes("sub/missing.svg"),
                Err(AssetError::NotFound(_))
            ));
            assert!(matches!(store.read_bytes("sub"), Err(AssetError::Io(_))));
            assert!(matches!(
                store.read_bytes("../outside/secret.txt"),
                Err(AssetError::OutsideRoot(_))
            ));
            let sibling_name = sibling_prefix.file_name().unwrap().to_str().unwrap();
            assert!(matches!(
                store.read_bytes(&format!("../{sibling_name}/secret.txt")),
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

                // Dangling symlink is rejected with OutsideRoot via O_NOFOLLOW (never followed).
                let dangling = root.0.join("dangling-link");
                std::os::unix::fs::symlink(outside.0.join("does-not-exist"), &dangling).unwrap();
                assert!(matches!(
                    store.read_bytes("dangling-link"),
                    Err(AssetError::OutsideRoot(_))
                ));

                // Symlink loop returns OutsideRoot cleanly.
                let loop_a = root.0.join("loop-a");
                let loop_b = root.0.join("loop-b");
                std::os::unix::fs::symlink(&loop_b, &loop_a).unwrap();
                std::os::unix::fs::symlink(&loop_a, &loop_b).unwrap();
                assert!(matches!(
                    store.read_bytes("loop-a"),
                    Err(AssetError::OutsideRoot(_))
                ));

                // Replacing an intermediate directory with a symlink must be blocked atomically.
                let swap_dir = root.0.join("sub");
                std::fs::remove_dir_all(&swap_dir).unwrap();
                std::os::unix::fs::symlink(&outside.0, &swap_dir).unwrap();
                assert!(matches!(
                    store.read_bytes("sub/secret.txt"),
                    Err(AssetError::OutsideRoot(_))
                ));
                assert!(matches!(
                    store.read_bytes("sub/fig.svg"),
                    Err(AssetError::OutsideRoot(_))
                ));
            }

            let _ = std::fs::remove_dir_all(&sibling_prefix);
        }
    }
}
