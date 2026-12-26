//! Branche ouverte d'un projet : la voir, en changer, en créer une, depuis l'image du projet.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Rect, RichText, Sense, Vec2, pos2, vec2};
use hub_core::vcs::{self, Branch, Failure, Kind, Operation, Overview, Step};

use super::Library;
use crate::{icons, theme, widgets};

#[derive(Default)]
pub(super) struct Branching {
    /// Une par projet.
    running: Vec<(PathBuf, Operation<Option<Overview>>)>,
    /// Dernier échec, et projet concerné.
    error: Option<(PathBuf, Failure)>,
    /// Nom en cours d'écriture.
    name: String,
}

pub(super) enum Ask {
    Go(String),
    New(String),
}

impl Branching {
    pub fn busy(&self, file: &Path) -> bool {
        self.running.iter().any(|(f, _)| f == file)
    }

    pub fn error(&self, file: &Path) -> Option<&Failure> {
        self.error.as_ref().filter(|(f, _)| f == file).map(|(_, e)| e)
    }

    /// Des fichiers sont en train d'être remplacés : à ne pas interrompre.
    pub fn replacing(&self) -> bool {
        self.running.iter().any(|(_, op)| op.progress().step == Step::Files)
    }

    pub fn failed(&self) -> bool {
        self.error.is_some()
    }

    pub fn cancel(&self) {
        self.running.iter().for_each(|(_, op)| op.cancel());
    }

    /// Annule le téléchargement d'une branche ; sans effet une fois les fichiers en route.
    pub fn stop(&self, file: &Path) {
        self.running.iter().filter(|(f, _)| f == file).for_each(|(_, op)| op.cancel());
    }

    pub fn dismiss(&mut self) {
        self.error = None;
    }

    pub fn name(&mut self) -> &mut String {
        &mut self.name
    }
}

impl Library {
    pub(super) fn change_branch(&mut self, ctx: &egui::Context, file: &Path, ask: Ask) {
        self.reserving.give_way(file);
        if self.held(file) {
            return;
        }
        self.branching.error = None;
        // Une vérification en cours tient le dépôt : elle sera refaite après.
        if let Some(server) = self.servers.get_mut(file) {
            server.cancel();
            (server.reading, server.check) = (None, None);
        }
        let notify = ctx.clone();
        let notify = move || notify.request_repaint();
        let started = self.receive_place(file).map_err(Failure::from).and_then(|place| match ask {
            Ask::Go(name) => vcs::switch_branch(place, name, self.token(true), notify),
            Ask::New(name) => vcs::create_branch(place, name, notify),
        });
        match started {
            Ok(op) => self.branching.running.push((file.to_path_buf(), op)),
            Err(f) => self.branching.error = Some((file.to_path_buf(), f)),
        }
    }

    pub(super) fn update_branching(&mut self, ctx: &egui::Context) {
        let mut done = Vec::new();
        self.branching.running.retain_mut(|(file, op)| match op.poll() {
            Some(result) => {
                done.push((std::mem::take(file), result));
                false
            }
            None => true,
        });
        for (file, result) in done {
            match result {
                Ok(state) => {
                    self.branching.name.clear();
                    // Le fichier du projet peut demander un autre Unreal sur cette branche.
                    if let Some(row) = self.rows.iter_mut().find(|r| r.project.file == file) {
                        row.project = hub_core::projects::read(&file);
                        row.engine = hub_core::projects::engines::resolve_project(&row.project, &self.config, &self.detected);
                    }
                    self.engine_chosen.take_if(|f| *f == file);
                    // Les assets de cette branche ne sont pas les mêmes.
                    self.want_reservations(&file, true);
                    // Une recherche en cours a pu lire l'ancienne branche.
                    if self.scanning.is_some() {
                        self.scan(ctx);
                    }
                    let info = self.infos.entry(file.clone()).or_default();
                    info.git = Some(Ok(state.as_ref().map(Overview::status)));
                    let server = self.servers.entry(file.clone()).or_default();
                    // Le serveur est à revérifier pour cette branche.
                    (server.state, server.failure, server.checked, server.tried) = (Some(Ok(state)), None, false, None);
                    if self.docs.as_ref().is_some_and(|d| d.project == file) {
                        // Les documents et les post-its sont ceux de la nouvelle branche.
                        self.enter(ctx, &file);
                    } else {
                        self.enter_server(ctx, &file);
                    }
                }
                Err(f) => {
                    if f.kind != Kind::Cancelled {
                        self.branching.error = Some((file.clone(), f));
                    }
                    self.enter_server(ctx, &file);
                }
            }
        }
    }
}

/// Pastille de la branche ouverte, à la suite de l'état ; elle déplie la liste. `why` : pourquoi elle ne s'ouvre pas.
pub(super) fn button(ui: &mut egui::Ui, place: Rect, state: &Overview, fill: egui::Color32, name: &mut String, busy: bool) -> Option<Ask> {
    let label = state.branch().unwrap_or(t!("Sans branche", "No branch"));
    let mut job = egui::text::LayoutJob::simple_singleline(label.to_owned(), theme::title_font(theme::BODY), theme::TEXT());
    let around = 2.0 * theme::GAP_INSET + 2.0 * (theme::ICON + theme::GAP_ICON);
    if place.width() < around + theme::GAP_BLOCK {
        return None;
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width((place.width() - around).min(233.0));
    let text = ui.painter().layout_job(job);
    let rect = place.with_max_x(place.left() + around + text.size().x);
    let resp = ui.interact(rect, ui.scope_id().with("branche"), if busy { Sense::hover() } else { Sense::click() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !busy, t!(format!("Branche : {label}"), format!("Branch: {label}"))));
    let p = ui.painter();
    let ink = if busy { theme::TEXT_MUTED() } else { theme::TEXT() };
    p.rect_filled(rect, theme::RADIUS, if resp.hovered() && !busy { theme::BG() } else { fill });
    let square = |x: f32| Rect::from_center_size(pos2(x + theme::ICON / 2.0, rect.center().y), Vec2::splat(theme::ICON));
    let x = rect.left() + theme::GAP_INSET;
    icons::paint(p, square(x), &icons::BRANCH, theme::ACCENT());
    p.galley(pos2(x + theme::ICON + theme::GAP_ICON, rect.center().y - text.size().y / 2.0), text, ink);
    icons::paint(p, square(rect.right() - theme::GAP_INSET - theme::ICON), &icons::UNFOLD, ink);
    theme::focus_ring(p, &resp, rect, theme::RADIUS);
    let resp = resp.on_hover_text(t!(format!("Branche : {label}"), format!("Branch: {label}")));
    if busy {
        return None;
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut asked = None;
    let menu = egui::Popup::menu(&resp).gap(theme::GAP_ICON).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    menu.show(|ui| {
        asked = list(ui, state, name);
        if asked.is_some() {
            ui.close();
        }
    });
    asked
}

const WIDTH: f32 = 288.0;

fn list(ui: &mut egui::Ui, state: &Overview, name: &mut String) -> Option<Ask> {
    let mut asked = None;
    ui.set_width(WIDTH);
    ui.spacing_mut().item_spacing.y = theme::GAP_TIGHT;
    let dirty = state.changed > 0;
    egui::ScrollArea::vertical().max_height(233.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = theme::GAP_TIGHT;
        for b in &state.branches {
            if row(ui, b, dirty) {
                asked = Some(Ask::Go(b.name.clone()));
            }
        }
    });
    if dirty && state.branches.len() > 1 {
        let text =
            t!("Pour changer de branche, envoie d'abord tes changements. Une nouvelle branche les garde.", "To change branch, send your changes first. A new branch keeps them.");
        ui.label(RichText::new(text).small().color(theme::ACCENT()));
    }
    ui.add(egui::Separator::default().spacing(theme::GAP));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP;
        let label = t!("Nouvelle branche", "New branch");
        let create = t!("Créer", "Create");
        let button = ui.painter().layout_no_wrap(create.to_owned(), theme::title_font(theme::BODY), theme::TEXT()).size().x + 2.0 * ui.spacing().button_padding.x;
        let edit = egui::TextEdit::singleline(name).hint_text(label).align(egui::Align2::LEFT_CENTER).margin(egui::Margin::symmetric(theme::GAP_INSET as i8, theme::GAP as i8));
        let resp = ui.add_sized([ui.available_width() - button - theme::GAP, theme::ROW], edit);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
        theme::focus_ring(ui.painter(), &resp, resp.rect, theme::RADIUS);
        let ready = !name.trim().is_empty();
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (widgets::primary(ui, create, ready).clicked() || enter) && ready {
            asked = Some(Ask::New(name.trim().to_owned()));
        }
    });
    asked
}

fn row(ui: &mut egui::Ui, b: &Branch, dirty: bool) -> bool {
    let enabled = !b.current && !dirty;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), if enabled { Sense::click() } else { Sense::hover() });
    let words = match (b.current, b.here, b.server) {
        (true, ..) => t!("Branche ouverte", "Open branch"),
        (_, false, _) => t!("Seulement sur le serveur", "Only on the server"),
        (_, _, false) => t!("Pas encore envoyée", "Not sent yet"),
        _ => t!("Aller sur cette branche", "Go to this branch"),
    };
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, b.current, format!("{}, {words}", b.name)));
    let p = ui.painter();
    if resp.hovered() && enabled {
        p.rect_filled(rect, theme::RADIUS, theme::SURFACE_HI());
    }
    let ink = if b.current || enabled { theme::TEXT() } else { theme::TEXT_DISABLED() };
    let square = |x: f32| Rect::from_center_size(pos2(x + theme::ICON / 2.0, rect.center().y), Vec2::splat(theme::ICON));
    let x = rect.left() + theme::GAP;
    if b.current {
        icons::paint(p, square(x), &icons::CHECK, theme::ACCENT());
    }
    let mut right = rect.right() - theme::GAP;
    // Une seule icône : où elle se trouve, quand ce n'est pas des deux côtés.
    if let Some(icon) = if !b.here {
        Some(&icons::CLOUD)
    } else if !b.server {
        Some(&icons::UP)
    } else {
        None
    } {
        right -= theme::ICON;
        icons::paint(p, square(right), icon, theme::TEXT_MUTED());
        right -= theme::GAP;
    }
    let x = x + theme::ICON + theme::GAP;
    let font = if b.current { theme::title_font(theme::BODY) } else { egui::FontId::proportional(theme::BODY) };
    let mut job = egui::text::LayoutJob::simple_singleline(b.name.clone(), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width((right - x).max(0.0));
    let text = p.layout_job(job);
    p.galley(pos2(x, rect.center().y - text.size().y / 2.0), text, ink);
    theme::focus_ring(p, &resp, rect, theme::RADIUS);
    let resp = resp.on_hover_text(format!("{}\n{words}", b.name));
    enabled && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
