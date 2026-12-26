//! Documents d'un projet : une rangée de pages A4 à défilement horizontal.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{self, Color32, CornerRadius, FontId, Key as Touch, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};
use hub_core::documents::{self, Document, Index, Kind};

use super::ago;
use super::filing::Ask;
use super::project::since;
use crate::jobs::{Job, Poll};
use crate::render::{self, Key, Preview, Previews};
use crate::{icons, theme, widgets};

const PAGE: Vec2 = vec2(153.0, 216.0);
const PAGE_NARROW: Vec2 = vec2(134.0, 189.0);
const GAP: f32 = theme::GAP_INSET;
/// Nom et date sous la page.
const CAPTION: f32 = theme::GAP_ICON + 18.0 + theme::GAP_TIGHT + 14.0;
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
    /// Sous-dossier montré, vide pour `Docs`.
    pub folder: String,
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

pub(super) enum Chosen {
    Document(Document),
    New,
    Folder,
    Edit(Document),
    File(Document, Ask),
}

impl Docs {
    pub fn new(ctx: &egui::Context, project: &Path) -> Docs {
        let mut docs = Docs {
            project: project.to_path_buf(),
            job: None,
            stop: Arc::default(),
            index: None,
            query: String::new(),
            folder: String::new(),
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

    /// Tous les sous-dossiers, ceux du dessus compris, dans l'ordre.
    pub fn folders(&self) -> Vec<String> {
        let mut all = BTreeSet::new();
        for d in self.index.iter().flat_map(|i| &i.documents) {
            let ends = d.folder.match_indices('/').map(|m| m.0).chain([d.folder.len()]);
            all.extend(ends.map(|e| d.folder[..e].to_owned()).filter(|f| !f.is_empty()));
        }
        all.into_iter().collect()
    }

    /// Sous-dossiers directs de `folder`, avec le nombre de documents de chacun.
    fn inside(&self, folder: &str) -> BTreeMap<String, usize> {
        let mut found = BTreeMap::new();
        for d in self.index.iter().flat_map(|i| &i.documents) {
            if let Some(name) = below(folder, &d.folder).and_then(|rest| rest.split('/').next()).filter(|n| !n.is_empty()) {
                *found.entry(name.to_owned()).or_insert(0) += 1;
            }
        }
        found
    }

    /// Renvoie le document à ouvrir.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<Chosen> {
        let narrow = ui.ctx().content_rect().width() < theme::NARROW_W;
        let page = if narrow { PAGE_NARROW } else { PAGE };
        let mut chosen = self.header(ui).then_some(Chosen::Folder);
        let Some(index) = &self.index else {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(theme::ICON));
                ui.label(RichText::new(t!("Recherche des documents…", "Looking for documents…")).color(theme::TEXT_MUTED()));
            });
            return chosen;
        };
        let partial = index.partial;
        // Le dossier montré a pu se vider.
        if !self.folder.is_empty() && !index.documents.iter().any(|d| below(&self.folder, &d.folder).is_some()) {
            self.folder.clear();
        }
        // Une recherche regarde partout.
        let searching = !self.query.trim().is_empty();
        let list: Vec<Document> = self.found(&self.query).filter(|d| searching || d.folder == self.folder).cloned().collect();
        let folders = if searching { BTreeMap::new() } else { self.inside(&self.folder) };
        // La zone déborde de la place de l'anneau de focus, qu'elle couperait sinon.
        const RING: f32 = 4.0;
        let place = ui.available_rect_before_wrap();
        let mut wide = ui.new_child(egui::UiBuilder::new().max_rect(place.expand2(vec2(RING, 0.0))).id_salt("rangee"));
        let area = egui::ScrollArea::horizontal().id_salt("rangee").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        let out = area.show(&mut wide, |ui| {
            let scroll = std::mem::take(&mut self.scroll);
            if scroll != 0.0 {
                ui.scroll_with_delta(vec2(-scroll, 0.0));
            }
            egui::Frame::new().inner_margin(egui::Margin::symmetric(RING as i8, 0)).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    if new(ui, page) {
                        chosen = Some(Chosen::New);
                    }
                    for (name, n) in &folders {
                        if folder(ui, page, name, *n) {
                            self.folder = if self.folder.is_empty() { name.clone() } else { format!("{}/{name}", self.folder) };
                            self.scroll = f32::MIN / 4.0;
                        }
                    }
                    if list.is_empty() {
                        self.returning = None;
                    } else if let Some(c) = self.pages(ui, &list, page) {
                        chosen = Some(c);
                    }
                });
            });
        });
        let (at, width) = (out.state.clamped_offset().x, out.inner_rect.width());
        let room = (at > 0.5, at + width < out.content_size.x - 0.5);
        if room != self.room {
            self.room = room;
            ui.ctx().request_repaint();
        }
        ui.advance_cursor_after_rect(Rect::from_min_size(place.min, vec2(place.width(), out.content_size.y)));
        if partial {
            ui.label(RichText::new(t!("Liste incomplète : un dossier est illisible, ou il y a trop de documents.", "Incomplete list.")).small().color(theme::TEXT_FAINT()));
        }
        chosen
    }

    /// Vrai pour ouvrir le dossier `Docs`.
    fn header(&mut self, ui: &mut egui::Ui) -> bool {
        let mut folder = false;
        ui.horizontal(|ui| {
            ui.set_min_height(theme::ROW);
            icons::show(ui, &icons::DOCUMENT, theme::ICON_BIG, theme::ACCENT());
            if self.folder.is_empty() {
                ui.label(RichText::new(t!("Documents", "Documents")).font(theme::title_font(theme::SECTION)));
            } else {
                self.path(ui);
            }
            folder = icons::small_button(ui, &icons::FOLDER, t!("Ouvrir le dossier Docs : ce qu'il contient apparaît ici", "Open the Docs folder: its content appears here"), true)
                .clicked();
            ui.spacing_mut().item_spacing.x = GAP;
            // Recherche puis flèches, dans l'ordre de Tab.
            const FIELD: f32 = 144.0;
            if self.index.as_ref().is_none_or(|i| i.documents.is_empty()) {
                return;
            }
            let arrows = self.room.0 || self.room.1;
            let used = FIELD + if arrows { 2.0 * (theme::ROW + ui.spacing().item_spacing.x) } else { 0.0 };
            ui.add_space((ui.available_width() - used).max(0.0));
            if widgets::search_field(ui, &mut self.query, FIELD, t!("Rechercher par nom (Ctrl+F)", "Search by name (Ctrl+F)")).changed() {
                self.scroll = f32::MIN / 4.0;
            }
            if !arrows {
                return;
            }
            for (icon, label, room, step) in [(&icons::BACK, t!("Précédents", "Previous"), self.room.0, -STEP), (&icons::NEXT, t!("Suivants", "Next"), self.room.1, STEP)] {
                if icons::small_button(ui, icon, label, room).clicked() {
                    self.scroll = step;
                }
            }
        });
        folder
    }

    /// Chemin du dossier montré : chaque nom y ramène.
    fn path(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = theme::GAP_TIGHT;
        let mut to = None;
        let names: Vec<&str> = self.folder.split('/').collect();
        for (i, name) in std::iter::once(t!("Documents", "Documents")).chain(names.iter().copied()).enumerate() {
            // Chemin profond : seuls le début et les deux derniers noms, pour laisser sa place à la recherche.
            if i > 0 && i + 1 < names.len() {
                continue;
            }
            if i > 0 {
                icons::show(ui, &icons::NEXT, theme::ICON, theme::TEXT_MUTED());
            }
            let last = i == names.len();
            let text = RichText::new(name).font(theme::title_font(theme::SECTION)).color(if last { theme::TEXT() } else { theme::TEXT_MUTED() });
            if last {
                ui.add(egui::Label::new(text).truncate());
            } else {
                let resp = ui.add(egui::Label::new(text).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                theme::focus_ring(ui.painter(), &resp, resp.rect, 3);
                if resp.clicked() {
                    to = Some(names[..i].join("/"));
                }
            }
        }
        if let Some(to) = to {
            self.folder = to;
            self.scroll = f32::MIN / 4.0;
        }
        ui.spacing_mut().item_spacing.x = theme::GAP;
    }

    fn pages(&mut self, ui: &mut egui::Ui, list: &[Document], page: Vec2) -> Option<Chosen> {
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
            if d.kind == Kind::Other {
                tip += t!("\nS'ouvre avec l'application par défaut", "\nOpens with the default app");
            }
            tip += t!("\nClic droit, ou F2 renommer, F6 déplacer, Suppr", "\nRight click, or F2 rename, F6 move, Del");
            if resp.has_focus() {
                let hit = |key| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
                if hit(Touch::F2) {
                    chosen = Some(Chosen::File(d.clone(), Ask::Rename));
                } else if hit(Touch::F6) {
                    chosen = Some(Chosen::File(d.clone(), Ask::Move));
                } else if hit(Touch::Delete) {
                    chosen = Some(Chosen::File(d.clone(), Ask::Delete));
                }
            }
            resp.context_menu(|ui| {
                ui.spacing_mut().item_spacing.y = theme::GAP_TIGHT;
                let all = [
                    (d.kind == Kind::Markdown, &icons::PENCIL, t!("Modifier", "Edit"), Chosen::Edit(d.clone())),
                    (true, &icons::DOCUMENT, t!("Renommer", "Rename"), Chosen::File(d.clone(), Ask::Rename)),
                    (true, &icons::FOLDER, t!("Déplacer", "Move"), Chosen::File(d.clone(), Ask::Move)),
                    (true, &icons::TRASH, t!("Supprimer", "Delete"), Chosen::File(d.clone(), Ask::Delete)),
                ];
                for (_, icon, label, what) in all.into_iter().filter(|a| a.0) {
                    if widgets::item(ui, icon, label, "") {
                        chosen = Some(what);
                        ui.close();
                    }
                }
            });
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked() {
                chosen = Some(Chosen::Document(d.clone()));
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

/// Reste du chemin `folder` une fois dans `above`. `None` : ailleurs.
fn below<'a>(above: &str, folder: &'a str) -> Option<&'a str> {
    if above.is_empty() {
        return Some(folder);
    }
    let rest = folder.strip_prefix(above)?;
    if rest.is_empty() { Some(rest) } else { rest.strip_prefix('/') }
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
            icons::paint(&p, Rect::from_center_size(at(-theme::GAP_PART), Vec2::splat(theme::GAP_PART)), &icons::WARNING, theme::DANGER());
            p.text(at(theme::GAP_ICON), egui::Align2::CENTER_CENTER, t!("Illisible", "Unreadable"), theme::title_font(theme::BODY), theme::TEXT());
            let cause = p.layout(cause.clone(), FontId::proportional(theme::DETAIL), theme::TEXT_MUTED(), page.x - 2.0 * theme::GAP);
            p.galley(at(theme::GAP_BLOCK) - vec2(cause.size().x / 2.0, 0.0), cause, theme::TEXT_MUTED());
        }
        None if d.kind == Kind::Other => {
            p.rect_filled(sheet, RADIUS, theme::SURFACE_HI());
            icons::paint(&p, Rect::from_center_size(at(-theme::GAP_PART), Vec2::splat(theme::GAP_PART)), &icons::DOCUMENT, theme::TEXT_MUTED());
            let ext = d.path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            p.text(at(theme::GAP_ICON), egui::Align2::CENTER_CENTER, format!(".{ext}"), theme::title_font(theme::BODY), theme::TEXT());
        }
        None => {
            p.rect_filled(sheet, RADIUS, theme::SURFACE_HI());
            egui::Spinner::new().paint_at(ui, Rect::from_center_size(sheet.center(), Vec2::splat(theme::ICON_BIG)));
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
    line(&d.name, theme::BODY, theme::TEXT(), theme::GAP_ICON);
    line(date, theme::DETAIL, theme::TEXT_MUTED(), theme::GAP_ICON + 18.0 + theme::GAP_TIGHT);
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
            (theme::title_font(if line.starts_with("# ") { 16.5 } else { 12.75 }), title.trim().to_owned())
        } else {
            let bullet = ["- ", "* ", "+ "].iter().find_map(|b| line.strip_prefix(b)).map(|l| format!("• {l}"));
            (FontId::proportional(10.5), bullet.unwrap_or_else(|| line.to_owned())) // hors échelle : aperçu
        };
        let text = if code { text } else { text.replace("**", "").replace('`', "") };
        job.append(&(text + "\n"), 0.0, egui::TextFormat::simple(font, theme::BG()));
    }
    job
}

/// Page vide « + », la première de la rangée. Vrai au clic.
fn new(ui: &mut egui::Ui, page: Vec2) -> bool {
    let (rect, resp) = ui.allocate_exact_size(page + vec2(0.0, CAPTION), Sense::click());
    if resp.gained_focus() {
        ui.scroll_to_rect(rect.expand(4.0), None);
    }
    let label = t!("Nouveau document", "New document");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let sheet = Rect::from_min_size(rect.min, page);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(sheet, 3, theme::SURFACE_HI());
    }
    let r = sheet.shrink(0.5);
    let path = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    let ink = if resp.hovered() { theme::TEXT() } else { theme::CONTROL_BORDER() };
    p.extend(Shape::dashed_line(&path, Stroke::new(1.0, ink), 4.0, 4.0));
    icons::paint(p, Rect::from_center_size(sheet.center(), Vec2::splat(theme::GAP_PART)), &icons::PLUS, theme::TEXT());
    p.text(sheet.left_bottom() + vec2(0.0, theme::GAP_ICON), egui::Align2::LEFT_TOP, t!("Nouveau", "New"), FontId::proportional(theme::BODY), theme::TEXT());
    theme::focus_ring(p, &resp, sheet, 3);
    resp.on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Un sous-dossier. Vrai au clic.
fn folder(ui: &mut egui::Ui, page: Vec2, name: &str, n: usize) -> bool {
    let (rect, resp) = ui.allocate_exact_size(page + vec2(0.0, CAPTION), Sense::click());
    if resp.gained_focus() {
        ui.scroll_to_rect(rect.expand(4.0), None);
    }
    let count = if n > 1 { t!(format!("{n} documents"), format!("{n} documents")) } else { t!("1 document", "1 document").to_owned() };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!(format!("Dossier {name}, {count}"), format!("Folder {name}, {count}"))));
    let sheet = Rect::from_min_size(rect.min, page);
    let p = ui.painter();
    let (fill, border) = if resp.hovered() { (theme::SURFACE_HI(), theme::TEXT()) } else { (theme::SURFACE(), theme::BORDER()) };
    p.rect(sheet, 3, fill, Stroke::new(1.0, border), StrokeKind::Inside);
    icons::paint(p, Rect::from_center_size(sheet.center(), Vec2::splat(theme::ICON_HUGE)), &icons::FOLDER, theme::TEXT_MUTED());
    let line = |text: &str, size: f32, color: Color32, y: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(size), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(page.x);
        p.galley(pos2(sheet.left(), sheet.bottom() + y), p.layout_job(job), color);
    };
    line(name, theme::BODY, theme::TEXT(), theme::GAP_ICON);
    line(&count, theme::DETAIL, theme::TEXT_MUTED(), theme::GAP_ICON + 18.0 + theme::GAP_TIGHT);
    theme::focus_ring(p, &resp, sheet, 3);
    resp.on_hover_text(name).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sous_dossiers() {
        let at = |folder: &str| Document { path: PathBuf::new(), name: String::new(), place: String::new(), folder: folder.into(), kind: Kind::Other, size: 0, modified: None };
        let mut docs = Docs::new(&egui::Context::default(), Path::new("/absent/a.uproject"));
        docs.index = Some(Index { documents: ["", "Niveaux/Port", "Niveaux", "Niveaux bis", "Réunions"].map(at).into(), partial: false });
        assert_eq!(docs.folders(), ["Niveaux", "Niveaux bis", "Niveaux/Port", "Réunions"]);
        assert_eq!(docs.inside("").into_iter().collect::<Vec<_>>(), [("Niveaux".into(), 2), ("Niveaux bis".into(), 1), ("Réunions".into(), 1)]);
        assert_eq!(docs.inside("Niveaux").into_iter().collect::<Vec<_>>(), [("Port".into(), 1)]);
    }

    #[test]
    fn debut_de_markdown_sans_signes() {
        let job = markdown("# Forêt\n\n- **un** `deux`\n```\n# pas un titre\n```\n#hashtag\n## Fin", 100.0);
        assert_eq!(job.text, "Forêt\n\n• un deux\n# pas un titre\n#hashtag\nFin\n");
        assert_eq!(job.sections[0].format.font_id.size, 16.5);
    }
}
