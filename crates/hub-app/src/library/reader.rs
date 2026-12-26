//! Lecteur d'images, de Markdown et de PDF : le document, une ligne d'outils, rien d'autre.

mod editing;
mod format;
mod markdown;
mod pdf;

pub(super) use editing::Editing;

use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, Key, Modifiers, Rect, RichText, Sense, Vec2, pos2, vec2};
use hub_core::documents::{self, Document, Kind};
use hub_core::projects::launch;

use super::Library;
use crate::app::Page;
use crate::jobs::{Job, Poll};
use crate::markdown::{Block, Link};
use crate::pdf::{Book, Event};
use crate::{icons, render, theme, widgets};

const ZOOM: (f32, f32) = (0.5, 4.0);
const STEP: f32 = 0.25;

struct Picture {
    /// Taille d'origine, en pixels.
    size: Vec2,
    /// De la plus grande à la plus petite.
    levels: Vec<egui::TextureHandle>,
}

impl Picture {
    fn new(ctx: &egui::Context, p: render::Picture) -> Picture {
        Picture { size: vec2(p.size.0 as f32, p.size.1 as f32), levels: p.levels.into_iter().map(|l| ctx.load_texture("lecteur", l, egui::TextureOptions::LINEAR)).collect() }
    }

    /// Dessine la plus petite version encore assez fine.
    fn paint(&self, painter: &egui::Painter, rect: Rect) {
        let needed = rect.width() * painter.pixels_per_point();
        let texture = self.levels.iter().rev().find(|t| t.size_vec2().x >= needed).unwrap_or(&self.levels[0]);
        painter.image(texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
}

enum Loading {
    Image(Job<Result<render::Picture, String>>),
    /// Avec le dossier du projet.
    Text(Job<Result<Vec<Block>, String>>, PathBuf),
    /// Vide une fois le livre remis à son affichage.
    Pdf(Option<Book>),
}

enum Content {
    Image(Picture),
    Text(Box<markdown::View>),
    Pdf(Box<pdf::View>),
}

pub(super) struct Reader {
    file: PathBuf,
    job: Option<Loading>,
    content: Option<Result<Content, String>>,
    /// Pixels d'écran par pixel d'image, ou agrandissement du texte. `None` : ajusté.
    zoom: Option<f32>,
    pan: Vec2,
    query: String,
    /// Champ de recherche déplié, en fenêtre étroite.
    searching: bool,
    /// Le Hub sait modifier ce document.
    editable: bool,
}

impl Reader {
    fn new(ctx: &egui::Context, project: &Path, file: &Path) -> Reader {
        let path = file.to_path_buf();
        let kind = documents::kind(file);
        let job = if kind == Some(Kind::Pdf) {
            Loading::Pdf(Some(Book::open(ctx, file)))
        } else if kind == Some(Kind::Markdown) {
            let root = project.parent().unwrap_or(project).to_path_buf();
            let dir = root.clone();
            Loading::Text(Job::start(ctx, move || render::markdown(&path, &dir)), root)
        } else {
            let max = ctx.input(|i| i.max_texture_side) as u32;
            Loading::Image(Job::start(ctx, move || render::picture(&path, max)))
        };
        Reader {
            file: file.to_path_buf(),
            job: Some(job),
            content: None,
            zoom: None,
            pan: Vec2::ZERO,
            query: String::new(),
            searching: false,
            editable: documents::is_editable(project, file),
        }
    }

    fn update(&mut self, ctx: &egui::Context) {
        let result = match &mut self.job {
            None => return,
            Some(Loading::Image(job)) => match job.poll() {
                Poll::Waiting => return,
                Poll::Done(r) => r.map(|p| Content::Image(Picture::new(ctx, p))),
                Poll::Lost => Err(t!("Lecture interrompue", "Reading interrupted").to_owned()),
            },
            Some(Loading::Text(job, root)) => match job.poll() {
                Poll::Waiting => return,
                Poll::Done(r) => r.map(|b| Content::Text(Box::new(markdown::View::new(b, root.clone())))),
                Poll::Lost => Err(t!("Lecture interrompue", "Reading interrupted").to_owned()),
            },
            Some(Loading::Pdf(book)) => match book.as_ref().map_or(Err(()), Book::event) {
                Ok(Some(Event::Opened(Ok(sizes)))) => {
                    let Some(book) = book.take() else { return };
                    Ok(Content::Pdf(Box::new(pdf::View::new(book, sizes))))
                }
                Ok(Some(Event::Opened(Err(e)))) => Err(e),
                Ok(_) => return,
                Err(()) => Err(t!("Lecture interrompue", "Reading interrupted").to_owned()),
            },
        };
        self.job = None;
        self.content = Some(result);
    }
}

enum Action {
    Back { keyboard: bool },
    OpenElsewhere,
    Edit,
    Go(PathBuf),
}

impl Library {
    /// Renvoie la page suivante si l'utilisateur quitte le document.
    pub fn document_page(&mut self, ui: &mut egui::Ui, project: &Path, file: &Path) -> Option<Page> {
        if let Ok(page) = self.editing_page(ui, project, file) {
            return page;
        }
        if self.reader.as_ref().is_none_or(|r| r.file != file) {
            self.reader = Some(Reader::new(ui.ctx(), project, file));
        }
        let reader = self.reader.as_mut()?;
        reader.update(ui.ctx());
        let mut action = None;
        let stage_top = toolbar(ui, reader, self.docs.as_ref(), &mut action);
        if let Some((_, e)) = self.open_error.as_ref().filter(|(f, _)| f == project) {
            widgets::error(ui, e);
        }
        let area = ui.available_rect_before_wrap();
        let area = Rect::from_min_max(pos2(area.left(), area.top().max(stage_top)), area.max);
        stage(ui, reader, area, &mut action);
        match action? {
            Action::Back { keyboard } => Some(self.leave_document(project, file, keyboard)),
            Action::OpenElsewhere => {
                self.launched(project, launch::open_document(file));
                None
            }
            Action::Edit => {
                self.edit(&ui.ctx().clone(), project, file);
                None
            }
            Action::Go(d) => self.open_document(project, &d),
        }
    }

    /// Retour au projet ; au clavier, le focus revient sur le document quitté.
    pub fn leave_document(&mut self, project: &Path, file: &Path, keyboard: bool) -> Page {
        self.close_editing();
        if let Some(docs) = &mut self.docs {
            docs.returning = keyboard.then(|| file.to_path_buf());
        }
        Page::Project(project.to_path_buf())
    }

    /// Image, Markdown et PDF : dans le Hub. Autres formats : avec l'application du système.
    pub fn open_document(&mut self, project: &Path, file: &Path) -> Option<Page> {
        if matches!(documents::kind(file), Some(Kind::Image | Kind::Markdown | Kind::Pdf)) {
            self.open_error = None;
            return Some(Page::Document { project: project.to_path_buf(), file: file.to_path_buf() });
        }
        self.launched(project, launch::open_document(file));
        None
    }
}

/// Ligne d'outils. Renvoie son bord bas.
fn toolbar(ui: &mut egui::Ui, reader: &mut Reader, docs: Option<&super::documents::Docs>, action: &mut Option<Action>) -> f32 {
    let narrow = ui.ctx().content_rect().width() < theme::NARROW_W;
    let ready = match &reader.content {
        Some(Ok(Content::Text(view))) => !view.is_empty(),
        content => matches!(content, Some(Ok(_))),
    };
    let key = ui.scope_id().with(("outils", narrow, ready));
    // Le nom prend la place que les outils laissent (mesurée à l'image précédente).
    let tools: f32 = ui.data(|d| d.get_temp(key)).unwrap_or(ui.available_width());
    let row = ui.horizontal(|ui| {
        ui.set_min_height(theme::ROW);
        let tip = t!("Retour (Échap)", "Back (Esc)");
        let back = if narrow { icons::small_button(ui, &icons::BACK, tip, true) } else { ui.button(t!("‹  Retour", "‹  Back")).on_hover_text(tip) };
        if back.clicked() {
            *action = Some(Action::Back { keyboard: back.has_focus() });
        }
        let name = reader.file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let width = (ui.available_width() - tools - ui.spacing().item_spacing.x).max(40.0);
        ui.allocate_ui_with_layout(vec2(width, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(width);
            ui.add(egui::Label::new(RichText::new(&name).font(theme::title_font(theme::BODY))).truncate()).on_hover_text(reader.file.display().to_string());
        });
        let start = ui.cursor().left();
        if let Some(Ok(Content::Pdf(view))) = &mut reader.content {
            page_buttons(ui, view, narrow);
        }
        // En fenêtre étroite, la recherche se replie en loupe ; dépliée, elle prend la place du zoom.
        let folded = narrow && !reader.searching && reader.query.is_empty();
        if ready {
            let (steps, reset) = if !narrow || folded { zoom_buttons(ui, narrow) } else { (0, false) };
            zoom_keys(ui, reader, steps, reset);
        }
        let tip = t!("Fichier par nom (Ctrl+F)", "File by name (Ctrl+F)");
        if folded {
            let keys = ui.memory(|m| m.top_modal_layer().is_none()) && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F));
            reader.searching = icons::small_button(ui, &icons::SEARCH, tip, true).clicked() || keys;
        } else {
            let field = widgets::search_field(ui, &mut reader.query, 170.0, tip);
            if field.lost_focus() {
                reader.searching = false;
            } else if field.has_focus() {
                reader.searching = true;
            } else if narrow && reader.searching {
                // Il vient d'être déplié.
                field.request_focus();
            }
            results(ui, reader, docs, &field, action);
        }
        if reader.editable && matches!(reader.content, Some(Ok(Content::Text(_)))) {
            let label = t!("Modifier", "Edit");
            let edit = if narrow { icons::small_button(ui, &icons::PENCIL, label, true) } else { ui.button(label) };
            if edit.clicked() {
                *action = Some(Action::Edit);
            }
        }
        let tip = t!("Ouvrir avec l'application par défaut", "Open with the default app");
        let open = if narrow { icons::small_button(ui, &icons::ELSEWHERE, tip, true) } else { ui.button(t!("Ouvrir ailleurs", "Open elsewhere")).on_hover_text(tip) };
        if open.clicked() {
            *action = Some(Action::OpenElsewhere);
        }
        open.rect.right() - start
    });
    if (row.inner - tools).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(key, row.inner));
        ui.ctx().request_repaint();
    }
    row.response.rect.bottom() + 8.0
}

/// Page précédente, numéro, page suivante.
fn page_buttons(ui: &mut egui::Ui, view: &mut pdf::View, narrow: bool) {
    let button = |ui: &mut egui::Ui, view: &mut pdf::View, forward: bool| {
        let can = view.can_turn(forward);
        let tip = match (forward, can) {
            (true, true) => t!("Page suivante (Page bas, →)", "Next page (Page Down, →)"),
            (true, false) => t!("Dernière page", "Last page"),
            (false, true) => t!("Page précédente (Page haut, ←)", "Previous page (Page Up, ←)"),
            (false, false) => t!("Première page", "First page"),
        };
        if icons::small_button(ui, if forward { &icons::NEXT } else { &icons::BACK }, tip, can).clicked() {
            view.turn(ui.ctx(), forward);
        }
    };
    button(ui, view, false);
    let width = if narrow { 72.0 } else { 120.0 };
    ui.allocate_ui_with_layout(vec2(width, 28.0), egui::Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| ui.label(view.label(narrow)));
    button(ui, view, true);
}

/// Paliers demandés, et retour à la taille ajustée.
fn zoom_buttons(ui: &mut egui::Ui, narrow: bool) -> (i32, bool) {
    let mut steps = 0;
    if icons::small_button(ui, &icons::MINUS, t!("Zoom arrière (Ctrl+−)", "Zoom out (Ctrl+−)"), true).clicked() {
        steps -= 1;
    }
    let shown = shown_zoom(ui);
    ui.allocate_ui_with_layout(vec2(theme::GAP_VOID, theme::ROW), egui::Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| {
        ui.label(format!("{:.0} %", shown * 100.0))
    });
    if icons::small_button(ui, &icons::PLUS, t!("Zoom avant (Ctrl++)", "Zoom in (Ctrl++)"), true).clicked() {
        steps += 1;
    }
    let tip = t!("Ajuster (Ctrl+0)", "Fit (Ctrl+0)");
    let fit = if narrow {
        icons::small_button(ui, &icons::FIT, tip, true)
    } else {
        ui.add(egui::Button::new(RichText::new(t!("Ajuster", "Fit")).color(theme::TEXT_MUTED())).frame_when_inactive(false)).on_hover_text(tip)
    };
    (steps, fit.clicked())
}

fn shown_zoom(ui: &egui::Ui) -> f32 {
    ui.data(|d| d.get_temp(zoom_key())).unwrap_or(1.0)
}

/// Ajoute les touches aux boutons, qui peuvent être repliés, puis change le zoom.
fn zoom_keys(ui: &egui::Ui, reader: &mut Reader, mut steps: i32, mut reset: bool) {
    let shown = shown_zoom(ui);
    // Le zoom de toute l'interface d'egui utilise les mêmes touches : elles sont prises ici.
    ui.input_mut(|i| {
        let mut hit = |key| i.consume_key(Modifiers::COMMAND, key);
        steps += i32::from(hit(Key::Plus) || hit(Key::Equals)) - i32::from(hit(Key::Minus));
        reset |= hit(Key::Num0);
    });
    if reset {
        reader.zoom = None;
        reader.pan = Vec2::ZERO;
    } else if steps != 0 {
        // Sous 50 % : l'image entière ; texte et livre s'arrêtent là.
        let least = (!matches!(reader.content, Some(Ok(Content::Image(_))))).then_some(ZOOM.0);
        reader.zoom = step(shown, steps > 0).or(least);
        reader.pan = pan_at(reader.pan, Vec2::ZERO, reader.zoom.unwrap_or(shown) / shown);
    }
}

/// Palier suivant. `None` : plus petit que le premier palier.
fn step(zoom: f32, up: bool) -> Option<f32> {
    // Marge pour les arrondis : 0,7499 compte comme 0,75.
    let new = if up { ((zoom / STEP + 0.01).floor() + 1.0) * STEP } else { ((zoom / STEP - 0.01).ceil() - 1.0) * STEP };
    (up || new >= ZOOM.0).then(|| new.clamp(ZOOM.0, ZOOM.1))
}

fn zoom_key() -> egui::Id {
    egui::Id::unique("zoom_du_lecteur")
}

/// Décalage à prendre en changeant de zoom pour que le point `at`, depuis le centre, ne bouge pas.
fn pan_at(pan: Vec2, at: Vec2, ratio: f32) -> Vec2 {
    at - (at - pan) * ratio
}

/// Fichiers trouvés, sous le champ de recherche.
fn results(ui: &egui::Ui, reader: &mut Reader, docs: Option<&super::documents::Docs>, field: &egui::Response, action: &mut Option<Action>) {
    if reader.query.trim().is_empty() {
        return;
    }
    let Some(docs) = docs else { return };
    let list: Vec<&Document> = docs.found(&reader.query).take(8).collect();
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let mut go = list.first().copied().filter(|_| enter);
    egui::Area::new(egui::Id::unique("fichiers_trouves"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::RIGHT_TOP)
        .fixed_pos(field.rect.right_bottom() + vec2(0.0, theme::GAP_ICON))
        .show(ui.ctx(), |ui| {
            crate::overlay::overlay_frame().inner_margin(theme::GAP).corner_radius(theme::RADIUS_BLOCK).show(ui, |ui| {
                ui.set_width(320.0_f32.min(ui.ctx().content_rect().width() - 48.0));
                if list.is_empty() {
                    ui.label(RichText::new(t!("Aucun document ne porte ce nom.", "No document has this name.")).color(theme::TEXT_MUTED()));
                }
                for d in &list {
                    let button = egui::Button::new(&d.place)
                        .right_text(RichText::new(super::documents::date(d)).small().color(theme::TEXT_FAINT()))
                        .truncate()
                        .frame_when_inactive(false)
                        .min_size(vec2(ui.available_width(), 32.0));
                    if ui.push_id(&d.path, |ui| ui.add(button)).inner.clicked() {
                        go = Some(d);
                    }
                }
            });
        });
    if let Some(d) = go {
        *action = Some(Action::Go(d.path.clone()));
        reader.query.clear();
    }
}

fn stage(ui: &mut egui::Ui, reader: &mut Reader, area: Rect, action: &mut Option<Action>) {
    let file = &reader.file;
    match &mut reader.content {
        None => message(ui, area, |ui| {
            if !pdf::reduced_motion() {
                ui.spinner();
            }
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            ui.label(t!(format!("Ouverture de {name}…"), format!("Opening {name}…")));
            if ui.button(t!("Annuler", "Cancel")).clicked() {
                *action = Some(Action::Back { keyboard: false });
            }
        }),
        Some(Err(cause)) => message(ui, area, |ui| {
            let title = if documents::kind(file) == Some(Kind::Pdf) {
                t!("Impossible d'ouvrir ce PDF", "This PDF cannot be opened")
            } else {
                t!("Impossible d'ouvrir ce document", "This document cannot be opened")
            };
            ui.label(RichText::new(title).font(theme::title_font(theme::SECTION)).color(theme::DANGER()));
            ui.label(RichText::new(&*cause).color(theme::TEXT_MUTED()));
            if widgets::primary(ui, t!("Ouvrir ailleurs", "Open elsewhere"), true).clicked() {
                *action = Some(Action::OpenElsewhere);
            }
            if ui.button(t!("Copier le détail technique", "Copy technical details")).clicked() {
                ui.ctx().copy_text(format!("{} : {cause}", file.display()));
            }
        }),
        Some(Ok(Content::Text(view))) if view.is_empty() => message(ui, area, |ui| {
            ui.label(RichText::new(t!("Ce document est vide", "This document is empty")).font(theme::title_font(theme::SECTION)));
            ui.label(RichText::new(t!("Le fichier ne contient rien à afficher.", "The file has nothing to show.")).color(theme::TEXT_MUTED()));
        }),
        Some(Ok(Content::Text(view))) => {
            let zoom = pinched(ui, area, &mut reader.zoom);
            match view.show(ui, area, zoom) {
                Some(Link::Web(url)) => ui.ctx().open_url(egui::OpenUrl::new_tab(url)),
                Some(Link::File(file)) => *action = Some(Action::Go(file)),
                None => {}
            }
        }
        Some(Ok(Content::Pdf(view))) => {
            let zoom = pinched(ui, area, &mut reader.zoom);
            view.show(ui, area, zoom);
        }
        Some(Ok(Content::Image(_))) => image(ui, reader, area),
    }
}

/// Zoom du texte ou du livre, après Ctrl+molette ou un pincement.
fn pinched(ui: &egui::Ui, area: Rect, zoom: &mut Option<f32>) -> f32 {
    let pinch = if ui.rect_contains_pointer(area) { ui.input(|i| i.zoom_delta()) } else { 1.0 };
    let new = (zoom.unwrap_or(1.0) * pinch).clamp(ZOOM.0, ZOOM.1);
    if pinch != 1.0 {
        *zoom = Some(new);
    }
    show_zoom(ui, new);
    new
}

/// Zoom affiché par la ligne d'outils, à l'image suivante.
fn show_zoom(ui: &egui::Ui, zoom: f32) {
    if ui.data(|d| d.get_temp::<f32>(zoom_key())) != Some(zoom) {
        ui.data_mut(|d| d.insert_temp(zoom_key(), zoom));
        ui.ctx().request_repaint();
    }
}

fn image(ui: &mut egui::Ui, reader: &mut Reader, area: Rect) {
    let Some(Ok(Content::Image(picture))) = &reader.content else { return };
    let resp = ui.interact(area, ui.scope_id().with("image"), Sense::click_and_drag());
    let name = reader.file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &name));
    let density = ui.pixels_per_point();
    let size = picture.size;
    // Entière dans la zone, jamais agrandie.
    let fit = (area.width() * density / size.x).min(area.height() * density / size.y).min(1.0);
    let mut zoom = reader.zoom.unwrap_or(fit);
    if let Some(p) = resp.hover_pos() {
        let (wheel, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let factor = pinch * (wheel * 0.002).exp();
        if factor != 1.0 {
            // Une image réduite pour tenir en entier peut être sous le premier palier.
            let new = (zoom * factor).clamp(ZOOM.0.min(fit), ZOOM.1);
            reader.pan = pan_at(reader.pan, p - area.center(), new / zoom);
            reader.zoom = Some(new);
            zoom = new;
        }
        ui.ctx().set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
    }
    if resp.dragged() {
        reader.pan += resp.drag_delta();
    }
    if resp.double_clicked() {
        reader.pan = Vec2::ZERO;
        reader.zoom = if reader.zoom.is_some() || fit >= 1.0 { None } else { Some(1.0) };
        zoom = reader.zoom.unwrap_or(fit);
    }
    let shown = size * zoom / density;
    let limit = ((shown - area.size()) / 2.0).max(Vec2::ZERO);
    reader.pan = reader.pan.clamp(-limit, limit);
    picture.paint(&ui.painter().with_clip_rect(area), Rect::from_center_size(area.center() + reader.pan, shown));
    show_zoom(ui, zoom);
    theme::focus_ring(ui.painter(), &resp, area.shrink(3.0), 0);
}

fn message(ui: &mut egui::Ui, area: Rect, body: impl FnOnce(&mut egui::Ui)) {
    let column = Rect::from_min_max(pos2(area.left(), area.center().y - 60.0), area.max);
    ui.scope_builder(egui::UiBuilder::new().max_rect(column).layout(egui::Layout::top_down(egui::Align::Center)), body);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paliers_de_zoom() {
        for (zoom, up, next) in [(0.2, true, Some(0.5)), (0.5, true, Some(0.75)), (0.6, false, Some(0.5)), (0.5, false, None), (1.0, false, Some(0.75)), (4.0, true, Some(4.0))] {
            assert_eq!(step(zoom, up), next, "{zoom} {up}");
        }
    }
}
