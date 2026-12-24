//! Lecteur d'images et de Markdown : le document, une ligne d'outils, rien d'autre.

mod markdown;

use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, Key, Modifiers, Rect, RichText, Sense, Vec2, pos2, vec2};
use hub_core::documents::{self, Document, Kind};
use hub_core::projects::launch;

use super::Library;
use crate::app::Page;
use crate::jobs::{Job, Poll};
use crate::markdown::{Block, Link};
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
}

enum Content {
    Image(Picture),
    Text(markdown::View),
}

pub(super) struct Reader {
    file: PathBuf,
    job: Option<Loading>,
    content: Option<Result<Content, String>>,
    /// Pixels d'écran par pixel d'image, ou agrandissement du texte. `None` : ajusté.
    zoom: Option<f32>,
    pan: Vec2,
    query: String,
}

impl Reader {
    fn new(ctx: &egui::Context, project: &Path, file: &Path) -> Reader {
        let path = file.to_path_buf();
        let job = if documents::kind(file) == Some(Kind::Markdown) {
            let root = project.parent().unwrap_or(project).to_path_buf();
            let dir = root.clone();
            Loading::Text(Job::start(ctx, move || render::markdown(&path, &dir)), root)
        } else {
            let max = ctx.input(|i| i.max_texture_side) as u32;
            Loading::Image(Job::start(ctx, move || render::picture(&path, max)))
        };
        Reader { file: file.to_path_buf(), job: Some(job), content: None, zoom: None, pan: Vec2::ZERO, query: String::new() }
    }

    fn update(&mut self, ctx: &egui::Context) {
        let result = match &self.job {
            None => return,
            Some(Loading::Image(job)) => match job.poll() {
                Poll::Waiting => return,
                Poll::Done(r) => r.map(|p| Content::Image(Picture::new(ctx, p))),
                Poll::Lost => Err(t!("Lecture interrompue", "Reading interrupted").to_owned()),
            },
            Some(Loading::Text(job, root)) => match job.poll() {
                Poll::Waiting => return,
                Poll::Done(r) => r.map(|b| Content::Text(markdown::View::new(b, root.clone()))),
                Poll::Lost => Err(t!("Lecture interrompue", "Reading interrupted").to_owned()),
            },
        };
        self.job = None;
        self.content = Some(result);
    }
}

enum Action {
    Back { keyboard: bool },
    OpenElsewhere,
    Go(PathBuf),
}

impl Library {
    /// Renvoie la page suivante si l'utilisateur quitte le document.
    pub fn document_page(&mut self, ui: &mut egui::Ui, project: &Path, file: &Path) -> Option<Page> {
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
            Action::Go(d) => self.open_document(project, &d),
        }
    }

    /// Retour au projet ; au clavier, le focus revient sur le document quitté.
    pub fn leave_document(&mut self, project: &Path, file: &Path, keyboard: bool) -> Page {
        if let Some(docs) = &mut self.docs {
            docs.returning = keyboard.then(|| file.to_path_buf());
        }
        Page::Project(project.to_path_buf())
    }

    /// Image et Markdown : dans le Hub. Autres formats : avec l'application du système.
    pub(super) fn open_document(&mut self, project: &Path, file: &Path) -> Option<Page> {
        if matches!(documents::kind(file), Some(Kind::Image | Kind::Markdown)) {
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
        ui.set_min_height(34.0);
        let tip = t!("Retour (Échap)", "Back (Esc)");
        let back = if narrow { icons::small_button(ui, &icons::BACK, tip, true) } else { ui.button(t!("‹  Retour", "‹  Back")).on_hover_text(tip) };
        if back.clicked() {
            *action = Some(Action::Back { keyboard: back.has_focus() });
        }
        let name = reader.file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let width = (ui.available_width() - tools - ui.spacing().item_spacing.x).max(40.0);
        ui.allocate_ui_with_layout(vec2(width, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(width);
            ui.add(egui::Label::new(RichText::new(&name).font(theme::title_font(14.0))).truncate()).on_hover_text(reader.file.display().to_string());
        });
        let start = ui.cursor().left();
        if ready {
            zoom_buttons(ui, reader, narrow);
        }
        let field = widgets::search_field(ui, &mut reader.query, if narrow { 110.0 } else { 170.0 }, t!("Fichier par nom (Ctrl+F)", "File by name (Ctrl+F)"));
        results(ui, reader, docs, &field, action);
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

fn zoom_buttons(ui: &mut egui::Ui, reader: &mut Reader, narrow: bool) {
    let mut steps = 0;
    if ui.button("−").on_hover_text(t!("Zoom arrière (Ctrl+−)", "Zoom out (Ctrl+−)")).clicked() {
        steps -= 1;
    }
    let shown = ui.data(|d| d.get_temp::<f32>(zoom_key())).unwrap_or(1.0);
    ui.allocate_ui_with_layout(vec2(48.0, 28.0), egui::Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| ui.label(format!("{:.0} %", shown * 100.0)));
    if ui.button("+").on_hover_text(t!("Zoom avant (Ctrl++)", "Zoom in (Ctrl++)")).clicked() {
        steps += 1;
    }
    let tip = t!("Ajuster à la fenêtre (Ctrl+0)", "Fit to window (Ctrl+0)");
    let fit = if narrow { icons::small_button(ui, &icons::FIT, tip, true) } else { ui.button(t!("Ajuster", "Fit")).on_hover_text(tip) };
    let mut reset = fit.clicked();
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
        // Sous 50 % : l'image entière ; le texte s'arrête là.
        let least = matches!(reader.content, Some(Ok(Content::Text(_)))).then_some(ZOOM.0);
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
    egui::Area::new(egui::Id::unique("fichiers_trouves")).order(egui::Order::Foreground).pivot(egui::Align2::RIGHT_TOP).fixed_pos(field.rect.right_bottom() + vec2(0.0, 6.0)).show(
        ui.ctx(),
        |ui| {
            crate::overlay::overlay_frame().inner_margin(8).corner_radius(10).show(ui, |ui| {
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
        },
    );
    if let Some(d) = go {
        *action = Some(Action::Go(d.path.clone()));
        reader.query.clear();
    }
}

fn stage(ui: &mut egui::Ui, reader: &mut Reader, area: Rect, action: &mut Option<Action>) {
    match &mut reader.content {
        None => message(ui, area, |ui| {
            ui.spinner();
            ui.label(t!("Ouverture du document…", "Opening the document…"));
        }),
        Some(Err(cause)) => message(ui, area, |ui| {
            ui.label(RichText::new(t!("Impossible d'ouvrir ce document", "This document cannot be opened")).font(theme::title_font(16.0)).color(theme::DANGER()));
            ui.label(RichText::new(&*cause).color(theme::TEXT_MUTED()));
            if widgets::primary(ui, t!("Ouvrir ailleurs", "Open elsewhere"), true).clicked() {
                *action = Some(Action::OpenElsewhere);
            }
        }),
        Some(Ok(Content::Text(view))) if view.is_empty() => message(ui, area, |ui| {
            ui.label(RichText::new(t!("Ce document est vide", "This document is empty")).font(theme::title_font(16.0)));
            ui.label(RichText::new(t!("Le fichier ne contient rien à afficher.", "The file has nothing to show.")).color(theme::TEXT_MUTED()));
        }),
        Some(Ok(Content::Text(view))) => {
            let pinch = if ui.rect_contains_pointer(area) { ui.input(|i| i.zoom_delta()) } else { 1.0 };
            let zoom = (reader.zoom.unwrap_or(1.0) * pinch).clamp(ZOOM.0, ZOOM.1);
            if pinch != 1.0 {
                reader.zoom = Some(zoom);
            }
            show_zoom(ui, zoom);
            match view.show(ui, area, zoom) {
                Some(Link::Web(url)) => ui.ctx().open_url(egui::OpenUrl::new_tab(url)),
                Some(Link::File(file)) => *action = Some(Action::Go(file)),
                None => {}
            }
        }
        Some(Ok(Content::Image(_))) => image(ui, reader, area),
    }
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
