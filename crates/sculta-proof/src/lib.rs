//! Millisecond CPU proof renderer, PNG encoding, contact-sheet composition,
//! and RFC 4648 base64 encoding.
//!
//! Conforms to `docs/00-suite-charter.md` §4.6.

use std::fmt;
use std::io::Cursor;

use png::{BitDepth, ColorType, Decoder, Encoder};

/// Default longest-edge pixel dimension for inline PNG proof renders.
pub const DEFAULT_PROOF_SIZE_PX: u32 = 1200;

/// Errors returned by PNG encoding, decoding, or contact-sheet composition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProofError {
    /// Invalid image dimensions or pixel buffer length.
    InvalidDimensions(String),
    /// PNG encoding failure.
    Encode(String),
    /// PNG decoding failure.
    Decode(String),
}

impl fmt::Display for ProofError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimensions(msg) => write!(f, "invalid proof image dimensions: {msg}"),
            Self::Encode(msg) => write!(f, "PNG encode error: {msg}"),
            Self::Decode(msg) => write!(f, "PNG decode error: {msg}"),
        }
    }
}

impl std::error::Error for ProofError {}

/// Unpremultiplied 8-bit-per-channel RGBA image buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Row-major RGBA bytes (`width * height * 4`).
    pub pixels: Vec<u8>,
}

impl RgbaImage {
    /// Creates an image filled with a uniform `rgba` pixel value.
    pub fn new_solid(width: u32, height: u32, rgba: [u8; 4]) -> Result<Self, ProofError> {
        let len = checked_rgba_len(width, height)?;
        let mut pixels = Vec::with_capacity(len);
        for _ in 0..(len / 4) {
            pixels.extend_from_slice(&rgba);
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// Converts premultiplied RGBA bytes (e.g., from `tiny-skia`) into straight RGBA.
    pub fn from_premultiplied_rgba(
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Result<Self, ProofError> {
        let expected = checked_rgba_len(width, height)?;
        if data.len() != expected {
            return Err(ProofError::InvalidDimensions(format!(
                "expected {expected} bytes for {width}x{height}, got {}",
                data.len()
            )));
        }

        let mut pixels = Vec::with_capacity(expected);
        for px in data.as_chunks::<4>().0 {
            let a = px[3];
            if a == 0 {
                pixels.extend_from_slice(&[0, 0, 0, 0]);
            } else if a == 255 {
                pixels.extend_from_slice(px);
            } else {
                let a16 = u16::from(a);
                let unpremul = |c: u8| -> u8 {
                    let num = u16::from(c) * 255 + (a16 / 2);
                    (num / a16).min(255) as u8
                };
                pixels.extend_from_slice(&[unpremul(px[0]), unpremul(px[1]), unpremul(px[2]), a]);
            }
        }

        Ok(Self {
            width,
            height,
            pixels,
        })
    }
}

fn checked_rgba_len(width: u32, height: u32) -> Result<usize, ProofError> {
    if width == 0 || height == 0 {
        return Err(ProofError::InvalidDimensions(format!(
            "width and height must be > 0 (got {width}x{height})"
        )));
    }
    let px = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .and_then(|total| total.checked_mul(4))
        .ok_or_else(|| ProofError::InvalidDimensions(String::from("pixel buffer overflow")))?;
    Ok(px)
}

/// Encodes an [`RgbaImage`] into PNG bytes.
pub fn encode_png(image: &RgbaImage) -> Result<Vec<u8>, ProofError> {
    let expected = checked_rgba_len(image.width, image.height)?;
    if image.pixels.len() != expected {
        return Err(ProofError::InvalidDimensions(format!(
            "expected {expected} bytes, got {}",
            image.pixels.len()
        )));
    }

    let mut out = Vec::new();
    {
        let mut encoder = Encoder::new(&mut out, image.width, image.height);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| ProofError::Encode(e.to_string()))?;
        writer
            .write_image_data(&image.pixels)
            .map_err(|e| ProofError::Encode(e.to_string()))?;
    }
    Ok(out)
}

/// Decodes PNG bytes into an [`RgbaImage`].
pub fn decode_png(bytes: &[u8]) -> Result<RgbaImage, ProofError> {
    let decoder = Decoder::new(Cursor::new(bytes));
    let mut reader = decoder
        .read_info()
        .map_err(|e| ProofError::Decode(e.to_string()))?;
    let buf_size = reader.output_buffer_size();
    let mut buf = vec![0; buf_size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| ProofError::Decode(e.to_string()))?;
    let raw = &buf[..info.buffer_size()];

    if info.bit_depth != BitDepth::Eight {
        return Err(ProofError::Decode(format!(
            "unsupported PNG bit depth {:?}",
            info.bit_depth
        )));
    }

    let pixels = match info.color_type {
        ColorType::Rgba => raw.to_vec(),
        ColorType::Rgb => {
            let mut rgba = Vec::with_capacity((raw.len() / 3) * 4);
            for c in raw.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
            rgba
        }
        ColorType::GrayscaleAlpha => {
            let mut rgba = Vec::with_capacity(raw.len() * 2);
            for c in raw.as_chunks::<2>().0 {
                rgba.extend_from_slice(&[c[0], c[0], c[0], c[1]]);
            }
            rgba
        }
        ColorType::Grayscale => {
            let mut rgba = Vec::with_capacity(raw.len() * 4);
            for &g in raw {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
            rgba
        }
        other => {
            return Err(ProofError::Decode(format!(
                "unsupported PNG color type {other:?}"
            )));
        }
    };

    Ok(RgbaImage {
        width: info.width,
        height: info.height,
        pixels,
    })
}

/// Composes `pages` into a contact-sheet grid with `pad_px` gutters and 1px cell borders.
pub fn compose_contact_sheet(
    pages: &[RgbaImage],
    cols: usize,
    pad_px: u32,
    bg: [u8; 4],
) -> Result<RgbaImage, ProofError> {
    if pages.is_empty() {
        return Err(ProofError::InvalidDimensions(String::from(
            "cannot compose contact sheet from zero pages",
        )));
    }
    if cols == 0 {
        return Err(ProofError::InvalidDimensions(String::from(
            "contact sheet column count must be >= 1",
        )));
    }

    let actual_cols = cols.min(pages.len());
    let rows = pages.len().div_ceil(actual_cols);
    let cell_w = pages.iter().map(|p| p.width).max().unwrap_or(0);
    let cell_h = pages.iter().map(|p| p.height).max().unwrap_or(0);
    if cell_w == 0 || cell_h == 0 {
        return Err(ProofError::InvalidDimensions(String::from(
            "page dimensions must be > 0",
        )));
    }

    let cols_u32 = u32::try_from(actual_cols)
        .map_err(|_| ProofError::InvalidDimensions(String::from("too many columns")))?;
    let rows_u32 = u32::try_from(rows)
        .map_err(|_| ProofError::InvalidDimensions(String::from("too many rows")))?;

    let canvas_w = pad_px
        .checked_add(cols_u32.saturating_mul(cell_w.saturating_add(pad_px)))
        .ok_or_else(|| ProofError::InvalidDimensions(String::from("canvas width overflow")))?;
    let canvas_h = pad_px
        .checked_add(rows_u32.saturating_mul(cell_h.saturating_add(pad_px)))
        .ok_or_else(|| ProofError::InvalidDimensions(String::from("canvas height overflow")))?;

    let mut canvas = RgbaImage::new_solid(canvas_w, canvas_h, bg)?;
    let border_rgba: [u8; 4] = [203, 213, 225, 255];

    for (idx, page) in pages.iter().enumerate() {
        let col = u32::try_from(idx % actual_cols).unwrap_or(0);
        let row = u32::try_from(idx / actual_cols).unwrap_or(0);
        let origin_x = pad_px + col * (cell_w + pad_px) + (cell_w - page.width) / 2;
        let origin_y = pad_px + row * (cell_h + pad_px) + (cell_h - page.height) / 2;

        // Blit page image pixels.
        for y in 0..page.height {
            let src_row_start = (y as usize) * (page.width as usize) * 4;
            let src_row_end = src_row_start + (page.width as usize) * 4;
            let dst_row_start =
                (((origin_y + y) as usize) * (canvas_w as usize) + (origin_x as usize)) * 4;
            let dst_row_end = dst_row_start + (page.width as usize) * 4;
            canvas.pixels[dst_row_start..dst_row_end]
                .copy_from_slice(&page.pixels[src_row_start..src_row_end]);
        }

        // Draw subtle 1px border around each placed page cell.
        draw_border(
            &mut canvas,
            origin_x,
            origin_y,
            page.width,
            page.height,
            border_rgba,
        );
    }

    Ok(canvas)
}

fn draw_border(canvas: &mut RgbaImage, x0: u32, y0: u32, w: u32, h: u32, color: [u8; 4]) {
    if w == 0 || h == 0 {
        return;
    }
    let set_px = |buf: &mut RgbaImage, x: u32, y: u32| {
        if x < buf.width && y < buf.height {
            let off = ((y as usize) * (buf.width as usize) + (x as usize)) * 4;
            buf.pixels[off..off + 4].copy_from_slice(&color);
        }
    };
    let x1 = x0 + w - 1;
    let y1 = y0 + h - 1;
    for x in x0..=x1 {
        set_px(canvas, x, y0);
        set_px(canvas, x, y1);
    }
    for y in y0..=y1 {
        set_px(canvas, x0, y);
        set_px(canvas, x1, y);
    }
}

/// Encodes raw bytes as RFC 4648 standard base64 with `=` padding.
#[must_use]
pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_PROOF_SIZE_PX, RgbaImage, base64_encode, compose_contact_sheet, decode_png,
        encode_png,
    };

    #[test]
    fn default_proof_size_and_png_roundtrip() {
        assert_eq!(DEFAULT_PROOF_SIZE_PX, 1200);
        let img = RgbaImage::new_solid(4, 3, [12, 34, 56, 255]).unwrap();
        let png = encode_png(&img).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let decoded = decode_png(&png).unwrap();
        assert_eq!(decoded, img);
    }

    #[test]
    fn premultiplied_rgba_unpremultiplies_cleanly() {
        // Alpha = 128 (~0.502), premul red = 64 -> straight red ~ 128
        let img = RgbaImage::from_premultiplied_rgba(1, 1, &[64, 0, 0, 128]).unwrap();
        assert!((127..=128).contains(&img.pixels[0]));
        assert_eq!(img.pixels[3], 128);
    }

    #[test]
    fn contact_sheet_composes_2x2_grid() {
        let p = RgbaImage::new_solid(10, 8, [255, 255, 255, 255]).unwrap();
        let sheet = compose_contact_sheet(
            &[p.clone(), p.clone(), p.clone(), p],
            2,
            4,
            [240, 240, 240, 255],
        )
        .unwrap();
        assert_eq!(sheet.width, 4 + 2 * (10 + 4));
        assert_eq!(sheet.height, 4 + 2 * (8 + 4));
    }

    #[test]
    fn base64_matches_rfc4648() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }
}
