//! Éléments d'interface partagés entre les pages.

use eframe::egui::{self, RichText};

use crate::theme;

/// En-tête de page : sur-titre discret, puis grand titre.
pub fn page_header(ui: &mut egui::Ui, overline: &str, title: &str) {
    ui.label(RichText::new(overline.to_uppercase()).small().color(theme::TEXT_MUTED()));
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        ui.label(RichText::new(title).font(theme::title_font(32.0)));
    });
    ui.add_space(18.0);
}

/// Message centré d'une page vide.
pub fn empty_state(ui: &mut egui::Ui, title: &str, hint: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() / 2.0 - 24.0).max(12.0));
        ui.label(RichText::new(title).color(theme::TEXT_MUTED()));
        ui.label(RichText::new(hint).small().color(theme::TEXT_FAINT()));
    });
}
