//! A font menu's rows drawn in their own fonts: each name set in the font
//! it names (white, to be tinted as the row's text), or, for a font with
//! no letters of its name (a symbol font), a few of its glyphs to show
//! beside the name.

use eframe::egui;
use resvg::tiny_skia;

/// `text` set in font `family`, `px` to the em, white on clear: None if
/// the family isn't here or lacks one of its letters.
pub(crate) fn drawn(family: &str, text: &str, px: f32) -> Option<egui::ColorImage> {
    with_face(family, |face| {
        let gids = text
            .chars()
            .map(|c| face.glyph_index(c))
            .collect::<Option<Vec<_>>>()?;
        paint(face, &gids, px)
    })
}

/// A few of font `family`'s glyphs (its first ones that draw something),
/// as [`drawn`].
pub(crate) fn sample(family: &str, px: f32) -> Option<egui::ColorImage> {
    with_face(family, |face| {
        let gids: Vec<_> = (1..face.number_of_glyphs())
            .map(ttf_parser::GlyphId)
            .filter(|&g| face.glyph_bounding_box(g).is_some())
            .take(4)
            .collect();
        (!gids.is_empty()).then(|| paint(face, &gids, px)).flatten()
    })
}

/// `f` on the face of `family` itself (not one fontdb would put in its
/// place), at its regular weight.
fn with_face<T>(family: &str, f: impl FnOnce(&ttf_parser::Face) -> Option<T>) -> Option<T> {
    let db = zigzag::svg::fontdb();
    let id = db.query(&usvg::fontdb::Query {
        families: &[usvg::fontdb::Family::Name(family)],
        ..Default::default()
    })?;
    let named = db.face(id)?.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(family));
    if !named {
        return None;
    }
    db.with_face_data(id, |data, idx| ttf_parser::Face::parse(data, idx).ok().and_then(|face| f(&face)))
        .flatten()
}

fn paint(face: &ttf_parser::Face, gids: &[ttf_parser::GlyphId], px: f32) -> Option<egui::ColorImage> {
    let s = px / face.units_per_em() as f32;
    let (asc, desc) = (face.ascender() as f32 * s, face.descender() as f32 * s);
    let mut pen = Pen { pb: tiny_skia::PathBuilder::new(), s, x: 0.0, base: asc };
    for &g in gids {
        face.outline_glyph(g, &mut pen);
        pen.x += face.glyph_hor_advance(g).unwrap_or(0) as f32 * s;
    }
    let path = pen.pb.finish()?;
    // (A script's swashes reach past its advances and ascender: the
    // picture holds all of the ink.)
    let b = path.bounds();
    let (dx, dy) = (-b.left().min(0.0), -b.top().min(0.0));
    let (w, h) = ((b.right().max(pen.x) + dx).ceil(), (b.bottom().max(asc - desc) + dy).ceil());
    let mut pm = tiny_skia::Pixmap::new(w.max(1.0) as u32, h.max(1.0) as u32)?;
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(tiny_skia::Color::WHITE);
    paint.anti_alias = true;
    let shift = tiny_skia::Transform::from_translate(dx, dy);
    pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, shift, None);
    // Single-line embroidery fonts retrace their strokes, enclosing no
    // area. Outline those paths so their names remain visible in the menu.
    let visible = |pm: &tiny_skia::Pixmap| pm.pixels().iter().any(|p| p.alpha() > 0);
    if !visible(&pm) {
        let stroke = tiny_skia::Stroke {
            width: (px * 0.045).max(1.0),
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            ..Default::default()
        };
        pm.stroke_path(&path, &paint, &stroke, shift, None);
        if !visible(&pm) {
            return None;
        }
    }
    Some(egui::ColorImage::from_rgba_premultiplied(
        [pm.width() as usize, pm.height() as usize],
        pm.data(),
    ))
}

/// Glyph outlines (font units, y up) into pixels (y down) along a line.
struct Pen {
    pb: tiny_skia::PathBuilder,
    s: f32,
    x: f32,
    base: f32,
}

impl Pen {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.s, self.base - y * self.s)
    }
}

impl ttf_parser::OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.pb.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.pb.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let ((x1, y1), (x, y)) = (self.at(x1, y1), self.at(x, y));
        self.pb.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let ((x1, y1), (x2, y2), (x, y)) = (self.at(x1, y1), self.at(x2, y2), self.at(x, y));
        self.pb.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.pb.close();
    }
}

/// The pictures already made, by (family, px, whether a sample): none
/// where there's nothing to draw. Kept until the fonts here change.
#[derive(Clone, Default)]
struct Made {
    faces: usize,
    pictures: std::collections::HashMap<(String, u32, bool), Option<egui::TextureHandle>>,
}

/// At most this many new pictures a frame: each reads its font's file,
/// and a menu opened on hundreds of fonts shouldn't stall.
const NEW_A_FRAME: usize = 6;

/// The picture of font `family`'s name in itself (or, `sample`, of some of
/// its glyphs), `px` to the em, made once: Some(None) when there's nothing
/// to draw, None while it's still to be made (a repaint is asked for).
pub(crate) fn picture(
    ui: &egui::Ui,
    family: &str,
    px: f32,
    sample_of: bool,
) -> Option<Option<egui::TextureHandle>> {
    let id = egui::Id::unique("font-previews");
    let frame_id = egui::Id::unique("font-previews-new");
    let faces = zigzag::svg::font_faces();
    let key = (family.to_string(), px.round() as u32, sample_of);
    let known = ui.data_mut(|d| {
        let made = d.get_temp_mut_or_default::<Made>(id);
        if made.faces != faces {
            *made = Made { faces, ..Default::default() };
        }
        made.pictures.get(&key).cloned()
    });
    if known.is_some() {
        return known;
    }
    let frame = ui.ctx().cumulative_frame_nr();
    let (at, n) = ui.data(|d| d.get_temp::<(u64, usize)>(frame_id)).unwrap_or((frame, 0));
    let n = if at == frame { n } else { 0 };
    if n >= NEW_A_FRAME {
        ui.ctx().request_repaint();
        return None;
    }
    ui.data_mut(|d| d.insert_temp(frame_id, (frame, n + 1)));
    let image = if sample_of { sample(family, key.1 as f32) } else { drawn(family, family, key.1 as f32) };
    let tex = image.map(|i| ui.ctx().load_texture(format!("font-preview-{family}"), i, egui::TextureOptions::LINEAR));
    ui.data_mut(|d| {
        d.get_temp_mut_or_default::<Made>(id).pictures.insert(key, tex.clone());
    });
    Some(tex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_here_draws_its_name_and_one_not_here_does_not() {
        let image = drawn("Cookie", "Cookie", 32.0).expect("Cookie comes with ZigZag");
        let [w, h] = image.size;
        assert!(w > h && h >= 20, "{w}x{h}");
        assert!(image.pixels.iter().any(|p| p.a() > 0), "some ink");
        assert!(drawn("No Such Font Anywhere", "No Such Font Anywhere", 32.0).is_none());
    }

    #[test]
    fn single_line_fonts_have_visible_menu_names() {
        for family in [
            "Hershey Sans", "Hershey Script", "EMS Allure", "EMS Readability", "EMS Tech", "Relief SingleLine",
        ] {
            let image = drawn(family, family, 32.0).unwrap_or_else(|| panic!("{family}"));
            assert!(image.pixels.iter().any(|p| p.a() > 64), "{family}");
        }
    }

    #[test]
    fn a_name_the_font_has_no_letters_for_is_not_drawn_but_sampled() {
        assert!(drawn("Cookie", "日本語", 32.0).is_none());
        assert!(sample("Cookie", 32.0).is_some());
    }
}
