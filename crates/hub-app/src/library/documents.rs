//! Documents d'un projet : une rangée de pages A4 à défilement horizontal.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{self, Color32, CornerRadius, FontId, Key as Touch, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};
use hub_core::documents::{self, Document, Index, Kind};

use super::ago;
use super::project::since;
use crate::jobs::{Job, Poll};
use crate::render::{self, Key, Preview, Previews};
use crate::{icons, theme, widgets};

const PAGE: Vec2 = vec2(144.0, 204.0);
const PAGE_NARROW: Vec2 = vec2(100.0, 141.0);
const GAP: f32 = 12.0;
/// Nom et date sous la page.
const CAPTION: f32 = 34.0;
/// Défilement d'un clic sur une flèche.
const STEP: f32 = 420.0;
/// Aperçus gardés en mémoire, en plus de ceux à l'écran.
const KEPT: usize = 120;

enum Shown {
    Page(egui::TextureHandle),
    Text(String),
}

pub(super) struct Docs {
    pub project: PathBuf,
    job: Option<Job<Option<Index>>>,
    stop: Arc<AtomicBool>,
    pub index: Option<Index>,
    query: String,
    previews: Previews,
    /// `None` : demandé, pas encore reçu.
    ready: HashMap<Key, Option<Result<Shown, String>>>,
    /// Défilement demandé par une flèche.
    scroll: f32,
    /// Peut défiler vers la gauche, vers la droite.
    room: (bool, bool),
    /// Document quitté au clavier, qui reprend le focus.
    pub returning: Option<PathBuf>,
}

impl Drop for Docs {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub(super) struct Chosen {
    pub document: Document,
}

impl Docs {
    pub fn new(ctx: &egui::Context, project: &Path) -> Docs {
        let mut docs = Docs {
            project: project.to_path_buf(),
            job: None,
            stop: Arc::default(),
            index: None,
            query: String::new(),
            previews: Previews::start(ctx),
            ready: HashMap::new(),
            scroll: 0.0,
            room: (false, false),
            returning: None,
        };
        docs.refresh(ctx);
        docs
    }

    /// Relit la liste ; l'ancienne reste affichée en attendant.
    pub fn refresh(&mut self, ctx: &egui::Context) {
        self.stop.store(true, Ordering::Relaxed);
        self.stop = Arc::default();
        let (stop, project) = (self.stop.clone(), self.project.clone());
        self.job = Some(Job::start(ctx, move || documents::index(&project, || stop.load(Ordering::Relaxed))));
    }

    /// Relève les travaux terminés.
    pub fn update(&mut self, ctx: &egui::Context) {
        match self.job.as_ref().map(Job::poll) {
            Some(Poll::Done(index)) => {
                self.job = None;
                if let Some(index) = index {
                    self.index = Some(index);
                }
            }
            Some(Poll::Lost) => {
                self.job = None;
                self.index.get_or_insert_with(|| Index { partial: true, ..Index::default() });
            }
            _ => {}
        }
        for (key, result) in self.previews.received() {
            let shown = result.map(|p| match p {
                Preview::Page(image) => Shown::Page(ctx.load_texture(key.0.display().to_string(), image, egui::TextureOptions::LINEAR)),
                Preview::Text(text) => Shown::Text(text),
            });
            self.ready.insert(key, Some(shown));
        }
    }

    /// Documents dont le nom correspond à la recherche.
    pub fn found<'a>(&'a self, query: &'a str) -> impl Iterator<Item = &'a Document> {
        self.index.iter().flat_map(|i| &i.documents).filter(move |d| documents::matches(&d.name, query))
    }

    /// Renvoie le document à ouvrir.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<Chosen> {
        let narrow = ui.ctx().content_rect().width() < theme::NARROW_W;
        let page = if narrow { PAGE_NARROW } else { PAGE };
        self.header(ui);
        let Some(index) = &self.index else {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0));
                ui.label(RichText::new(t!("Recherche des documents…", "Looking for documents…")).color(theme::TEXT_MUTED()));
            });
            return None;
        };
        let partial = index.partial;
        let list: Vec<Document> = self.found(&self.query).cloned().collect();
        if list.is_empty() {
            let text = if self.query.trim().is_empty() {
                t!("Aucun document dans ce projet.", "No document in this project.")
            } else {
                t!("Aucun document ne porte ce nom.", "No document has this name.")
            };
            empty(ui, text);
            self.room = (false, false);
        }
        let mut chosen = None;
        if !list.is_empty() {
            let area = egui::ScrollArea::horizontal().id_salt("rangee").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
            let out = area.show(ui, |ui| {
                let scroll = std::mem::take(&mut self.scroll);
                if scroll != 0.0 {
                    ui.scroll_with_delta(vec2(-scroll, 0.0));
                }
                // Place de l'anneau de focus.
                egui::Frame::new().inner_margin(4).show(ui, |ui| ui.horizontal_top(|ui| chosen = self.pages(ui, &list, page)));
            });
            let (at, width) = (out.state.clamped_offset().x, out.inner_rect.width());
            self.room = (at > 0.5, at + width < out.content_size.x - 0.5);
        }
        if partial {
            ui.label(RichText::new(t!("Liste incomplète : un dossier est illisible, ou il y a trop de documents.", "Incomplete list.")).small().color(theme::TEXT_FAINT()));
        }
        chosen
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.set_min_height(30.0);
            icons::show(ui, &icons::DOCUMENT, 16.0, theme::TEXT_MUTED());
            ui.label(RichText::new(t!("Documents", "Documents")).font(theme::title_font(15.0)));
            // Recherche puis flèches, dans l'ordre de Tab.
            const FIELD: f32 = 160.0;
            ui.add_space((ui.available_width() - FIELD - 2.0 * 28.0 - 2.0 * ui.spacing().item_spacing.x - 4.0).max(0.0));
            if widgets::search_field(ui, &mut self.query, FIELD, t!("Rechercher par nom (Ctrl+F)", "Search by name (Ctrl+F)")).changed() {
                self.scroll = f32::MIN / 4.0;
            }
            for (icon, label, room, step) in [(&icons::BACK, t!("Précédents", "Previous"), self.room.0, -STEP), (&icons::NEXT, t!("Suivants", "Next"), self.room.1, STEP)] {
                if icons::small_button(ui, icon, label, room).clicked() {
                    self.scroll = step;
                }
            }
        });
    }

    fn pages(&mut self, ui: &mut egui::Ui, list: &[Document], page: Vec2) -> Option<Chosen> {
        ui.spacing_mut().item_spacing.x = GAP;
        let mut chosen = None;
        let mut focused = None;
        let mut places = Vec::with_capacity(list.len());
        let mut visible = HashSet::new();
        for (i, d) in list.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(page + vec2(0.0, CAPTION), Sense::click());
            places.push((resp.id, rect));
            let returning = self.returning.as_ref() == Some(&d.path);
            if returning {
                resp.request_focus();
            }
            // Un focus demandé ici n'est pas annoncé par `gained_focus`.
            if returning || resp.gained_focus() {
                ui.scroll_to_rect(rect.expand(4.0), None);
            }
            if resp.has_focus() {
                focused = Some(i);
                let filter = egui::EventFilter { horizontal_arrows: true, ..Default::default() };
                ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, filter));
            }
            let date = date(d);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, t!(format!("{}, modifié {date}", d.name), format!("{}, modified {date}", d.name))));
            if ui.is_rect_visible(rect) {
                let px = |v: f32| (v * ui.pixels_per_point().clamp(1.0, 3.0)).round() as u32;
                let size = (px(page.x), px(page.y));
                let key = render::key(d, size);
                if d.kind != Kind::Other && !self.ready.contains_key(&key) {
                    self.previews.ask(d, size);
                    self.ready.insert(key.clone(), None);
                }
                paint(ui, rect, page, d, &date, self.ready.get(&key).and_then(Option::as_ref), &resp);
                visible.insert(key);
            }
            let mut tip = format!("{}\n{date}", d.place);
            if matches!(d.kind, Kind::Pdf | Kind::Other) {
                tip += t!("\nS'ouvre avec l'application par défaut", "\nOpens with the default app");
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked() {
                chosen = Some(Chosen { document: d.clone() });
            }
        }
        self.returning = None;
        if let Some(i) = focused {
            let last = places.len() - 1;
            let next = ui.input_mut(|input| {
                let mut hit = |key| input.consume_key(egui::Modifiers::NONE, key);
                if hit(Touch::ArrowRight) {
                    Some((i + 1).min(last))
                } else if hit(Touch::ArrowLeft) {
                    Some(i.saturating_sub(1))
                } else if hit(Touch::Home) {
                    Some(0)
                } else if hit(Touch::End) {
                    Some(last)
                } else {
                    None
                }
            });
            if let Some(n) = next {
                let (id, rect) = places[n];
                ui.memory_mut(|m| m.request_focus(id));
                ui.scroll_to_rect(rect.expand(4.0), None);
            }
        }
        if self.ready.len() > visible.len() + KEPT {
            // Ceux en cours de calcul restent : ils seraient demandés deux fois.
            self.ready.retain(|k, v| v.is_none() || visible.contains(k));
        }
        chosen
    }
}

pub(super) fn date(d: &Document) -> String {
    d.modified.map(|t| ago(since(t))).unwrap_or_default()
}

/// Une page, son nom et sa date.
fn paint(ui: &egui::Ui, rect: Rect, page: Vec2, d: &Document, date: &str, preview: Option<&Result<Shown, String>>, resp: &egui::Response) {
    const RADIUS: CornerRadius = CornerRadius::same(3);
    let sheet = Rect::from_min_size(rect.min, page);
    let p = ui.painter().with_clip_rect(sheet.expand(6.0).intersect(ui.clip_rect()));
    let at = |dy: f32| sheet.center() + vec2(0.0, dy);
    let mut border = theme::BORDER();
    match preview {
        Some(Ok(Shown::Page(texture))) => {
            let paper = if d.kind == Kind::Pdf { Color32::WHITE } else { theme::DOC_PAPER() };
            p.rect_filled(sheet, RADIUS, paper);
            // Une petite image n'est pas agrandie.
            let size = texture.size_vec2() / ui.pixels_per_point();
            let size = size * (page.x / size.x).min(page.y / size.y).min(1.0);
            let shape = egui::epaint::RectShape::filled(Rect::from_center_size(sheet.center(), size), if size == page { RADIUS } else { CornerRadius::ZERO }, Color32::WHITE);
            p.add(shape.with_texture(texture.id(), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))));
        }
        Some(Ok(Shown::Text(text))) => {
            p.rect_filled(sheet, RADIUS, theme::DOC_PAPER());
            let inner = sheet.shrink(page.x * 0.07);
            p.with_clip_rect(inner.intersect(p.clip_rect())).galley(inner.min, p.layout_job(markdown(text, inner.width())), theme::BG());
        }
        Some(Err(cause)) => {
            border = theme::DANGER();
            p.rect_filled(sheet, RADIUS, theme::SURFACE_HI());
            icons::paint(&p, Rect::from_center_size(at(-34.0), Vec2::splat(32.0)), &icons::WARNING, theme::DANGER());
            p.text(at(4.0), egui::Align2::CENTER_CENTER, t!("Illisible", "Unreadable"), theme::title_font(16.0), theme::TEXT());
            let cause = p.layout(cause.clone(), FontId::proportional(12.0), theme::TEXT_MUTED(), page.x - 12.0);
            p.galley(at(20.0) - vec2(cause.size().x / 2.0, 0.0), cause, theme::TEXT_MUTED());
        }
        None if d.kind == Kind::Other => {
            p.rect_filled(sheet, RADIUS, theme::SURFACE_HI());
            icons::paint(&p, Rect::from_center_size(at(-34.0), Vec2::splat(32.0)), &icons::DOCUMENT, theme::TEXT_MUTED());
            let ext = d.path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            p.text(at(4.0), egui::Align2::CENTER_CENTER, format!(".{ext}"), theme::title_font(16.0), theme::TEXT());
            p.text(at(28.0), egui::Align2::CENTER_CENTER, t!("Sans aperçu", "No preview"), FontId::proportional(12.0), theme::TEXT_MUTED());
        }
        None => {
            p.rect_filled(sheet, RADIUS, theme::SURFACE_HI());
            egui::Spinner::new().paint_at(ui, Rect::from_center_size(at(-12.0), Vec2::splat(20.0)));
            p.text(at(16.0), egui::Align2::CENTER_CENTER, t!("Aperçu en cours…", "Preview in progress…"), FontId::proportional(12.0), theme::TEXT_MUTED());
        }
    }
    if resp.hovered() {
        border = theme::TEXT();
    }
    p.rect_stroke(sheet, RADIUS, Stroke::new(1.0, border), StrokeKind::Inside);
    theme::focus_ring(ui.painter(), resp, sheet, 3);

    let line = |text: &str, size: f32, color: Color32, y: f32| {
        let format = egui::TextFormat::simple(FontId::proportional(size), color);
        let mut job = egui::text::LayoutJob::single_section(text.to_owned(), format);
        job.wrap = egui::text::TextWrapping::truncate_at_width(page.x);
        ui.painter().galley(pos2(sheet.left(), sheet.bottom() + y), ui.painter().layout_job(job), color);
    };
    line(&d.name, 12.0, theme::TEXT(), 4.0);
    line(date, 11.0, theme::TEXT_MUTED(), 20.0);
}

/// Début du texte, sans les signes de mise en forme : titres en gras, puces.
fn markdown(text: &str, width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    let mut code = false;
    for line in text.lines().take(60) {
        let line = line.trim();
        if line.starts_with("```") {
            code = !code;
            continue;
        }
        let title = line.trim_start_matches('#');
        let is_title = !code && title.len() < line.len() && title.starts_with(' ');
        let (font, text) = if is_title {
            (theme::title_font(if line.starts_with("# ") { 11.0 } else { 8.5 }), title.trim().to_owned())
        } else {
            let bullet = ["- ", "* ", "+ "].iter().find_map(|b| line.strip_prefix(b)).map(|l| format!("• {l}"));
            (FontId::proportional(7.0), bullet.unwrap_or_else(|| line.to_owned()))
        };
        let text = if code { text } else { text.replace("**", "").replace('`', "") };
        job.append(&(text + "\n"), 0.0, egui::TextFormat::simple(font, theme::BG()));
    }
    job
}

/// Cadre pointillé.
fn empty(ui: &mut egui::Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    let r = rect.shrink(1.0);
    let path = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    ui.painter().extend(Shape::dashed_line(&path, Stroke::new(1.0, theme::CONTROL_BORDER()), 4.0, 4.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::centered_and_justified(egui::Direction::TopDown)), |ui| {
        ui.label(RichText::new(text).color(theme::TEXT_MUTED()));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debut_de_markdown_sans_signes() {
        let job = markdown("# Forêt\n\n- **un** `deux`\n```\n# pas un titre\n```\n#hashtag\n## Fin", 100.0);
        assert_eq!(job.text, "Forêt\n\n• un deux\n# pas un titre\n#hashtag\nFin\n");
        assert_eq!(job.sections[0].format.font_id.size, 11.0);
    }
}
