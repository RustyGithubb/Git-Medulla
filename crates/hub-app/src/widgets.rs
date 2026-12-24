//! Éléments d'interface partagés entre les pages.

use eframe::egui::{self, RichText};

use crate::{icons, theme};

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

/// Carte opaque, sur toute la largeur.
pub fn card<R>(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(theme::SURFACE())
        .stroke(egui::Stroke::new(1.0, theme::BORDER()))
        .corner_radius(12)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui)
        })
        .inner
}

/// Bouton principal : un seul par écran.
pub fn primary(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let text = RichText::new(label).font(theme::title_font(14.0)).color(theme::BG());
    let resp = ui.add_enabled(enabled, egui::Button::new(text).fill(theme::TEXT()).corner_radius(10).min_size(egui::vec2(0.0, 34.0)));
    theme::focus_ring(ui.painter(), &resp, resp.rect, 10);
    resp
}

/// Champ de recherche : Ctrl+F l'atteint, Échap le vide.
pub fn search_field(ui: &mut egui::Ui, query: &mut String, width: f32, label: &str) -> egui::Response {
    let edit = egui::TextEdit::singleline(query).hint_text("Ctrl+F").margin(egui::Margin { left: 28, right: 8, top: 6, bottom: 6 });
    let mut resp = ui.add_sized([width, 30.0], edit);
    let icon = egui::Rect::from_center_size(resp.rect.left_center() + egui::vec2(16.0, 0.0), egui::Vec2::splat(14.0));
    theme::focus_ring(ui.painter(), &resp, resp.rect, 8);
    icons::paint(ui.painter(), icon, &icons::SEARCH, theme::TEXT_FAINT());
    // Réglages ouverts par-dessus : le clavier est pour eux.
    if ui.memory(|m| m.top_modal_layer().is_none()) {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
            resp.request_focus();
        }
        if (resp.lost_focus() || !query.is_empty()) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) && !query.is_empty() {
            query.clear();
            resp.mark_changed();
        }
    }
    resp.on_hover_text(label)
}

/// Problème : quoi faire, puis le détail technique à copier.
pub fn error(ui: &mut egui::Ui, e: &hub_core::Error) {
    card(ui, |ui| {
        ui.label(RichText::new(&e.message).color(theme::DANGER()));
        error_detail(ui, e);
    });
}

/// « Détail technique » replié, avec un bouton pour le copier.
pub fn error_detail(ui: &mut egui::Ui, e: &hub_core::Error) {
    let title = RichText::new(t!("Détail technique", "Technical detail")).small().color(theme::TEXT_MUTED());
    egui::CollapsingHeader::new(title).id_salt(&e.detail).show(ui, |ui| {
        ui.label(RichText::new(&e.detail).small().monospace());
        if ui.button(t!("Copier", "Copy")).clicked() {
            ui.ctx().copy_text(format!("{}\n{}", e.message, e.detail));
        }
    });
}

/// Tab : fait défiler jusqu'à l'élément qui vient de prendre le focus. À appeler en fin de contenu
/// d'une zone défilante.
pub fn scroll_to_focus(ui: &egui::Ui) {
    let ctx = ui.ctx();
    let key = egui::Id::unique(("focus_suivi", ui.layer_id()));
    let focus = ctx.memory(|m| m.focused());
    if ctx.data(|d| d.get_temp::<Option<egui::Id>>(key)).flatten() == focus {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(key, focus));
    if let Some(r) = focus.and_then(|id| ctx.read_response(id)).filter(|r| r.layer_id == ui.layer_id()) {
        ui.scroll_to_rect(r.rect.expand(4.0), None);
    }
}
