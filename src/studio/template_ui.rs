//! File › Print Template…: a sheet at actual size to place the hoop by,
//! with a live preview while the outline's shape, its margin and the paper
//! are chosen (see [`zigzag::formats::template`]). Saved as a PDF and
//! opened in the system's viewer.

use crate::app::Studio;
use crate::theme::{self, space};
use eframe::egui::{self, Color32, Key, Pos2, Stroke, Vec2};
use std::path::Path;
use zigzag::formats::pdf::{self, Mark, Sheet};
use zigzag::formats::template::{self, MARGIN_MAX_MM, Outline, Paper, SheetError, TemplateOptions};
use zigzag::geom::{Bounds, P, Polyline};
use zigzag::{i18n::tr, tr};

const PREVIEW: Vec2 = Vec2::new(380.0, 300.0);

/// The smallest the preview draws a text (points): smaller isn't read.
const MIN_TEXT: f32 = 6.0;

pub struct TemplateUi {
    /// The plan and the tab `area` and `bounds` were taken from: either
    /// changing (an edit, an agent's, another tab) takes them again.
    from: (u64, u32),
    title: String,
    /// The stitches' area, worked out once when the window opens (it can
    /// take a while on a big design).
    area: Vec<Polyline>,
    bounds: Bounds,
    pub(crate) shape: Outline,
    pub(crate) margin_mm: f64,
    pub(crate) paper: Paper,
    /// The options `sheet` was made with, and its header.
    made: Option<(Outline, f64, Paper)>,
    header: String,
    sheet: Result<Sheet, SheetError>,
    /// The toolbar button it was opened from, to hang below (None: from
    /// the File menu, in the middle, as Share's panel does).
    pub(crate) anchor: Option<egui::Rect>,
    /// Put in its place yet (on its first frame; then it can be dragged).
    placed: bool,
    /// Where its corner goes on the next frame: hung from `anchor`, once
    /// its first frame has said how wide it is.
    place: Option<Pos2>,
}

impl TemplateUi {
    /// The options as chosen, with the header and footer in this language
    /// (what [`template::default_labels`] says in English).
    fn options(&self) -> TemplateOptions {
        let shape = match self.shape {
            Outline::Contour => tr("contour"),
            Outline::Rectangle => tr("rectangle"),
        };
        TemplateOptions {
            shape: self.shape,
            margin_mm: self.margin_mm,
            paper: self.paper,
            header: tr!(
                "{title} · {width} × {height} mm · margin {margin} mm · {shape}",
                title = self.title,
                width = self.bounds.width().round() as i64,
                height = self.bounds.height().round() as i64,
                margin = self.margin_mm,
                shape = shape
            ),
            footer: tr("Print at actual size (100%). Check the scale on the rulers.").into(),
        }
    }

    /// Make the sheet again if an option changed since it was made.
    fn update(&mut self) {
        // (To the tenth the field shows, so the header says what's used.)
        self.margin_mm = (self.margin_mm * 10.0).round() / 10.0;
        let now = (self.shape, self.margin_mm, self.paper);
        if self.made != Some(now) {
            let o = self.options();
            self.sheet = template::sheet(&self.area, self.bounds, &o);
            self.header = o.header;
            self.made = Some(now);
        }
    }
}

/// What the window says when there's no sheet to save.
fn warning(e: &SheetError) -> String {
    match e {
        SheetError::Empty => tr("Nothing to print: the design has no stitches.").into(),
        SheetError::MarginOutOfRange => tr!("The margin must be between 0 and {max} mm.", max = MARGIN_MAX_MM),
        SheetError::DoesNotFit { paper, fits: Some(other) } => tr!(
            "Doesn't fit on {paper}: choose {other}.",
            paper = paper_name(*paper),
            other = paper_name(*other)
        ),
        SheetError::DoesNotFit { paper, fits: None } => {
            tr!("Doesn't fit on {paper}, even without a ruler.", paper = paper_name(*paper))
        }
    }
}

fn paper_name(p: Paper) -> &'static str {
    match p {
        Paper::A4 => "A4",
        Paper::Letter => tr("Letter"),
    }
}

/// The sheet on white paper of `size_mm`, as big as fits in `r`: what
/// prints, but for dashed lines, drawn solid (too fine to tell apart here).
fn paint(ui: &egui::Ui, r: egui::Rect, size_mm: (f64, f64), marks: &[Mark]) {
    let pad = space::M;
    let s = ((r.width() - 2.0 * pad) / size_mm.0 as f32).min((r.height() - 2.0 * pad) / size_mm.1 as f32);
    let paper = egui::Rect::from_center_size(r.center(), Vec2::new(size_mm.0 as f32, size_mm.1 as f32) * s);
    let painter = ui.painter_at(r);
    painter.rect_filled(paper.translate(Vec2::new(0.0, 1.5)), 1.0, Color32::from_black_alpha(40));
    painter.rect_filled(paper, 1.0, Color32::WHITE);
    let at = |p: P| paper.min + Vec2::new(p.x as f32, p.y as f32) * s;
    let gray = |g: f64| Color32::from_gray((g.clamp(0.0, 1.0) * 255.0).round() as u8);
    for m in marks {
        match m {
            Mark::Fill { rings, gray: g } => {
                let mut corners = Vec::new();
                crate::shapes_view::triangulate(rings, &mut corners);
                let mut mesh = egui::Mesh::default();
                for p in corners {
                    mesh.colored_vertex(at(p), gray(*g));
                }
                mesh.indices = (0..mesh.vertices.len() as u32).collect();
                painter.add(mesh);
            }
            Mark::Line { pts, closed, width_mm, gray: g, .. } => {
                let pts: Vec<Pos2> = pts.iter().map(|&p| at(p)).collect();
                let stroke = Stroke::new((*width_mm as f32 * s).max(0.5), gray(*g));
                painter.add(if *closed {
                    egui::Shape::closed_line(pts, stroke)
                } else {
                    egui::Shape::line(pts, stroke)
                });
            }
            Mark::Text { at: p, size_pt, align, text } => {
                let size = (*size_pt as f32 * 25.4 / 72.0 * s).max(MIN_TEXT);
                // Aligned by egui on the text as drawn: this font (and its
                // minimum size) is wider than the PDF's Helvetica estimate.
                // (`at` is the baseline: the text's box goes on below it
                // by about a quarter of its size.)
                let anchor = match align {
                    pdf::Align::Left => egui::Align2::LEFT_BOTTOM,
                    pdf::Align::Center => egui::Align2::CENTER_BOTTOM,
                    pdf::Align::Right => egui::Align2::RIGHT_BOTTOM,
                };
                painter.text(
                    at(*p) + Vec2::new(0.0, size * 0.25),
                    anchor,
                    text,
                    egui::FontId::proportional(size),
                    Color32::BLACK,
                );
            }
        }
    }
}

impl Studio {
    /// File › Print Template: the window, for the stitches as they are now.
    pub(crate) fn open_template(&mut self) {
        if let Err(e) = self.require_plan() {
            self.ws.status = e.to_string();
            return;
        }
        let mut t = TemplateUi {
            from: (0, 0),
            title: String::new(),
            area: Vec::new(),
            bounds: Bounds::empty(),
            shape: Outline::Contour,
            margin_mm: self.prefs.template_margin_mm,
            paper: self.prefs.template_paper,
            made: None,
            header: String::new(),
            sheet: Err(SheetError::Empty),
            anchor: None,
            placed: false,
            place: None,
        };
        self.take_design(&mut t);
        t.update();
        self.template = Some(t);
    }

    /// The design in front, as last planned, into the window: its sheet is
    /// made again.
    fn take_design(&self, t: &mut TemplateUi) {
        t.from = (self.ed.replans, self.session.rec);
        t.title = match self.ed.doc.name.as_str() {
            "" => tr("Untitled").to_string(),
            n => n.to_string(),
        };
        t.area = template::stitch_area(&self.ed.design);
        t.bounds = template::stitch_bounds(&self.ed.design);
        t.made = None;
    }

    /// The Print Template window.
    pub fn template_window(&mut self, ctx: &egui::Context) {
        let Some(mut t) = self.template.take() else {
            return;
        };
        if t.from != (self.ed.replans, self.session.rec) {
            self.take_design(&mut t);
        }
        let t = self.template.insert(t);
        t.update();
        // (A field being typed in takes Enter: see `trace_window`.)
        let typing = ctx.egui_wants_keyboard_input();
        let mut open = true;
        let (mut save, mut cancel) = (false, false);
        // Its top right under the toolbar button's right, as Share's panel
        // hangs; from the menu, in the middle. Each time it opens, there,
        // not where it was last dragged to.
        let hang = t.anchor.map(|r| egui::pos2(r.right() + 6.0, r.bottom() + 6.0));
        let first = !std::mem::replace(&mut t.placed, true);
        let id = egui::Id::unique("print-template-window");
        let center = egui::pos2(ctx.content_rect().center().x, 80.0);
        let put_at = match hang {
            // (Its width isn't known on its first frame: near enough for one.)
            Some(at) => t.place.take().or(first.then(|| egui::pos2(at.x - 700.0, at.y))),
            None => first.then_some(center),
        };
        let mut window = egui::Window::new(tr("Print Template"))
            .id(id)
            .title_frame(theme::title_frame(ctx))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            // (Over the bars too, as Share's panel: it hangs from the toolbar.)
            .constrain_to(ctx.content_rect());
        if hang.is_none() {
            window = window.pivot(egui::Align2::CENTER_TOP).default_pos(center);
        }
        if let Some(at) = put_at {
            // (Into its kept state as well: a window dragged by its title
            // bar puts back the position it kept over `current_pos`.)
            if let Some(mut kept) = egui::AreaState::load(ctx, id) {
                kept.pivot_pos = Some(at);
                ctx.memory_mut(|m| m.areas_mut().set_state(egui::LayerId::new(egui::Order::Middle, id), kept));
            }
            window = window.current_pos(at);
        }
        let shown = window
            .show(ctx, |ui| {
                let p = theme::pal_ui(ui);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = space::M;
                    // Preview.
                    ui.vertical(|ui| {
                        let (r, _) = ui.allocate_exact_size(PREVIEW, egui::Sense::hover());
                        let backdrop = if p.dark { Color32::from_rgb(28, 28, 30) } else { Color32::from_rgb(227, 227, 229) };
                        ui.painter().rect_filled(r, 6.0, backdrop);
                        match &t.sheet {
                            Ok(s) => paint(ui, r, (s.width_mm, s.height_mm), &s.marks),
                            Err(_) => paint(ui, r, t.paper.size_mm(), &[]),
                        }
                        ui.add_space(space::S);
                        // (The header, which is small on the sheet here.)
                        ui.allocate_ui(Vec2::new(PREVIEW.x, 14.0), |ui| {
                            ui.add(
                                egui::Label::new(egui::RichText::new(&t.header).size(11.0).color(p.secondary))
                                    .truncate(),
                            );
                        });
                    });
                    // Options.
                    ui.vertical(|ui| {
                        ui.set_width(280.0);
                        theme::form(ui, "template-form", |f| {
                            f.row(tr("Shape"), |ui, _| {
                                theme::segmented(
                                    ui,
                                    "template-shape",
                                    &mut t.shape,
                                    &[(Outline::Contour, tr("Contour")), (Outline::Rectangle, tr("Rectangle"))],
                                );
                            });
                            f.row(tr("Margin"), |ui, l| {
                                ui.add(
                                    egui::DragValue::new(&mut t.margin_mm)
                                        .range(0.0..=MARGIN_MAX_MM)
                                        .speed(0.05)
                                        .max_decimals(1)
                                        .suffix(" mm"),
                                )
                                .labelled_by(l);
                            });
                            f.row(tr("Paper"), |ui, _| {
                                theme::segmented(
                                    ui,
                                    "template-paper",
                                    &mut t.paper,
                                    &[(Paper::A4, paper_name(Paper::A4)), (Paper::Letter, paper_name(Paper::Letter))],
                                );
                            });
                        });
                        ui.add_space(space::S);
                        match &t.sheet {
                            Err(e) => {
                                ui.label(egui::RichText::new(warning(e)).color(p.error));
                            }
                            Ok(_) => {
                                theme::caption(
                                    ui,
                                    tr("Print at actual size (100%), then line the cross up with the hoop's center marks."),
                                );
                            }
                        }
                    });
                });
                ui.add_space(space::M);
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 24.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        let ready = t.sheet.is_ok();
                        save = ui
                            .add_enabled(
                                ready,
                                egui::Button::new(egui::RichText::new(tr("Save PDF…")).color(Color32::WHITE))
                                    .fill(p.accent),
                            )
                            .clicked()
                            || (ready && !typing && ui.input(|i| i.key_pressed(Key::Enter)));
                        cancel = ui.button(tr("Cancel")).clicked();
                    },
                );
            });
        if let (true, Some(at), Some(shown), Some(t)) = (first, hang, shown, self.template.as_mut()) {
            t.place = Some(egui::pos2(at.x - shown.response.rect.width(), at.y));
        }
        if save {
            let name = match self.ed.doc.name.as_str() {
                "" => "design",
                n => n,
            };
            let req = crate::file_dialog::Request::save()
                .filter("PDF", &["pdf"])
                .file_name(format!("{name}-template.pdf"))
                .directory(self.export_dir());
            self.file_dialog(req, crate::file_dialog::Then::Template);
        } else if cancel || !open {
            self.template = None;
        }
    }

    /// Save PDF's panel gave `path`: the sheet written there and opened.
    /// (On a failure the window stays, to try somewhere else.)
    pub(crate) fn save_template(&mut self, path: &Path) {
        let Some(t) = &self.template else {
            return;
        };
        let (margin, paper) = (t.margin_mm, t.paper);
        let written = match &t.sheet {
            Ok(sheet) => zigzag::safe_write::write(path, &pdf::write(sheet)).map_err(|e| e.to_string()),
            Err(e) => Err(warning(e)),
        };
        self.ws.status = match written {
            Ok(()) => {
                self.template = None;
                self.prefs.template_margin_mm = margin;
                self.prefs.template_paper = paper;
                self.prefs.save();
                // (Not in tests: no viewer opens.)
                if !cfg!(test) {
                    crate::sew::open_url(&path.to_string_lossy());
                }
                tr!("Saved the template to {file}", file = path.display())
            }
            Err(e) => tr!("Couldn't save the template: {error}", error = e),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Studio;
    use crate::commands::Action;
    use crate::file_dialog::Then;
    use eframe::egui::Vec2;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use zigzag::document::Document;
    use zigzag::formats::template::{Outline, Paper, SheetError};

    const SQUARE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
      <rect id="a" x="30" y="30" width="40" height="40" fill="#c00"/>
    </svg>"##;

    /// 250 × 280 mm: on neither paper, whatever's left out.
    const BIG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="300mm" viewBox="0 0 300 300">
      <rect id="a" x="20" y="10" width="250" height="280" fill="none" stroke="#000" stroke-width="0.5"/>
    </svg>"##;

    fn studio_with(svg: &str) -> Harness<'static, Studio> {
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
        h.run_steps(2);
        h.state_mut().set_document(Document::from_svg(svg, "t", None).unwrap());
        h.run_steps(4);
        h.state_mut().run_action(Action::PrintTemplate);
        h.run_steps(3);
        assert!(h.state().template.is_some(), "{}", h.state().ws.status);
        h
    }

    fn selected(h: &Harness<'_, Studio>, label: &str) -> bool {
        use eframe::egui::accesskit::{Role, Toggled};
        h.query_all_by_label(label)
            .any(|n| n.accesskit_node().role() == Role::Tab && n.accesskit_node().toggled() == Some(Toggled::True))
    }

    fn save_enabled(h: &Harness<'_, Studio>) -> bool {
        !h.get_by_label("Save PDF…").accesskit_node().is_disabled()
    }

    #[test]
    fn print_template_shows_the_sheet_and_saves_a_pdf() {
        let mut h = studio_with(SQUARE);
        assert!(selected(&h, "Contour") && !selected(&h, "Rectangle"));
        assert!(selected(&h, "A4"));
        assert!(
            h.query_all_by_label("Margin").any(|n| n.accesskit_node().numeric_value() == Some(2.0)),
            "the margin field says 2"
        );
        assert!(save_enabled(&h));
        h.query_all_by_label("Rectangle")
            .find(|n| n.accesskit_node().role() == eframe::egui::accesskit::Role::Tab)
            .unwrap()
            .click();
        h.run_steps(2);
        assert_eq!(h.state().template.as_ref().unwrap().shape, Outline::Rectangle);
        h.state_mut().template.as_mut().unwrap().margin_mm = 3.5;
        h.run_steps(2);
        assert!(save_enabled(&h));
        let dir = std::env::temp_dir().join(format!("zz-template-ui-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t-template.pdf");
        h.state_mut().file_chosen(Then::Template, Some(path.clone()), None);
        h.run_steps(2);
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        let s = h.state();
        assert!(s.template.is_none(), "saving closes the window");
        assert!(s.ws.status.starts_with("Saved the template to"), "{}", s.ws.status);
        assert_eq!(s.prefs.template_margin_mm, 3.5);
        assert_eq!(s.prefs.template_paper, Paper::A4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The toolbar's Print Template button opens the window, and a
    /// second click shuts it.
    #[test]
    fn the_toolbar_button_opens_and_shuts_the_window() {
        let mut h = studio_with(SQUARE);
        h.state_mut().template = None;
        h.run_steps(2);
        let click = |h: &Harness<'static, Studio>| {
            h.query_all_by_label("Print Template")
                .find(|n| n.accesskit_node().role() == eframe::egui::accesskit::Role::Button)
                .expect("the toolbar's Print Template button")
                .click()
        };
        click(&h);
        h.run_steps(3);
        assert!(h.state().template.is_some(), "{}", h.state().ws.status);
        // It hangs below the button at the window's right, not in the middle.
        let r = h.ctx.memory(|m| m.area_rect(egui::Id::unique("print-template-window"))).unwrap();
        let b = h.state().template.as_ref().unwrap().anchor.unwrap();
        assert!((r.right() - b.right() - 6.0).abs() < 2.0 && (r.top() - b.bottom() - 6.0).abs() < 2.0, "{r:?} under {b:?}");
        click(&h);
        h.run_steps(3);
        assert!(h.state().template.is_none());
    }

    /// The design changing while the window's open (here a whole other
    /// one, as an agent or another tab could) is what the sheet shows.
    #[test]
    fn print_template_follows_the_design() {
        let mut h = studio_with(SQUARE);
        let width = |h: &Harness<'_, Studio>| h.state().template.as_ref().unwrap().bounds.width();
        assert!((width(&h) - 40.0).abs() < 1.0, "{}", width(&h));
        h.state_mut().set_document(Document::from_svg(&SQUARE.replace("width=\"40\"", "width=\"60\""), "t", None).unwrap());
        for _ in 0..50 {
            h.run_steps(1);
            if (width(&h) - 60.0).abs() < 1.0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!((width(&h) - 60.0).abs() < 1.0, "{}", width(&h));
        let t = h.state().template.as_ref().unwrap();
        assert!(t.header.contains("60 × 40 mm"), "{}", t.header);
        assert!(t.sheet.is_ok());
    }

    #[test]
    fn print_template_says_when_it_does_not_fit() {
        let h = studio_with(BIG);
        assert!(!save_enabled(&h));
        let err = SheetError::DoesNotFit { paper: Paper::A4, fits: None };
        assert_eq!(h.state().template.as_ref().unwrap().sheet.as_ref().err(), Some(&err));
        assert!(h.query_by_label(&warning(&err)).is_some(), "the window says why");
    }
}
