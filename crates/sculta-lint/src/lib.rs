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
    /// Non-zero baseline, zero-value sliver, lie-factor drift, or invalid log/area scale.
    ScaleIntegrity,
    /// Missing units/denominators/uncertainty, silent interpolation, or inventory mismatch.
    EvidenceCompleteness,
    /// Grayscale/CVD distinctness, colormap monotonicity, contrast floor, or numeric typography.
    PerceptualEncoding,
    /// Decorative clutter, redundant legends, or clipped interval caps.
    DataInkHygiene,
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
            Self::ScaleIntegrity => "SCALE_INTEGRITY",
            Self::EvidenceCompleteness => "EVIDENCE_COMPLETENESS",
            Self::PerceptualEncoding => "PERCEPTUAL_ENCODING",
            Self::DataInkHygiene => "DATA_INK_HYGIENE",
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

/// Converts a normalized linear luminance channel (`0.0..=1.0`) to sRGB space (IEC 61966-2-1).
#[must_use]
pub fn linear_to_srgb(channel: f64) -> f64 {
    let c = channel.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn linear_to_srgb_u8(channel: f64) -> u8 {
    (linear_to_srgb(channel) * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Color-vision deficiency simulation modes for perceptual encoding checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CvdKind {
    /// Achromatic WCAG 2.1 relative-luminance grayscale.
    Grayscale,
    /// Simulated red-cone dichromacy (protanopia).
    Protanopia,
    /// Simulated green-cone dichromacy (deuteranopia).
    Deuteranopia,
    /// Simulated blue-cone dichromacy (tritanopia).
    Tritanopia,
}

/// Simulates grayscale or dichromatic color-vision deficiency on an 8-bit sRGB color.
///
/// Uses WCAG 2.1 [`relative_luminance`] for [`CvdKind::Grayscale`] and Viénot (1999)
/// single-matrix linear-RGB 3×3 projections for protanopia, deuteranopia, and tritanopia.
/// Note: single-matrix tritanopia is a fast approximation (less exact than Brettel's
/// two-half-plane projection for extreme hues).
#[must_use]
pub fn simulate_cvd_rgb(rgb: [u8; 3], kind: CvdKind) -> [u8; 3] {
    if kind == CvdKind::Grayscale {
        let gray = linear_to_srgb_u8(relative_luminance(rgb));
        return [gray, gray, gray];
    }

    let r = srgb_to_linear(f64::from(rgb[0]) / 255.0);
    let g = srgb_to_linear(f64::from(rgb[1]) / 255.0);
    let b = srgb_to_linear(f64::from(rgb[2]) / 255.0);

    let matrix: [[f64; 3]; 3] = match kind {
        CvdKind::Protanopia => [
            [0.112_38, 0.887_62, 0.0],
            [0.112_38, 0.887_62, 0.0],
            [0.004_01, -0.004_01, 1.0],
        ],
        CvdKind::Deuteranopia => [
            [0.292_75, 0.707_25, 0.0],
            [0.292_75, 0.707_25, 0.0],
            [-0.022_34, 0.022_34, 1.0],
        ],
        CvdKind::Tritanopia => [
            [1.0, 0.144_61, -0.144_61],
            [0.0, 0.859_24, 0.140_76],
            [0.0, 0.859_24, 0.140_76],
        ],
        CvdKind::Grayscale => unreachable!("handled above"),
    };

    let lr = matrix[0][0] * r + matrix[0][1] * g + matrix[0][2] * b;
    let lg = matrix[1][0] * r + matrix[1][1] * g + matrix[1][2] * b;
    let lb = matrix[2][0] * r + matrix[2][1] * g + matrix[2][2] * b;

    [
        linear_to_srgb_u8(lr),
        linear_to_srgb_u8(lg),
        linear_to_srgb_u8(lb),
    ]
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

/// Returns the minimum WCAG 2.1 contrast ratio across normal vision (exact luminance,
/// matching grayscale without 8-bit re-quantization jitter) and dichromatic
/// [`CvdKind::Protanopia`], [`CvdKind::Deuteranopia`], and [`CvdKind::Tritanopia`] modes.
#[must_use]
pub fn min_cvd_contrast_ratio(fg: [u8; 3], bg: [u8; 3]) -> f64 {
    let mut min_ratio = contrast_ratio(fg, bg);
    for kind in [
        CvdKind::Protanopia,
        CvdKind::Deuteranopia,
        CvdKind::Tritanopia,
    ] {
        let ratio = contrast_ratio(simulate_cvd_rgb(fg, kind), simulate_cvd_rgb(bg, kind));
        min_ratio = min_ratio.min(ratio);
    }
    min_ratio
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
        CvdKind, Diagnostic, DiagnosticCode, LintReport, Location, Rect2D, Severity, SpatialItem,
        WCAG_AA_LARGE, WCAG_AA_NORMAL, contrast_ratio, find_overlaps, linear_to_srgb,
        min_cvd_contrast_ratio, simulate_cvd_rgb, srgb_to_linear,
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
            (DiagnosticCode::ScaleIntegrity, "SCALE_INTEGRITY"),
            (
                DiagnosticCode::EvidenceCompleteness,
                "EVIDENCE_COMPLETENESS",
            ),
            (DiagnosticCode::PerceptualEncoding, "PERCEPTUAL_ENCODING"),
            (DiagnosticCode::DataInkHygiene, "DATA_INK_HYGIENE"),
        ];

        assert_eq!(expected.len(), 25);
        for (code, text) in expected {
            assert_eq!(code.as_str(), text);
            let serialized = serde_json::to_string(&code).expect("serialize DiagnosticCode");
            assert_eq!(serialized, format!("\"{text}\""));
            let roundtrip: DiagnosticCode =
                serde_json::from_str(&serialized).expect("deserialize DiagnosticCode");
            assert_eq!(roundtrip, code);
        }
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
    fn cvd_simulation_and_min_contrast_helpers() {
        fn rgb_distance(a: [u8; 3], b: [u8; 3]) -> f64 {
            let dr = f64::from(a[0]) - f64::from(b[0]);
            let dg = f64::from(a[1]) - f64::from(b[1]);
            let db = f64::from(a[2]) - f64::from(b[2]);
            (dr * dr + dg * dg + db * db).sqrt()
        }

        for byte in 0..=255u8 {
            let roundtrip =
                (linear_to_srgb(srgb_to_linear(f64::from(byte) / 255.0)) * 255.0).round() as u8;
            assert_eq!(roundtrip, byte);
        }

        let modes = [
            CvdKind::Grayscale,
            CvdKind::Protanopia,
            CvdKind::Deuteranopia,
            CvdKind::Tritanopia,
        ];

        for mode in modes {
            let same_fg = simulate_cvd_rgb([93, 148, 211], mode);
            assert!((contrast_ratio(same_fg, same_fg) - 1.0).abs() < 1e-6);

            let black = simulate_cvd_rgb([0, 0, 0], mode);
            let white = simulate_cvd_rgb([255, 255, 255], mode);
            assert_eq!(black, [0, 0, 0]);
            assert_eq!(white, [255, 255, 255]);
            assert!((contrast_ratio(black, white) - 21.0).abs() < 1e-6);
        }
        assert!((min_cvd_contrast_ratio([93, 148, 211], [93, 148, 211]) - 1.0).abs() < 1e-6);
        assert!((min_cvd_contrast_ratio([0, 0, 0], [255, 255, 255]) - 21.0).abs() < 1e-6);

        for sample in [[220, 38, 38], [22, 163, 74], [37, 99, 235], [234, 179, 8]] {
            let g = simulate_cvd_rgb(sample, CvdKind::Grayscale);
            assert_eq!(g[0], g[1]);
            assert_eq!(g[1], g[2]);
        }

        // Classic red/green confusion pair:
        // Under deuteranopia, luminance contrast collapses (~1.47 -> ~1.16) and chromatic
        // separation drops sharply. Under protanopia, luminance contrast increases (~2.53)
        // because red appears darker to protanopes, while chromatic RGB separation collapses
        // to muddy yellow-brown (R == G).
        let red = [220, 38, 38];
        let green = [22, 163, 74];
        let normal_cr = contrast_ratio(red, green);
        let normal_dist = rgb_distance(red, green);

        let protan_red = simulate_cvd_rgb(red, CvdKind::Protanopia);
        let protan_green = simulate_cvd_rgb(green, CvdKind::Protanopia);
        let protan_dist = rgb_distance(protan_red, protan_green);
        assert!(protan_dist < normal_dist * 0.5);
        assert_eq!(protan_red[0], protan_red[1]);
        assert_eq!(protan_green[0], protan_green[1]);

        let deutan_red = simulate_cvd_rgb(red, CvdKind::Deuteranopia);
        let deutan_green = simulate_cvd_rgb(green, CvdKind::Deuteranopia);
        let deutan_cr = contrast_ratio(deutan_red, deutan_green);
        let deutan_dist = rgb_distance(deutan_red, deutan_green);
        assert!(deutan_cr < normal_cr);
        assert!(deutan_cr < 1.25);
        assert!(deutan_dist < normal_dist * 0.35);

        let min_cr = min_cvd_contrast_ratio(red, green);
        assert!((min_cr - deutan_cr).abs() < 1e-9);
        assert!(min_cr < normal_cr);

        // Saturated blue under tritanopia shifts green/blue channels to teal (G == B, non-identity).
        let tritan_blue = simulate_cvd_rgb([0, 0, 255], CvdKind::Tritanopia);
        assert_ne!(tritan_blue, [0, 0, 255]);
        assert_eq!(tritan_blue[1], tritan_blue[2]);
        assert!(tritan_blue[1] > 80);

        // CvdKind serializes as snake_case.
        assert_eq!(
            serde_json::to_string(&CvdKind::Deuteranopia).unwrap(),
            "\"deuteranopia\""
        );
        assert_eq!(
            serde_json::from_str::<CvdKind>("\"tritanopia\"").unwrap(),
            CvdKind::Tritanopia
        );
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
