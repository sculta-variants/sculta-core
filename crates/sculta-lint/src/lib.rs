//! Standardized deterministic lint envelope, diagnostic registry, WCAG contrast,
//! and R-tree spatial overlap helpers.
//!
//! Conforms to `docs/00-suite-charter.md` §4.3 and §4.6.

use std::collections::BTreeSet;

use rstar::{AABB, RTree, RTreeObject};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// WCAG 2.1 Level AA minimum contrast ratio for normal text.
pub const WCAG_AA_NORMAL: f64 = 4.5;

/// WCAG 2.1 Level AA minimum contrast ratio for large text (`>= 18pt` or `>= 14pt` bold) and UI.
pub const WCAG_AA_LARGE: f64 = 3.0;

/// Diagnostic severity level within the standardized lint envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Structural invariant failure; triggers rollback when `strict=true`.
    Error,
    /// Non-fatal quality or readability warning.
    Warning,
}

/// Canonical diagnostic codes shared across the `Sculta-*` suite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DiagnosticCode {
    /// Rendered glyph/content bounds exceed container or artboard bounds.
    Overflow,
    /// Non-nested sibling elements intersect or occlude each other.
    Collision,
    /// Foreground/background WCAG 2.1 luminance ratio below AA threshold.
    Contrast,
    /// Physical, corridor, or trace separation below minimum rule.
    Clearance,
    /// Elements within suspicious near-contact gap.
    NearGap,
    /// Dangling port, broken connector, floating net, or unreachable room.
    Unconnected,
    /// Electrical rule failure in schematic checks.
    ErcError,
    /// Physical PCB design rule failure.
    DrcError,
    /// Out-of-gamut/peak sample clipping or viewport truncation.
    Clipping,
    /// Dwell-time shortfall, teleport jump, or splice click discontinuity.
    Timing,
    /// Marker/label occlusion density above threshold or unreadable ticks.
    Occlusion,
    /// Negative stereo correlation or mono fold-down cancellation.
    Phase,
    /// Integrated LUFS drift outside target delivery tolerance.
    Loudness,
    /// Tileable texture edge wrap delta above threshold.
    SeamDiscontinuity,
    /// Minimum readable font floor, orphan page, or whitespace density check (`Sculta-Doc`).
    Typography,
    /// Near-miss edge alignment drift within a section or slide (`Sculta-Doc`).
    Alignment,
    /// Unresolved asset path, distortion, or sub-threshold effective DPI (`Sculta-Doc`).
    AssetIntegrity,
    /// Unsatisfiable or contradictory layout constraints (`Sculta-2D`).
    Overconstrained,
    /// Non-zero edge crossings or crossing pair report (`Sculta-2D`).
    Crossing,
    /// Minimum font/stroke readability floor (`Sculta-2D`).
    Legibility,
    /// Unpinned finalized date or unbumped mutation of a finalized document version.
    Reproducibility,
}

impl DiagnosticCode {
    /// Returns the canonical `SCREAMING_SNAKE_CASE` diagnostic code string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Overflow => "OVERFLOW",
            Self::Collision => "COLLISION",
            Self::Contrast => "CONTRAST",
            Self::Clearance => "CLEARANCE",
            Self::NearGap => "NEAR_GAP",
            Self::Unconnected => "UNCONNECTED",
            Self::ErcError => "ERC_ERROR",
            Self::DrcError => "DRC_ERROR",
            Self::Clipping => "CLIPPING",
            Self::Timing => "TIMING",
            Self::Occlusion => "OCCLUSION",
            Self::Phase => "PHASE",
            Self::Loudness => "LOUDNESS",
            Self::SeamDiscontinuity => "SEAM_DISCONTINUITY",
            Self::Typography => "TYPOGRAPHY",
            Self::Alignment => "ALIGNMENT",
            Self::AssetIntegrity => "ASSET_INTEGRITY",
            Self::Overconstrained => "OVERCONSTRAINED",
            Self::Crossing => "CROSSING",
            Self::Legibility => "LEGIBILITY",
            Self::Reproducibility => "REPRODUCIBILITY",
        }
    }
}

/// Optional source and geometric coordinates for a diagnostic.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Location {
    /// 1-based page or slide index.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// 1-based source line number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// Axis-aligned bounding box `[x0, y0, x1, y1]`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bbox: Option<[f64; 4]>,
}

/// Single deterministic structural diagnostic entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Diagnostic {
    /// Canonical diagnostic code.
    pub code: DiagnosticCode,
    /// Severity level (`error` or `warning`).
    pub severity: Severity,
    /// Semantic target element identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Optional page, line, and bounding-box location.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    /// Human- and agent-readable diagnostic explanation.
    pub message: String,
    /// Measured scalar value associated with the check.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured: Option<f64>,
    /// Rule threshold compared against `measured`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    /// Actionable remediation hint.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// Summary counts and optional timing for a lint run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LintSummary {
    /// Total count of error diagnostics.
    pub errors: usize,
    /// Total count of warning diagnostics.
    pub warnings: usize,
    /// Optional evaluation + lint duration in milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,
}

/// Standardized lint envelope returned by `eval` and `inspect`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LintReport {
    /// `true` when zero error diagnostics exist.
    pub ok: bool,
    /// `true` when `strict=true` and errors caused rollback.
    pub strict_failed: bool,
    /// Tool binary identifier (e.g., `"sculta-doc"`).
    pub tool: String,
    /// Diagnostic counts and timing summary.
    pub summary: LintSummary,
    /// Error-level diagnostics.
    pub errors: Vec<Diagnostic>,
    /// Warning-level diagnostics.
    pub warnings: Vec<Diagnostic>,
    /// Optional numeric summary metrics.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub metrics: Map<String, Value>,
    /// Optional extracted structural facts.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub facts: Map<String, Value>,
}

impl LintReport {
    /// Creates a clean report with zero errors and zero warnings.
    #[must_use]
    pub fn clean(tool: impl Into<String>) -> Self {
        Self {
            ok: true,
            strict_failed: false,
            tool: tool.into(),
            summary: LintSummary {
                errors: 0,
                warnings: 0,
                elapsed_ms: None,
            },
            errors: Vec::new(),
            warnings: Vec::new(),
            metrics: Map::new(),
            facts: Map::new(),
        }
    }

    /// Partitions `diagnostics` into errors and warnings and builds a `LintReport`.
    #[must_use]
    pub fn from_diagnostics(
        tool: impl Into<String>,
        strict: bool,
        elapsed_ms: Option<u64>,
        diagnostics: Vec<Diagnostic>,
    ) -> Self {
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        for diag in diagnostics {
            match diag.severity {
                Severity::Error => errors.push(diag),
                Severity::Warning => warnings.push(diag),
            }
        }
        let ok = errors.is_empty();
        let strict_failed = !ok && strict;
        let summary = LintSummary {
            errors: errors.len(),
            warnings: warnings.len(),
            elapsed_ms,
        };
        Self {
            ok,
            strict_failed,
            tool: tool.into(),
            summary,
            errors,
            warnings,
            metrics: Map::new(),
            facts: Map::new(),
        }
    }

    /// Returns `true` if any error diagnostics are present.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }

    /// Returns `true` when zero errors and zero warnings are present.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.errors.is_empty() && self.warnings.is_empty()
    }

    /// Serializes according to the charter's silent-when-clean rule (§4.3).
    ///
    /// Clean runs emit only `{ "ok": true, "strict_failed": false, "summary": { "errors": 0, "warnings": 0 } }`
    /// plus optional non-empty `metrics` and `facts`.
    #[must_use]
    pub fn to_compact_json(&self) -> Value {
        if self.is_clean() {
            let mut obj = Map::new();
            obj.insert(String::from("ok"), Value::Bool(true));
            obj.insert(String::from("strict_failed"), Value::Bool(false));
            obj.insert(
                String::from("summary"),
                json!({ "errors": 0, "warnings": 0 }),
            );
            if !self.metrics.is_empty() {
                obj.insert(String::from("metrics"), Value::Object(self.metrics.clone()));
            }
            if !self.facts.is_empty() {
                obj.insert(String::from("facts"), Value::Object(self.facts.clone()));
            }
            Value::Object(obj)
        } else {
            serde_json::to_value(self).unwrap_or_else(|_| {
                json!({
                    "ok": self.ok,
                    "strict_failed": self.strict_failed,
                    "tool": self.tool,
                    "summary": {
                        "errors": self.errors.len(),
                        "warnings": self.warnings.len(),
                    }
                })
            })
        }
    }
}

/// Converts a normalized sRGB channel (`0.0..=1.0`) to linear luminance space (WCAG 2.1).
#[must_use]
pub fn srgb_to_linear(channel: f64) -> f64 {
    let c = channel.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Computes WCAG 2.1 relative luminance for an 8-bit sRGB color (`[r, g, b]`).
#[must_use]
pub fn relative_luminance(rgb: [u8; 3]) -> f64 {
    let r = srgb_to_linear(f64::from(rgb[0]) / 255.0);
    let g = srgb_to_linear(f64::from(rgb[1]) / 255.0);
    let b = srgb_to_linear(f64::from(rgb[2]) / 255.0);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Computes WCAG 2.1 contrast ratio (`1.0..=21.0`) between foreground and background sRGB colors.
#[must_use]
pub fn contrast_ratio(fg: [u8; 3], bg: [u8; 3]) -> f64 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (bright, dark) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (bright + 0.05) / (dark + 0.05)
}

/// Axis-aligned 2D bounding rectangle `(x0 <= x1, y0 <= y1)`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect2D {
    /// Minimum X coordinate.
    pub x0: f64,
    /// Minimum Y coordinate.
    pub y0: f64,
    /// Maximum X coordinate.
    pub x1: f64,
    /// Maximum Y coordinate.
    pub y1: f64,
}

impl Rect2D {
    /// Normalizes corners so `x0 <= x1` and `y0 <= y1`.
    #[must_use]
    pub const fn new(x0: f64, y0: f64, x1: f64, y1: f64) -> Self {
        let (min_x, max_x) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
        let (min_y, max_y) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
        Self {
            x0: min_x,
            y0: min_y,
            x1: max_x,
            y1: max_y,
        }
    }

    /// Rectangle width.
    #[must_use]
    pub fn width(&self) -> f64 {
        (self.x1 - self.x0).max(0.0)
    }

    /// Rectangle height.
    #[must_use]
    pub fn height(&self) -> f64 {
        (self.y1 - self.y0).max(0.0)
    }

    /// Rectangle area.
    #[must_use]
    pub fn area(&self) -> f64 {
        self.width() * self.height()
    }

    /// Area of overlap between `self` and `other` (`0.0` if disjoint).
    #[must_use]
    pub fn intersection_area(&self, other: &Self) -> f64 {
        let ix0 = self.x0.max(other.x0);
        let iy0 = self.y0.max(other.y0);
        let ix1 = self.x1.min(other.x1);
        let iy1 = self.y1.min(other.y1);
        (ix1 - ix0).max(0.0) * (iy1 - iy0).max(0.0)
    }

    /// Maximum distance by which `inner` extends outside `outer` (`0.0` if fully contained).
    #[must_use]
    pub fn overflow_amount(inner: Self, outer: Self) -> f64 {
        let left = (outer.x0 - inner.x0).max(0.0);
        let top = (outer.y0 - inner.y0).max(0.0);
        let right = (inner.x1 - outer.x1).max(0.0);
        let bottom = (inner.y1 - outer.y1).max(0.0);
        left.max(top).max(right).max(bottom)
    }
}

/// Tagged 2D bounding box indexed inside an `rstar` R-tree.
#[derive(Debug, Clone, PartialEq)]
pub struct SpatialItem<T> {
    /// Caller-supplied element identifier.
    pub id: T,
    /// Bounding rectangle.
    pub rect: Rect2D,
}

impl<T> RTreeObject for SpatialItem<T> {
    type Envelope = AABB<[f64; 2]>;

    fn envelope(&self) -> Self::Envelope {
        AABB::from_corners([self.rect.x0, self.rect.y0], [self.rect.x1, self.rect.y1])
    }
}

/// Finds all unique pairs `(a_id, b_id, overlap_area)` whose intersection area exceeds `min_area`.
#[must_use]
pub fn find_overlaps<T: Clone + Ord>(items: &[SpatialItem<T>], min_area: f64) -> Vec<(T, T, f64)> {
    let tree = RTree::bulk_load(items.to_vec());
    let mut seen = BTreeSet::new();
    let mut overlaps = Vec::new();

    for item in items {
        let env = item.envelope();
        for other in tree.locate_in_envelope_intersecting(&env) {
            if item.id >= other.id {
                continue;
            }
            let area = item.rect.intersection_area(&other.rect);
            if area > min_area && seen.insert((item.id.clone(), other.id.clone())) {
                overlaps.push((item.id.clone(), other.id.clone(), area));
            }
        }
    }

    overlaps.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    overlaps
}

#[cfg(test)]
mod tests {
    use super::{
        Diagnostic, DiagnosticCode, LintReport, Location, Rect2D, Severity, SpatialItem,
        WCAG_AA_LARGE, WCAG_AA_NORMAL, contrast_ratio, find_overlaps,
    };

    #[test]
    fn canonical_diagnostic_codes_match_charter() {
        let expected = [
            (DiagnosticCode::Overflow, "OVERFLOW"),
            (DiagnosticCode::Collision, "COLLISION"),
            (DiagnosticCode::Contrast, "CONTRAST"),
            (DiagnosticCode::Clearance, "CLEARANCE"),
            (DiagnosticCode::NearGap, "NEAR_GAP"),
            (DiagnosticCode::Unconnected, "UNCONNECTED"),
            (DiagnosticCode::ErcError, "ERC_ERROR"),
            (DiagnosticCode::DrcError, "DRC_ERROR"),
            (DiagnosticCode::Clipping, "CLIPPING"),
            (DiagnosticCode::Timing, "TIMING"),
            (DiagnosticCode::Occlusion, "OCCLUSION"),
            (DiagnosticCode::Phase, "PHASE"),
            (DiagnosticCode::Loudness, "LOUDNESS"),
            (DiagnosticCode::SeamDiscontinuity, "SEAM_DISCONTINUITY"),
            (DiagnosticCode::Typography, "TYPOGRAPHY"),
            (DiagnosticCode::Alignment, "ALIGNMENT"),
            (DiagnosticCode::AssetIntegrity, "ASSET_INTEGRITY"),
            (DiagnosticCode::Overconstrained, "OVERCONSTRAINED"),
            (DiagnosticCode::Crossing, "CROSSING"),
            (DiagnosticCode::Legibility, "LEGIBILITY"),
            (DiagnosticCode::Reproducibility, "REPRODUCIBILITY"),
        ];

        for (code, text) in expected {
            assert_eq!(code.as_str(), text);
        }
        assert_eq!(
            serde_json::to_string(&DiagnosticCode::Reproducibility).unwrap(),
            "\"REPRODUCIBILITY\""
        );
    }

    #[test]
    fn silent_when_clean_and_full_error_envelope() {
        let clean = LintReport::clean("sculta-doc");
        assert!(clean.is_clean());
        let json = clean.to_compact_json();
        assert_eq!(json["ok"], true);
        assert_eq!(json["strict_failed"], false);
        assert_eq!(json["summary"]["errors"], 0);
        assert_eq!(json["summary"]["warnings"], 0);
        assert!(json.get("errors").is_none());
        assert!(json.get("warnings").is_none());
        assert!(json.get("tool").is_none());

        let dirty = LintReport::from_diagnostics(
            "sculta-doc",
            true,
            Some(14),
            vec![Diagnostic {
                code: DiagnosticCode::Overflow,
                severity: Severity::Error,
                target: Some(String::from("slide_03.card")),
                location: Some(Location {
                    page: Some(3),
                    line: Some(42),
                    bbox: Some([72.0, 410.5, 340.0, 520.0]),
                }),
                message: String::from("Text frame overflows container bottom by 18.4pt."),
                measured: Some(18.4),
                limit: Some(0.0),
                hint: Some(String::from("Reduce body lines.")),
            }],
        );
        assert!(dirty.has_errors());
        let dirty_json = dirty.to_compact_json();
        assert_eq!(dirty_json["ok"], false);
        assert_eq!(dirty_json["strict_failed"], true);
        assert_eq!(dirty_json["tool"], "sculta-doc");
        assert_eq!(dirty_json["errors"][0]["code"], "OVERFLOW");
    }

    #[test]
    fn wcag_contrast_math_matches_reference() {
        let black_on_white = contrast_ratio([0, 0, 0], [255, 255, 255]);
        assert!((black_on_white - 21.0).abs() < 1e-6);
        assert!(black_on_white >= WCAG_AA_NORMAL);

        let same = contrast_ratio([128, 128, 128], [128, 128, 128]);
        assert!((same - 1.0).abs() < 1e-6);
        assert!(same < WCAG_AA_LARGE);
    }

    #[test]
    fn rtree_detects_overlaps_and_overflow() {
        let items = vec![
            SpatialItem {
                id: "a",
                rect: Rect2D::new(0.0, 0.0, 20.0, 20.0),
            },
            SpatialItem {
                id: "b",
                rect: Rect2D::new(10.0, 10.0, 30.0, 30.0),
            },
            SpatialItem {
                id: "c",
                rect: Rect2D::new(50.0, 50.0, 60.0, 60.0),
            },
        ];

        let overlaps = find_overlaps(&items, 1.0);
        assert_eq!(overlaps.len(), 1);
        assert_eq!(overlaps[0].0, "a");
        assert_eq!(overlaps[0].1, "b");
        assert!((overlaps[0].2 - 100.0).abs() < 1e-9);

        let outer = Rect2D::new(0.0, 0.0, 100.0, 100.0);
        let inner = Rect2D::new(10.0, 10.0, 118.4, 90.0);
        assert!((Rect2D::overflow_amount(inner, outer) - 18.4).abs() < 1e-9);
    }
}
