//! Panneau Réglages, ouvert et fermé par la pilule ⚙️ ; Échap ou un clic à côté le ferment aussi.

use eframe::egui::{self, RichText, Stroke};
use hub_core::projects::Kind;

use crate::library::Library;
use crate::matiere::{self, Matiere};
use crate::overlay::{Panel, large_area, panel_scroll};
use crate::prefs::{Prefs, WindowStyle};
use crate::update::Updater;
use crate::{icons, theme, widgets};

pub struct SettingsPanel(Panel);

impl Default for SettingsPanel {
    fn default() -> Self {
        SettingsPanel(Panel::new("reglages"))
    }
}

impl SettingsPanel {
    pub fn is_open(&self) -> bool {
        self.0.is_open()
    }

    pub fn toggle(&mut self, ctx: &egui::Context) {
        self.0.toggle(ctx);
    }

    pub fn show(&mut self, ctx: &egui::Context, prefs: &mut Prefs, matiere: &Matiere, library: &mut Library, updater: &mut Updater, error: Option<&str>) {
        let mut close = false;
        self.0.show(ctx, large_area, |ui, bottom, opening| {
            close = widgets::panel_head(ui, "", t!("Réglages", "Settings"), &icons::CLOSE, t!("Fermer (Échap)", "Close (Esc)"));
            if let Some(e) = error {
                ui.label(RichText::new(e).color(theme::DANGER()));
            }
            panel_scroll(ui, bottom, opening, |ui| {
                group(ui, t!("Mises à jour", "Updates"), |ui| updater.show(ui, library.working()));
                group(ui, t!("Dossiers scannés", "Scanned folders"), |ui| library.dirs_settings(ui));
                group(ui, "GitHub", |ui| library.online_settings(ui));
                group(ui, t!("Moteurs Unreal", "Unreal engines"), |ui| library.engines_settings(ui, Kind::Unreal));
                group(ui, "Unity", |ui| library.unity_settings(ui));
                appearance(ui, prefs, matiere);
            });
        });
        if close {
            self.0.close(ctx);
        }
    }
}

/// Section : filet, titre en gras, contenu.
pub fn group(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(theme::GAP_INSET);
    ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0, theme::BORDER()));
    ui.add_space(theme::GAP_BLOCK);
    ui.label(RichText::new(title).font(theme::title_font(theme::SECTION)));
    ui.add_space(theme::GAP_ICON);
    body(ui);
}

fn appearance(ui: &mut egui::Ui, prefs: &mut Prefs, state: &Matiere) {
    let accent = theme::ACCENT();
    group(ui, t!("Apparence", "Appearance"), |ui| {
        matiere::interrupteur(
            ui,
            &mut prefs.system_frame,
            t!("Fusionner avec le système", "Blend in with the system"),
            t!("Cadre, coins arrondis et boutons de fenêtre du système", "System window frame, rounded corners and buttons"),
            accent,
            true,
        );
        ui.add_space(theme::GAP);
        ui.label(t!("Style de fenêtre", "Window style"));
        ui.add_space(theme::GAP_ICON);
        matiere::tuiles(
            ui,
            &[(WindowStyle::Windows, "Windows"), (WindowStyle::MacCustom, "macOS Custom")],
            &mut prefs.window_style,
            accent,
            !prefs.system_frame,
            t!("Cadre du système : désactive « Fusionner avec le système » pour choisir.", "System frame: turn off “Blend in with the system” to choose."),
            &|p, r, s| matiere::apercu_fenetre(p, r, s == WindowStyle::MacCustom),
        );
    });
    group(ui, t!("Matière", "Material"), |ui| matiere::reglages(ui, &mut prefs.matiere, state, accent));
}
