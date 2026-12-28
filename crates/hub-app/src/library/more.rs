//! Actions d'un projet de l'accueil : un menu qui se déplie depuis le ⋯ de sa carte, ou depuis la souris au clic droit.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, Id, Popup, Pos2, Rect, RichText, Stroke, Vec2, vec2};

use hub_core::projects::Kind;

use super::Library;
use super::home::facts;
use super::online::Entry;
use crate::app::Page;
use crate::{icons, theme, widgets};

/// Dépliage, en secondes.
const UNFOLD: f32 = 0.2;

#[derive(Default)]
pub(super) struct More {
    /// Projet d'ici, ou adresse d'un projet en ligne.
    file: PathBuf,
    /// Place du ⋯ : le menu prend le même coin supérieur gauche.
    button: Option<Rect>,
    card: Option<Id>,
    /// Clic droit : la souris, depuis le coin du ⋯.
    mouse: Option<Vec2>,
    /// Ouvert au clavier : la carte reprendra le focus.
    keyboard: bool,
    /// Vient de s'ouvrir.
    fresh: bool,
}

enum Do {
    Open,
    Github(String),
    /// Page d'un projet en ligne, pour le télécharger.
    Download,
    Folder,
    Pin,
    Hide,
}

fn menu() -> Id {
    Id::unique("actions_projet")
}

impl Library {
    pub(super) fn open_more(&mut self, ctx: &egui::Context, file: PathBuf, button: Rect, card: Id, mouse: Option<Pos2>) {
        let mouse = mouse.map(|at| at - button.min);
        let keyboard = mouse.is_none() && ctx.memory(|m| m.focused().is_some());
        self.more = More { file, button: Some(button), card: Some(card), mouse, keyboard, fresh: true };
        Popup::open_id(ctx, menu());
    }

    pub(super) fn close_more(&mut self, ctx: &egui::Context) {
        Popup::close_id(ctx, menu());
        self.more = More::default();
    }

    /// Carte dont le menu est ouvert.
    pub(super) fn menu_card(&self, ctx: &egui::Context) -> Option<Id> {
        self.more.card.filter(|_| Popup::is_id_open(ctx, menu()))
    }

    /// Renvoie la page à ouvrir.
    pub fn show_more(&mut self, ctx: &egui::Context) -> Option<Page> {
        let button = self.more.button?;
        let row = self.rows.iter().position(|r| r.project.file == self.more.file);
        let online = if row.is_none() { self.online_shown().into_iter().find(|e| Path::new(e.address()) == self.more.file).cloned() } else { None };
        if row.is_none() && online.is_none() {
            // Retiré entre-temps par une recherche.
            self.close_more(ctx);
            return None;
        }
        let first = std::mem::take(&mut self.more.fresh);
        // Le menu suit sa carte quand la page défile ; sortie de l'écran, elle l'emporte.
        let button = match self.home.anchor.take() {
            Some(place) => place,
            None if first => button,
            None => {
                self.close_more(ctx);
                return None;
            }
        };
        let button = self.more.mouse.map_or(button, |at| Rect::from_min_size(button.min + at, Vec2::ZERO));
        let key = menu().with("depliage");
        let time = if first { ctx.animate_value_with_time(key, 0.0, 0.0) } else { ctx.animate_value_with_time(key, 1.0, UNFOLD) };
        let grown = egui::emath::easing::cubic_in_out(time);
        if first {
            ctx.request_repaint();
        }
        // Sans la place, il se déplie depuis un autre coin du bouton.
        let corner = |at: egui::Align2| egui::RectAlign { parent: at, child: at };
        let others = [egui::Align2::RIGHT_TOP, egui::Align2::LEFT_BOTTOM, egui::Align2::RIGHT_BOTTOM].map(corner);
        let layer = egui::LayerId::new(egui::Order::Middle, menu());
        let popup = Popup::new(menu(), ctx.clone(), button, layer)
            .kind(egui::PopupKind::Menu)
            .open_memory(None)
            .align(corner(egui::Align2::LEFT_TOP))
            .align_alternatives(&others)
            .gap(0.0)
            .frame(egui::Frame::NONE);
        let asked = popup.show(|ui| {
            let painter = ui.painter().clone();
            let slot = painter.add(egui::Shape::Noop);
            let whole = ui.ctx().data(|d| d.get_temp::<Rect>(key)).filter(|_| !first).unwrap_or(button);
            let area = button.lerp_towards(&whole, grown);
            ui.shrink_clip_rect(area);
            let asked = egui::Frame::new()
                .inner_margin(theme::GAP)
                .show(ui, |ui| {
                    let focus = first && self.more.keyboard;
                    match (row, &online) {
                        (Some(i), _) => self.actions(ui, i, focus),
                        (None, Some(e)) => distant(ui, e, focus),
                        (None, None) => None,
                    }
                })
                .inner;
            let whole = ui.min_rect();
            ui.ctx().data_mut(|d| d.insert_temp(key, whole));
            let shadow = egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(140) };
            let back = egui::epaint::RectShape::new(area, theme::RADIUS_BLOCK, theme::SURFACE(), Stroke::new(1.0, theme::BORDER()), egui::StrokeKind::Inside);
            painter.set(slot, egui::Shape::Vec(vec![shadow.as_shape(area, theme::RADIUS_BLOCK).into(), back.into()]));
            asked
        });
        let asked = asked.and_then(|r| r.inner);
        // Le clic droit qui l'ouvre a aussi fermé celui d'une autre carte : il s'ouvre à l'image suivante.
        if first && !Popup::is_id_open(ctx, menu()) {
            Popup::open_id(ctx, menu());
            self.more.fresh = true;
            ctx.request_repaint();
            return None;
        }
        // Au clavier, egui ne ferme pas le menu ; la carte reprend le focus, même si elle change de rangée.
        if asked.is_some() || !Popup::is_id_open(ctx, menu()) {
            self.returning = self.more.keyboard.then(|| self.more.file.clone());
            self.close_more(ctx);
        }
        match (asked?, row) {
            (Do::Github(page), _) => ctx.open_url(egui::OpenUrl::new_tab(page)),
            (Do::Download, _) => return online.map(|e| Page::Online(e.address().to_owned())),
            (Do::Open, Some(i)) => self.open(ctx, i),
            (Do::Folder, Some(i)) => self.open_folder(i),
            (Do::Pin, Some(i)) => self.toggle(i, |c| &mut c.pinned),
            (Do::Hide, Some(i)) => self.toggle(i, |c| &mut c.hidden),
            (_, None) => {}
        }
        None
    }

    fn actions(&self, ui: &mut egui::Ui, i: usize, focus: bool) -> Option<Do> {
        let row = &self.rows[i];
        let file = &row.project.file;
        ui.spacing_mut().item_spacing.y = theme::GAP_TIGHT;
        let mut asked = None;
        let why = self.unopenable(i);
        // Sans moteur, l'ouvrir et ouvrir son dossier sont la même chose.
        let plain = row.project.kind() == Kind::Plain;
        let folder = t!("Ouvrir le dossier", "Open the folder");
        if launch(ui, if plain { folder } else { t!("Ouvrir le projet", "Open the project") }, why.as_deref(), focus) {
            asked = Some(Do::Open);
        }
        if focus && why.is_some() {
            // Désactivé, il laisse le focus à la ligne suivante.
            let next = ui.next_auto_id();
            ui.memory_mut(|m| m.request_focus(next));
        }
        let pin = if self.config.pinned.contains(file) { t!("Ne plus épingler", "Unpin") } else { t!("Épingler", "Pin") };
        let hide = if self.config.hidden.contains(file) { t!("Réafficher", "Show again") } else { t!("Masquer", "Hide") };
        if let Some(name) = self.infos.get(file).and_then(|i| i.github.as_ref())
            && github(ui)
        {
            asked = Some(Do::Github(format!("https://github.com/{name}")));
        }
        let rest = [(&icons::FOLDER, folder, Do::Folder), (&icons::PIN, pin, Do::Pin), (&icons::EYE_OFF, hide, Do::Hide)];
        for (icon, label, action) in rest.into_iter().skip(usize::from(plain)) {
            if widgets::item(ui, icon, label, "") {
                asked = Some(action);
            }
        }
        ui.add_space(theme::GAP_TIGHT);
        details(ui, row.problem(), facts(row, self.infos.get(file), self.used(file)));
        ui.add_space(theme::GAP_TIGHT);
        asked
    }
}

/// Version du moteur, taille et date ; un problème garde ses mots.
fn details(ui: &mut egui::Ui, problem: Option<&hub_core::Error>, facts: Vec<(&'static icons::Icon, String)>) {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(theme::GAP_INSET as i8, 0)).show(ui, |ui| {
        ui.set_max_width(widgets::MENU - 2.0 * theme::GAP_INSET);
        if let Some(e) = problem {
            ui.add(egui::Label::new(RichText::new(&e.message).size(theme::DETAIL).color(theme::DANGER())).wrap());
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::GAP_ICON;
            for (icon, text) in facts {
                icons::show(ui, icon, theme::ICON, theme::TEXT_FAINT());
                ui.label(RichText::new(text).size(theme::DETAIL).color(theme::TEXT_MUTED()));
                ui.add_space(theme::GAP_TIGHT);
            }
        });
    });
}

fn github(ui: &mut egui::Ui) -> bool {
    widgets::item(ui, &icons::GITHUB, t!("Voir sur GitHub", "See on GitHub"), "")
}

/// Menu d'un projet en ligne.
fn distant(ui: &mut egui::Ui, e: &Entry, focus: bool) -> Option<Do> {
    ui.spacing_mut().item_spacing.y = theme::GAP_TIGHT;
    let mut asked = launch(ui, t!("Télécharger", "Download"), None, focus).then_some(Do::Download);
    if github(ui) {
        asked = Some(Do::Github(e.page().to_owned()));
    }
    ui.add_space(theme::GAP_TIGHT);
    details(ui, None, e.facts());
    ui.add_space(theme::GAP_TIGHT);
    asked
}

/// Le bouton principal du menu. `why` : la raison s'il est désactivé.
fn launch(ui: &mut egui::Ui, label: &str, why: Option<&str>, focus: bool) -> bool {
    let (fill, ink) = if why.is_none() { (theme::ACCENT(), theme::BG()) } else { (Color32::TRANSPARENT, theme::TEXT_DISABLED()) };
    let text = RichText::new(label).font(theme::title_font(theme::BODY)).color(ink);
    let button = egui::Button::new(text).fill(fill).stroke(Stroke::NONE).corner_radius(theme::RADIUS).min_size(vec2(widgets::MENU, theme::ROW));
    let resp = ui
        .scope(|ui| {
            ui.visuals_mut().disabled_alpha = 1.0;
            ui.add_enabled(why.is_none(), button)
        })
        .inner;
    if let Some(why) = why {
        widgets::disabled_border(ui.painter(), resp.rect);
        resp.on_disabled_hover_text(why);
        return false;
    }
    if focus {
        resp.request_focus();
    }
    theme::focus_ring(ui.painter(), &resp, resp.rect, theme::RADIUS);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
