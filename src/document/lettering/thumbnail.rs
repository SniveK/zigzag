//! A word laid out by the lettering engine, shaded to suggest thread
//! without planning every stitch. Used for comparisons in a font list.
use super::{Document, TextSpec};
use crate::geom::FillRule;
use crate::params::Kind;
use crate::svg::{self, Geometry};
use resvg::tiny_skia as sk;

/// Flat letter shapes. The same mask supplies the thread simulation once
/// the font list settles, without having to lay out the word twice.
pub struct Thumbnail {
    pub size: [usize; 2],
    pixels: sk::Pixmap,
    color: [u8; 3],
    kind: Kind,
    scale: f32,
    pub width_mm: f64,
    pub height_mm: f64,
}

impl Thumbnail {
    /// The lettering in its thread color, in premultiplied RGBA.
    pub fn flat(&self) -> &[u8] {
        self.pixels.data()
    }

    /// A satin or fill impression, in straight-alpha RGBA.
    pub fn threaded(&self) -> Vec<u8> {
        shade(&self.pixels, self.color, self.kind, self.scale)
    }
}

/// Draw the shapes of a document containing just this lettering.
pub fn render(doc: &Document, spec: &TextSpec) -> Option<Thumbnail> {
    let bounds = svg::shapes_bounds(&doc.shapes);
    let (w, h) = (bounds.width(), bounds.height());
    if !(w > 0.0 && h > 0.0) {
        return None;
    }
    // Two device pixels per point, with hard limits for long words.
    let scale = (80.0 / (spec.size_mm * 10.0)).min(736.0 / w).min(112.0 / h);
    let mut pixels = sk::Pixmap::new((w * scale).ceil() as u32 + 8, (h * scale).ceil() as u32 + 8)?;
    let mut paint = sk::Paint::default();
    let [r, g, b] = spec.color;
    paint.set_color_rgba8(r, g, b, 255);
    for shape in &doc.shapes {
        let mut path = sk::PathBuilder::new();
        let mut contour = |line: &[crate::geom::P], close: bool| {
            for (i, p) in line.iter().enumerate() {
                let p = (*p - bounds.min) * scale;
                let (x, y) = (p.x as f32 + 4.0, p.y as f32 + 4.0);
                if i == 0 {
                    path.move_to(x, y);
                } else {
                    path.line_to(x, y);
                }
            }
            if close {
                path.close();
            }
        };
        match &shape.geometry {
            Geometry::Fill { rings, rule } => {
                for ring in rings {
                    contour(ring, true);
                }
                let rule = if *rule == FillRule::EvenOdd {
                    sk::FillRule::EvenOdd
                } else {
                    sk::FillRule::Winding
                };
                pixels.fill_path(
                    &path.finish()?,
                    &paint,
                    rule,
                    sk::Transform::identity(),
                    None,
                );
            }
            Geometry::Stroke { lines, .. } => {
                // A single-line alphabet has no inside to fill.
                for (line, closed) in lines {
                    contour(line, *closed);
                }
                let stroke = sk::Stroke {
                    width: (scale as f32 * 3.5).clamp(1.5, 4.0),
                    line_cap: sk::LineCap::Round,
                    line_join: sk::LineJoin::Round,
                    ..Default::default()
                };
                pixels.stroke_path(
                    &path.finish()?,
                    &paint,
                    &stroke,
                    sk::Transform::identity(),
                    None,
                );
            }
        }
    }
    if !pixels.pixels().iter().any(|p| p.alpha() > 0) {
        return None;
    }
    Some(Thumbnail {
        size: [pixels.width() as usize, pixels.height() as usize],
        pixels,
        color: spec.color,
        kind: spec.kind,
        scale: scale as f32,
        width_mm: w / 10.0,
        height_mm: h / 10.0,
    })
}

/// Approximate satin across each stroke's narrow direction. These ridges
/// are only lighting on the glyph mask, never needle points or counts.
fn shade(pixels: &sk::Pixmap, color: [u8; 3], kind: Kind, scale: f32) -> Vec<u8> {
    let w = pixels.width() as usize;
    let h = pixels.height() as usize;
    let mask = pixels.pixels();
    let mut rgba = vec![0u8; w * h * 4];
    let pitch = (scale * 4.0).clamp(3.4, 5.0);
    let light: Vec<_> = (0..w + h)
        .map(|i| 0.31 * (std::f32::consts::TAU * i as f32 / pitch).cos())
        .collect();
    for (pos, p) in mask.iter().enumerate() {
        if p.alpha() == 0 {
            continue;
        }
        let (x, y) = (pos % w, pos / w);
        let mut tone = light[(x + y) * 181 / 256] + 0.88;
        if kind == Kind::Satin {
            let mut best = f32::INFINITY;
            // A two-pixel transparent border stops every ray at the edge.
            for (i, step) in [1, w, w - 1, w + 1].into_iter().enumerate() {
                let (mut a, mut b) = (0, 0);
                while a < 16 && mask[pos - (a + 1) * step].alpha() > 96 {
                    a += 1;
                }
                while b < 16 && mask[pos + (b + 1) * step].alpha() > 96 {
                    b += 1;
                }
                let span = (a + b + 1) as f32;
                let length = if i < 2 {
                    span
                } else {
                    span * std::f32::consts::SQRT_2
                };
                if length < best {
                    best = length;
                    let t = (a as f32 + 0.5) / span;
                    let stripe = [y, x, (x + y) * 181 / 256, (w + y - x) * 181 / 256][i];
                    tone =
                        0.56 + 2.04 * t * (1.0 - t) + light[stripe] + [0.05, -0.02, 0.10, -0.09][i];
                }
            }
        }
        for (k, v) in color.into_iter().enumerate() {
            let c = v as f32;
            rgba[4 * pos + k] =
                (c * tone.min(1.0) + (255.0 - c) * (tone - 1.0).max(0.0) * 0.7) as u8;
        }
        rgba[4 * pos + 3] = p.alpha();
    }
    rgba
}
