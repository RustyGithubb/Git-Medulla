//! Affichage d'un document Markdown : une colonne de texte, défilante.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Align, Color32, CornerRadius, FontId, Galley, Key, Label, Modifiers, Rect, Role, Sense, Shape, Stroke, StrokeKind, UiBuilder, Vec2, pos2, vec2};

use super::Picture;
use crate::jobs::{Job, Poll};
use crate::markdown::{Alignment, Block, Link, Row, Span};
use crate::{icons, render, theme};

/// Largeur de la colonne à 100 %.
const COLUMN: f32 = 640.0;
const GAP: f32 = theme::GAP_INSET;
const INDENT: f32 = theme::GAP_BLOCK;
/// Images lues en même temps, et gardées en plus de celles à l'écran.
const READING: usize = 2;
const KEPT: usize = 8;
/// Plus grand côté d'une image, en pixels.
const IMAGE_SIDE: u32 = 2048;

pub(super) struct View {
    blocks: Vec<Block>,
    /// Hauteur de chaque bloc, pour ne dessiner que ceux à l'écran.
    heights: Vec<f32>,
    /// Largeur et zoom de ces hauteurs.
    laid_out: (f32, f32),
    /// Premier bloc à l'écran, et part déjà passée.
    top: (usize, f32),
    images: HashMap<PathBuf, Slot>,
    /// Tailles des images déjà lues : leur place reste réservée.
    sizes: HashMap<PathBuf, Vec2>,
    /// Blocs avec un lien, toujours présents pour que Tab les atteigne.
    linked: Vec<bool>,
    /// Dossier du projet.
    root: PathBuf,
    /// Pas encore affiché : egui garde le défilement du document précédent.
    fresh: bool,
    /// Part du document à montrer, demandée de l'extérieur, et hauteur défilable.
    wanted: Option<f32>,
    room: f32,
}

enum Slot {
    Waiting,
    Reading(Job<Result<render::Picture, String>>),
    Ready(Result<Picture, String>),
}

/// Ce que partagent les blocs pendant le dessin.
struct Env<'a> {
    zoom: f32,
    images: &'a mut HashMap<PathBuf, Slot>,
    sizes: &'a HashMap<PathBuf, Vec2>,
    seen: HashSet<PathBuf>,
    clicked: Option<Link>,
}

impl View {
    pub fn new(blocks: Vec<Block>, root: PathBuf) -> View {
        let linked = blocks.iter().map(has_link).collect();
        View { blocks, heights: Vec::new(), laid_out: (0.0, 0.0), top: (0, 0.0), images: HashMap::new(), sizes: HashMap::new(), linked, root, fresh: true, wanted: None, room: 0.0 }
    }

    /// Nouveau contenu du même document : les images et le défilement restent.
    pub fn replace(&mut self, blocks: Vec<Block>) {
        self.linked = blocks.iter().map(has_link).collect();
        self.blocks = blocks;
        self.heights.clear();
    }

    /// Montre le passage à la part `at` du document, de 0 à 1.
    pub fn follow(&mut self, at: f32) {
        self.wanted = Some(at);
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Renvoie le lien cliqué.
    pub fn show(&mut self, ui: &mut egui::Ui, area: Rect, zoom: f32) -> Option<Link> {
        self.read_images(ui.ctx());
        let width = (area.width() - 32.0).min(COLUMN * zoom).max(40.0).floor();
        let relaid = self.laid_out != (width, zoom);
        if relaid {
            self.laid_out = (width, zoom);
            self.heights.clear();
        }
        let mut env = Env { zoom, images: &mut self.images, sizes: &self.sizes, seen: HashSet::new(), clicked: None };
        let (blocks, linked, heights, top) = (&self.blocks, &self.linked, &mut self.heights, &mut self.top);
        let gap = GAP * zoom;
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            let mut scroll = egui::ScrollArea::vertical().id_salt("texte").auto_shrink(false);
            if std::mem::take(&mut self.fresh) {
                scroll = scroll.vertical_scroll_offset(0.0);
            } else if let Some(at) = self.wanted.take() {
                scroll = scroll.vertical_scroll_offset(at * self.room);
            }
            let out = scroll.show(ui, |ui| {
                scroll_keys(ui, area.height());
                let start = ui.cursor().min + vec2(((area.width() - width) / 2.0).floor(), 8.0);
                let clip = ui.clip_rect();
                let column = Rect::from_min_size(start, vec2(width, f32::INFINITY));
                ui.scope_builder(UiBuilder::new().max_rect(column), |ui| {
                    ui.spacing_mut().item_spacing.y = gap;
                    let mut first = None;
                    for (i, block) in blocks.iter().enumerate() {
                        let y = ui.cursor().top();
                        let known = heights.get(i).copied();
                        let height = match known {
                            Some(h) if !linked[i] && (y + h < clip.top() || y > clip.bottom()) => {
                                ui.allocate_space(vec2(width, h));
                                h
                            }
                            _ => ui.push_id(i, |ui| draw(ui, block, &mut env, theme::TEXT())).response.rect.height(),
                        };
                        match heights.get_mut(i) {
                            Some(h) => *h = height,
                            None => heights.push(height),
                        }
                        // Le haut de l'écran reste sur le même passage quand la mise en page change.
                        if relaid && i == top.0 {
                            let target = Rect::from_min_size(pos2(start.x, y + height * top.1), vec2(1.0, clip.height()));
                            ui.scroll_to_rect_animation(target, Some(Align::TOP), egui::style::ScrollAnimation::none());
                        }
                        if first.is_none() && y + height + gap > clip.top() {
                            first = Some((i, ((clip.top() - y) / height.max(1.0)).clamp(0.0, 1.0)));
                        }
                    }
                    if let Some(first) = first.filter(|_| !relaid) {
                        *top = first;
                    }
                    ui.add_space(theme::GAP_BLOCK);
                });
            });
            self.room = (out.content_size.y - out.inner_rect.height()).max(0.0);
        });
        let Env { seen, clicked, .. } = env;
        if relaid {
            ui.ctx().request_repaint();
        }
        if self.images.len() > seen.len() + KEPT {
            // Une lecture en cours compte toujours dans `READING`.
            self.images.retain(|file, slot| seen.contains(file) || matches!(slot, Slot::Reading(_)));
        }
        clicked
    }

    fn read_images(&mut self, ctx: &egui::Context) {
        for (file, slot) in &mut self.images {
            let Slot::Reading(job) = slot else { continue };
            let result = match job.poll() {
                Poll::Waiting => continue,
                Poll::Done(r) => r,
                Poll::Lost => Err(t!("Lecture interrompue", "Reading interrupted").to_owned()),
            };
            let picture = result.map(|p| Picture::new(ctx, p));
            if let Ok(p) = &picture {
                self.sizes.insert(file.clone(), p.size);
            }
            *slot = Slot::Ready(picture);
        }
        let mut free = READING.saturating_sub(self.images.values().filter(|s| matches!(s, Slot::Reading(_))).count());
        for (file, slot) in &mut self.images {
            if free > 0 && matches!(slot, Slot::Waiting) {
                let (path, root, side) = (file.clone(), self.root.clone(), IMAGE_SIDE.min(ctx.input(|i| i.max_texture_side) as u32));
                *slot = Slot::Reading(Job::start(ctx, move || render::picture_inside(&path, &root, side)));
                free -= 1;
            }
        }
    }
}

fn has_link(block: &Block) -> bool {
    let text = |t: &Vec<Span>| t.iter().any(|s| s.link.is_some());
    match block {
        Block::Heading(_, t) | Block::Paragraph(t) => text(t),
        Block::Quote(blocks) => blocks.iter().any(has_link),
        Block::List { items, .. } => items.iter().any(|i| i.blocks.iter().any(has_link)),
        Block::Table { rows, .. } => rows.iter().flatten().any(text),
        Block::Code(_) | Block::Image { .. } | Block::Rule => false,
    }
}

/// Défilement au clavier, sauf si un champ ou un lien a le focus.
fn scroll_keys(ui: &egui::Ui, page: f32) {
    if ui.memory(|m| m.focused().is_some() || m.top_modal_layer().is_some()) {
        return;
    }
    let delta = ui.input_mut(|i| {
        let mut hit = |key| f32::from(u8::from(i.consume_key(Modifiers::NONE, key)));
        60.0 * (hit(Key::ArrowUp) - hit(Key::ArrowDown)) + 0.9 * page * (hit(Key::PageUp) - hit(Key::PageDown)) + 1e7 * (hit(Key::Home) - hit(Key::End))
    });
    if delta != 0.0 {
        ui.scroll_with_delta(vec2(0.0, delta));
    }
}

fn draw(ui: &mut egui::Ui, block: &Block, env: &mut Env, color: Color32) {
    let zoom = env.zoom;
    match block {
        Block::Heading(level, text) => {
            let size = [28.0, 18.0, 16.0, 14.0][usize::from(level.saturating_sub(1).min(3))];
            rich(ui, text, size, true, color, env);
        }
        Block::Paragraph(text) => rich(ui, text, theme::BODY, false, color, env),
        Block::Code(code) => {
            let frame = egui::Frame::new().fill(theme::SURFACE()).stroke(Stroke::new(1.0, theme::BORDER())).corner_radius(theme::RADIUS).inner_margin(theme::GAP_INSET * zoom);
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::horizontal().id_salt("code").show(ui, |ui| {
                    let format = TextFormat { line_height: Some(13.0 * zoom * 1.5), ..TextFormat::simple(FontId::monospace(13.0 * zoom), color) }; // hors échelle : aperçu
                    ui.add(Label::new(LayoutJob::single_section(code.clone(), format)).extend());
                });
            });
        }
        Block::Quote(blocks) => {
            let rect = indented(ui, 16.0 * zoom, 0, |ui| draw_all(ui, blocks, env, theme::TEXT_MUTED()));
            let bar = Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
            ui.painter().rect_filled(bar, CornerRadius::same(1), theme::CONTROL_BORDER());
        }
        Block::List { start, items } => {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = theme::GAP_ICON * zoom;
                for (i, item) in items.iter().enumerate() {
                    let line = Rect::from_min_size(ui.cursor().min, vec2((INDENT - 8.0) * zoom, theme::BODY * LINE * zoom));
                    match (item.checked, start) {
                        (Some(checked), _) => checkbox(ui, line, checked, zoom),
                        (None, Some(n)) => {
                            let number = format!("{}.", n.saturating_add(i as u64));
                            ui.painter().text(line.right_center(), egui::Align2::RIGHT_CENTER, number, theme::text_font(theme::BODY * zoom), theme::TEXT_MUTED());
                        }
                        (None, None) => {
                            ui.painter().circle_filled(line.center(), 2.0 * zoom, theme::TEXT_MUTED());
                        }
                    }
                    let rect = indented(ui, INDENT * zoom, i, |ui| draw_all(ui, &item.blocks, env, color));
                    // Point sans texte.
                    if rect.height() == 0.0 {
                        ui.add_space(line.height());
                    }
                }
            });
        }
        Block::Table { align, rows } => table(ui, align, rows, env, color),
        Block::Image { file, alt } => image(ui, file, alt, env),
        Block::Rule => {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, theme::BORDER()));
        }
    }
}

/// Chaque bloc a son propre identifiant : deux liens ou tableaux voisins resteraient sinon liés.
fn draw_all(ui: &mut egui::Ui, blocks: &[Block], env: &mut Env, color: Color32) {
    for (i, block) in blocks.iter().enumerate() {
        ui.push_id(i, |ui| draw(ui, block, env, color));
    }
}

/// Contenu décalé vers la droite. Renvoie le cadre, décalage compris.
fn indented(ui: &mut egui::Ui, by: f32, salt: usize, body: impl FnOnce(&mut egui::Ui)) -> Rect {
    let min = ui.cursor().min;
    let width = (ui.available_width() - by).max(40.0);
    let inner = Rect::from_min_size(min + vec2(by, 0.0), vec2(width, f32::INFINITY));
    let rect = ui.scope_builder(UiBuilder::new().id_salt(salt).max_rect(inner), body).response.rect;
    Rect::from_min_max(min, rect.max.max(min))
}

fn checkbox(ui: &egui::Ui, line: Rect, checked: bool, zoom: f32) {
    let square = Rect::from_center_size(line.center(), Vec2::splat(13.0 * zoom)); // hors échelle : aperçu
    ui.painter().rect_stroke(square, CornerRadius::same(3), Stroke::new(1.0, theme::CONTROL_BORDER()), StrokeKind::Inside);
    if checked {
        icons::paint(ui.painter(), square.shrink(1.0), &icons::CHECK, theme::TEXT());
    }
}

/// Interligne, en part de la taille du texte.
const LINE: f32 = 1.6;

fn layout(ui: &egui::Ui, text: &[Span], size: f32, bold: bool, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    for s in text {
        let font = match (s.code, bold || s.bold) {
            (true, _) => FontId::monospace(size * 0.93),
            (false, true) => theme::title_font(size),
            (false, false) => theme::text_font(size),
        };
        let color = if s.link.is_some() { theme::LINK() } else { color };
        let format = TextFormat {
            line_height: Some(size * if size > 20.0 { 1.3 } else { LINE }),
            italics: s.italic,
            strikethrough: if s.strike { Stroke::new(1.0, color) } else { Stroke::NONE },
            valign: Align::Center,
            ..TextFormat::simple(font, color)
        };
        job.append(&s.text, 0.0, format);
    }
    ui.painter().layout_job(job)
}

/// Texte mis en forme, sélectionnable, avec ses liens.
fn rich(ui: &mut egui::Ui, text: &[Span], size: f32, bold: bool, color: Color32, env: &mut Env) {
    let galley = layout(ui, text, size * env.zoom, bold, color, ui.available_width());
    place(ui, text, &galley, env);
}

/// Pose le texte mis en page, le fond du code et les liens.
fn place(ui: &mut egui::Ui, text: &[Span], galley: &Arc<Galley>, env: &mut Env) {
    let under = ui.painter().add(Shape::Noop);
    let at = ui.add(Label::new(galley.clone()).selectable(true)).rect.min.to_vec2();
    let mut start = 0;
    let mut code = Vec::new();
    for s in text {
        let end = start + s.text.chars().count();
        if s.code {
            code.extend(line_rects(galley, start..end).into_iter().map(|r| Shape::rect_filled(r.translate(at).expand2(vec2(2.0, 1.0)), 3, theme::SURFACE_HI())));
        }
        start = end;
    }
    ui.painter().set(under, Shape::Vec(code));
    links(ui, text, galley, at, env);
}

/// Un lien sur plusieurs lignes n'a qu'un arrêt de Tab.
fn links(ui: &egui::Ui, text: &[Span], galley: &Galley, at: Vec2, env: &mut Env) {
    let mut start = 0;
    for part in text.chunk_by(|a, b| a.link == b.link) {
        let end = start + part.iter().map(|s| s.text.chars().count()).sum::<usize>();
        if let Some(link) = &part[0].link {
            let tip = match link {
                Link::Web(url) => url.clone(),
                Link::File(file) => file.display().to_string(),
            };
            let label: String = part.iter().map(|s| s.text.as_str()).collect();
            let mut whole: Option<egui::Response> = None;
            let rects = line_rects(galley, start..end);
            for (n, rect) in rects.iter().enumerate() {
                let sense = if n == 0 { Sense::click() } else { Sense::CLICK };
                let rect = rect.translate(at);
                ui.painter().hline(rect.x_range(), rect.bottom() - 1.0, Stroke::new(1.0, theme::LINK()));
                let resp = ui.interact(rect, ui.scope_id().with((at.x as i32, "lien", start, n)), sense);
                if n == 0 {
                    resp.widget_info(|| egui::WidgetInfo::labeled(Role::Link, true, &label));
                    if resp.gained_focus() {
                        ui.scroll_to_rect(resp.rect.expand(24.0), None);
                    }
                    for r in &rects {
                        theme::focus_ring(ui.painter(), &resp, r.translate(at), 2);
                    }
                }
                whole = Some(match whole {
                    Some(w) => w.union(resp),
                    None => resp,
                });
            }
            if whole.is_some_and(|w| w.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked()) {
                env.clicked = Some(link.clone());
            }
        }
        start = end;
    }
}

/// Cadre au plus près du texte, ligne par ligne, d'une suite de caractères.
fn line_rects(galley: &Galley, chars: std::ops::Range<usize>) -> Vec<Rect> {
    let mut rects = Vec::new();
    let mut n = 0;
    for row in &galley.rows {
        let glyphs = &row.row.glyphs;
        let (from, to) = (chars.start.max(n), chars.end.min(n + glyphs.len()));
        if from < to {
            let (first, last) = (&glyphs[from - n], &glyphs[to - 1 - n]);
            let left = row.pos.x + first.pos.x;
            let top = row.pos.y + first.pos.y - first.font_ascent;
            rects.push(Rect::from_min_max(pos2(left, top), pos2(row.pos.x + last.pos.x + last.advance_width, top + first.font_height)));
        }
        n += glyphs.len() + usize::from(row.ends_with_newline);
    }
    rects
}

/// Colonnes ajustées au contenu ; les plus larges cèdent la place qui manque.
fn table(ui: &mut egui::Ui, align: &[Alignment], rows: &[Row], env: &mut Env, color: Color32) {
    let zoom = env.zoom;
    let pad = vec2(theme::GAP_INSET, theme::GAP) * zoom;
    let size = theme::BODY * zoom;
    let mut widths = vec![0.0_f32; align.len()];
    for (r, row) in rows.iter().enumerate() {
        for (w, cell) in widths.iter_mut().zip(row) {
            *w = w.max(layout(ui, cell, size, r == 0, color, f32::INFINITY).size().x.ceil() + 1.0);
        }
    }
    let room = ui.available_width() - 2.0 * pad.x * widths.len() as f32;
    let limit = shared_limit(&widths, room).max(60.0 * zoom);
    widths.iter_mut().for_each(|w| *w = w.min(limit));

    egui::ScrollArea::horizontal().id_salt("tableau").show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let total = widths.iter().sum::<f32>() + 2.0 * pad.x * widths.len() as f32;
        let frame_top = ui.cursor().min;
        for (r, row) in rows.iter().enumerate() {
            let cells: Vec<Arc<Galley>> = row.iter().zip(&widths).map(|(cell, w)| layout(ui, cell, size, r == 0, color, *w)).collect();
            let height = cells.iter().map(|g| g.size().y).fold(size * LINE, f32::max) + 2.0 * pad.y;
            let (rect, _) = ui.allocate_exact_size(vec2(total, height), Sense::hover());
            if r == 0 {
                ui.painter().rect_filled(rect, CornerRadius::ZERO, theme::SURFACE_HI());
            } else {
                ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, theme::BORDER()));
            }
            let mut x = rect.left();
            for (c, galley) in cells.iter().enumerate() {
                let free = (widths[c] - galley.size().x).max(0.0);
                let shift = match align[c] {
                    Alignment::Right => free,
                    Alignment::Center => free / 2.0,
                    _ => 0.0,
                };
                let at = pos2(x + pad.x + shift, rect.top() + pad.y);
                let cell = Rect::from_min_size(at, galley.size());
                let mut child = ui.new_child(UiBuilder::new().id_salt((r, c)).max_rect(cell));
                place(&mut child, &row[c], galley, env);
                x += widths[c] + 2.0 * pad.x;
            }
        }
        let frame = Rect::from_min_max(frame_top, pos2(frame_top.x + total, ui.min_rect().bottom()));
        ui.painter().rect_stroke(frame, CornerRadius::ZERO, Stroke::new(1.0, theme::BORDER()), StrokeKind::Inside);
    });
}

/// Largeur maximale d'une colonne pour que toutes tiennent dans `room`.
fn shared_limit(widths: &[f32], room: f32) -> f32 {
    let mut sorted = widths.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut left = room;
    for (i, w) in sorted.iter().enumerate() {
        let share = left / (sorted.len() - i) as f32;
        if *w > share {
            return share.floor();
        }
        left -= w;
    }
    f32::INFINITY
}

fn image(ui: &mut egui::Ui, file: &Path, alt: &str, env: &mut Env) {
    let name = || if alt.is_empty() { file.file_name().unwrap_or_default().to_string_lossy().into_owned() } else { alt.to_owned() };
    let (rect, resp) = match env.sizes.get(file) {
        Some(size) => {
            let natural = *size / ui.pixels_per_point() * env.zoom;
            ui.allocate_exact_size(natural * (ui.available_width() / natural.x).min(1.0), Sense::hover())
        }
        None => {
            let message = match env.images.get(file) {
                Some(Slot::Ready(Err(cause))) => format!("{} : {cause}", name()),
                _ => t!("Ouverture de l'image…", "Opening the image…").to_owned(),
            };
            let frame = egui::Frame::new().fill(theme::SURFACE()).stroke(Stroke::new(1.0, theme::BORDER())).corner_radius(theme::RADIUS).inner_margin(theme::GAP_INSET);
            let resp = frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new(message).color(theme::TEXT_MUTED()));
            });
            (resp.response.rect, resp.response)
        }
    };
    // Hors de l'écran : pas lue, et oubliée si la mémoire est comptée.
    if !ui.is_rect_visible(rect) {
        return;
    }
    env.seen.insert(file.to_path_buf());
    let slot = env.images.entry(file.to_path_buf()).or_insert(Slot::Waiting);
    match slot {
        Slot::Ready(Ok(picture)) => {
            resp.widget_info(|| egui::WidgetInfo::labeled(Role::Image, true, name()));
            picture.paint(ui.painter(), rect);
            if !alt.is_empty() {
                resp.on_hover_text(alt);
            }
        }
        // Lancée à l'image suivante, dès qu'une place se libère.
        Slot::Waiting => ui.ctx().request_repaint(),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colonnes_partagees() {
        assert_eq!(shared_limit(&[50.0, 60.0], 200.0), f32::INFINITY);
        assert_eq!(shared_limit(&[50.0, 300.0, 400.0], 250.0), 100.0);
    }

    /// Document de référence dessiné sans fenêtre, à plusieurs zooms ; l'image absente est expliquée.
    #[test]
    fn dessin_sans_erreur() {
        let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/docs");
        let blocks = render::markdown(&docs.join("reference.md"), &docs).unwrap();
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut view = View::new(blocks, docs.clone());
        for zoom in [1.0, 1.0, 4.0, 0.5] {
            for _ in 0..40 {
                let area = Rect::from_min_size(egui::Pos2::ZERO, vec2(700.0, 3000.0));
                let input = egui::RawInput { screen_rect: Some(area), ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| assert!(view.show(ui, area, zoom).is_none()));
                out.textures_delta.clear();
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            assert_eq!(view.heights.len(), view.blocks.len());
        }
        let state = |name: &str| view.images.iter().find(|(f, _)| f.ends_with(name)).map(|(_, s)| matches!(s, Slot::Ready(Ok(_))));
        assert_eq!((state("carte.png"), state("absente.png")), (Some(true), Some(false)));
    }

    #[test]
    fn liens_sur_deux_lignes() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let spans = [Span { text: "Avant\n".into(), ..Default::default() }, Span { text: "un lien assez long".into(), ..Default::default() }];
            let galley = layout(ui, &spans, 14.0, false, Color32::WHITE, 70.0);
            let rects = line_rects(&galley, 6..24);
            assert_eq!(rects.len(), galley.rows.len() - 1);
            assert!(rects.iter().all(|r| r.left() < 1.0 && r.width() > 10.0 && r.top() > 1.0));
        });
        out.textures_delta.clear();
    }

    fn frame(ctx: &egui::Context, view: &mut View, height: f32, events: Vec<egui::Event>) -> Option<Link> {
        let area = Rect::from_min_size(egui::Pos2::ZERO, vec2(700.0, height));
        let mut clicked = None;
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(area), events, ..Default::default() }, |ui| clicked = view.show(ui, area, 1.0));
        out.textures_delta.clear();
        clicked
    }

    /// Tab passe par chaque lien, même hors de l'écran, et Entrée ouvre celui qui a le focus.
    #[test]
    fn tab_atteint_chaque_lien() {
        let root = std::env::temp_dir();
        let text = format!("- [a](a.md)\n- [b](b.md)\n\n> [c](c.md)\n>\n> [d](d.md)\n\n{}[e](e.md)\n", "texte\n\n".repeat(200));
        let mut view = View::new(crate::markdown::parse(&text, &root, &root).unwrap(), root.clone());
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let key = |key| vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }];
        frame(&ctx, &mut view, 300.0, vec![]);
        for name in ["a", "b", "c", "d", "e"] {
            frame(&ctx, &mut view, 300.0, key(Key::Tab));
            frame(&ctx, &mut view, 300.0, vec![]);
            assert_eq!(frame(&ctx, &mut view, 300.0, key(Key::Enter)), Some(Link::File(root.join(format!("{name}.md")))));
        }
    }

    #[test]
    fn un_nouveau_document_s_ouvre_en_haut() {
        let root = std::env::temp_dir();
        let new = || View::new(crate::markdown::parse(&"texte\n\n".repeat(200), &root, &root).unwrap(), root.clone());
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let end = vec![egui::Event::Key { key: Key::End, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }];
        let mut first = new();
        frame(&ctx, &mut first, 300.0, vec![]);
        frame(&ctx, &mut first, 300.0, end);
        (0..100).for_each(|_| _ = frame(&ctx, &mut first, 300.0, vec![]));
        assert!(first.top.0 > 100, "{:?}", first.top);
        let mut second = new();
        (0..3).for_each(|_| _ = frame(&ctx, &mut second, 300.0, vec![]));
        assert_eq!(second.top.0, 0);
    }

    /// Une image n'est lue qu'une fois à l'écran, et jamais à travers un lien du disque.
    #[test]
    fn images_lues_a_l_ecran_seulement() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        let text = (0..50).map(|i| format!("- ![x]({i}.png)\n")).collect::<String>();
        let mut view = View::new(crate::markdown::parse(&text, &root, &root).unwrap(), root.clone());
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        frame(&ctx, &mut view, 300.0, vec![]);
        assert!((1..12).contains(&view.images.len()), "{}", view.images.len());

        #[cfg(unix)]
        {
            let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/docs/Schémas").canonicalize().unwrap();
            std::os::unix::fs::symlink(&docs, root.join("dehors")).unwrap();
            assert!(render::picture(&root.join("dehors/carte.png"), 100).is_ok());
            assert_eq!(render::picture_inside(&root.join("dehors/carte.png"), &root, 100).err().unwrap(), "Hors du projet");
            assert!(render::picture_inside(&docs.join("carte.png"), &docs, 100).is_ok());
        }
    }
}
