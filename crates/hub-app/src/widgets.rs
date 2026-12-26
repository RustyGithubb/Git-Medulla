//! Éléments d'interface partagés entre les pages.

use eframe::egui::{self, RichText};

use crate::{icons, theme};

/// Grand titre d'une page.
pub fn page_header(ui: &mut egui::Ui, title: &str) {
    ui.horizontal(|ui| {
        ui.set_min_height(theme::ROW);
        ui.label(RichText::new(title).font(theme::title_font(theme::PAGE)));
    });
    ui.add_space(theme::GAP_BLOCK);
}

/// Carte opaque, sur toute la largeur.
pub fn card<R>(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(theme::SURFACE())
        .stroke(egui::Stroke::new(1.0, theme::BORDER()))
        .corner_radius(theme::RADIUS_BLOCK)
        .inner_margin(theme::GAP_INSET)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui)
        })
        .inner
}

/// Bouton principal : un seul par écran.
pub fn primary(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let (fill, ink) = if enabled { (theme::TEXT(), theme::BG()) } else { (egui::Color32::TRANSPARENT, theme::TEXT_DISABLED()) };
    let text = RichText::new(label).font(theme::title_font(theme::BODY)).color(ink);
    let mut button = egui::Button::new(text).fill(fill).corner_radius(theme::RADIUS).min_size(egui::vec2(0.0, theme::ROW));
    if !enabled {
        button = button.stroke(egui::Stroke::NONE);
    }
    let resp = ui
        .scope(|ui| {
            // Les couleurs disent déjà qu'il est désactivé : pas de voile en plus.
            ui.visuals_mut().disabled_alpha = 1.0;
            ui.add_enabled(enabled, button)
        })
        .inner;
    if !enabled {
        disabled_border(ui.painter(), resp.rect);
    }
    theme::focus_ring(ui.painter(), &resp, resp.rect, theme::RADIUS);
    resp
}

/// Bouton désactivé : liseré en pointillé, sans fond.
pub fn disabled_border(p: &egui::Painter, rect: egui::Rect) {
    let r = rect.shrink(0.5);
    let path = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    p.extend(egui::Shape::dashed_line(&path, egui::Stroke::new(1.0, theme::BORDER()), 4.0, 3.0));
}

/// Bouton qui remplace ou supprime : rouge, avec une icône. À placer sous une question.
pub fn danger(ui: &mut egui::Ui, icon: &icons::Icon, label: &str, enabled: bool) -> egui::Response {
    let ink = if enabled { theme::DANGER() } else { theme::TEXT_DISABLED() };
    let text = ui.painter().layout_no_wrap(label.to_owned(), theme::title_font(theme::BODY), egui::Color32::PLACEHOLDER);
    let size = egui::vec2(2.0 * theme::GAP_INSET + theme::ICON + theme::GAP + text.size().x, theme::ROW);
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let p = ui.painter();
    let on = enabled && (resp.hovered() || resp.has_focus());
    let ink = if on { theme::BG() } else { ink };
    if enabled {
        p.rect(rect, theme::RADIUS, if on { theme::DANGER() } else { egui::Color32::TRANSPARENT }, egui::Stroke::new(1.0, theme::DANGER()), egui::StrokeKind::Inside);
    } else {
        disabled_border(p, rect);
    }
    let x = rect.left() + theme::GAP_INSET;
    icons::paint(p, egui::Rect::from_center_size(egui::pos2(x + theme::ICON / 2.0, rect.center().y), egui::Vec2::splat(theme::ICON)), icon, ink);
    p.galley(egui::pos2(x + theme::ICON + theme::GAP, rect.center().y - text.size().y / 2.0), text, ink);
    theme::focus_ring(p, &resp, rect, theme::RADIUS);
    if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// Rond d'un choix unique.
pub fn radio(p: &egui::Painter, center: egui::Pos2, on: bool) {
    p.circle(center, theme::ICON_BIG / 2.0, theme::BG(), egui::Stroke::new(1.0, if on { theme::TEXT() } else { theme::CONTROL_BORDER() }));
    if on {
        p.circle_filled(center, theme::GAP_ICON, theme::TEXT());
    }
}

/// Phrase d'un pied de panneau, à gauche des boutons : elle dit pourquoi un bouton est désactivé, donc jamais coupée.
pub fn foot<'a>(ui: &mut egui::Ui, buttons: impl FnOnce(&mut egui::Ui) -> &'a str) {
    // Créés de gauche à droite, pour que Tab les suive ; calés à droite d'après leur largeur au passage d'avant.
    let id = ui.scope_id().with("pied");
    let known: f32 = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let (all, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), theme::ROW), egui::Sense::hover());
    let row = |rect| egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center));
    let mut right = ui.new_child(row(all.with_min_x((all.right() - known).max(all.left()))));
    let text = buttons(&mut right);
    let width = right.min_rect().width();
    if (width - known).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(id, width));
        ui.ctx().request_discard("pied de panneau");
    }
    let mut left = ui.new_child(row(all.with_max_x(all.right() - known - theme::GAP_INSET)));
    left.add(egui::Label::new(RichText::new(text).size(theme::DETAIL).color(theme::TEXT_MUTED())).wrap());
}

/// Ligne à deux bouts : `left` contre un bord, `right` contre l'autre, d'après sa largeur au passage d'avant.
pub fn ends<T>(ui: &mut egui::Ui, id: &str, height: f32, state: &mut T, left: impl FnOnce(&mut T, &mut egui::Ui), right: impl FnOnce(&mut T, &mut egui::Ui)) {
    let id = ui.scope_id().with((id, "bout"));
    let known: f32 = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let (all, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::hover());
    let row = |rect: egui::Rect| egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center));
    left(state, &mut ui.new_child(row(all.with_max_x((all.right() - known - theme::GAP).max(all.left()))).id_salt("gauche")));
    let mut end = ui.new_child(row(all.with_min_x((all.right() - known).max(all.left()))).id_salt("droite"));
    right(state, &mut end);
    let width = end.min_rect().width();
    if (width - known).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(id, width));
        ui.ctx().request_discard("bout de ligne");
    }
}

/// Icône et nombre dans un bouton de la hauteur d'une ligne ; `round` : pastille.
fn counted(ui: &mut egui::Ui, icon: &icons::Icon, n: usize, label: &str, on: bool, round: bool) -> egui::Response {
    let text = ui.painter().layout_no_wrap(n.to_string(), egui::FontId::proportional(theme::BODY), egui::Color32::PLACEHOLDER);
    let size = egui::vec2(2.0 * theme::GAP_INSET + theme::ICON + theme::GAP_ICON + text.size().x, theme::ROW);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let words = format!("{label} : {n}");
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &words));
    let (fill, ink) = match () {
        () if on => (theme::TEXT(), theme::BG()),
        () if resp.hovered() => (theme::SURFACE_HI(), theme::TEXT()),
        // Plein : l'accueil a une image en fond.
        () => (theme::BG(), theme::TEXT_MUTED()),
    };
    let radius = if round { (theme::ROW / 2.0) as u8 } else { theme::RADIUS };
    let p = ui.painter();
    p.rect(rect, radius, fill, egui::Stroke::new(1.0, if on { fill } else { theme::BORDER() }), egui::StrokeKind::Inside);
    let x = rect.left() + theme::GAP_INSET;
    icons::paint(p, egui::Rect::from_center_size(egui::pos2(x + theme::ICON / 2.0, rect.center().y), egui::Vec2::splat(theme::ICON)), icon, ink);
    p.galley(egui::pos2(x + theme::ICON + theme::GAP_ICON, rect.center().y - text.size().y / 2.0), text, ink);
    theme::focus_ring(p, &resp, rect, radius);
    resp.on_hover_text(words).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Largeur d'un menu.
const MENU: f32 = 233.0;

/// Ligne d'un menu. `more` : précision au survol.
pub fn item(ui: &mut egui::Ui, icon: &icons::Icon, label: &str, more: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(MENU, theme::ROW), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, theme::RADIUS, theme::SURFACE_HI());
    }
    let x = rect.left() + theme::GAP_INSET;
    icons::paint(p, egui::Rect::from_center_size(egui::pos2(x + theme::ICON / 2.0, rect.center().y), egui::Vec2::splat(theme::ICON)), icon, theme::TEXT_MUTED());
    let left = x + theme::ICON + theme::GAP_INSET;
    let mut job = egui::text::LayoutJob::simple_singleline(label.to_owned(), egui::FontId::proportional(theme::BODY), theme::TEXT());
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.right() - theme::GAP - left);
    let text = p.layout_job(job);
    p.galley(egui::pos2(left, rect.center().y - text.size().y / 2.0), text, theme::TEXT());
    theme::focus_ring(p, &resp, rect, theme::RADIUS);
    let resp = if more.is_empty() { resp } else { resp.on_hover_text(more) };
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Bouton de toute la largeur qui ouvre une liste de choix.
pub fn select(ui: &mut egui::Ui, icon: &icons::Icon, value: &str, label: &str, enabled: bool, list: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), theme::ROW), sense);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, enabled, format!("{label} : {value}")));
    let p = ui.painter();
    let ink = if enabled { theme::TEXT() } else { theme::TEXT_DISABLED() };
    p.rect(rect, theme::RADIUS, if resp.hovered() && enabled { theme::SURFACE_HI() } else { theme::BG() }, egui::Stroke::new(1.0, theme::BORDER()), egui::StrokeKind::Inside);
    let small = |x: f32| egui::Rect::from_center_size(egui::pos2(x, rect.center().y), egui::Vec2::splat(theme::ICON));
    icons::paint(p, small(rect.left() + theme::GAP_INSET + theme::ICON / 2.0), icon, theme::TEXT_MUTED());
    icons::paint(p, small(rect.right() - theme::GAP_INSET - theme::ICON / 2.0), &icons::UNFOLD, theme::TEXT_MUTED());
    let left = rect.left() + theme::GAP_INSET + theme::ICON + theme::GAP;
    let mut job = egui::text::LayoutJob::simple_singleline(value.to_owned(), egui::FontId::proportional(theme::BODY), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.right() - theme::GAP_INSET - theme::ICON - theme::GAP - left);
    let text = p.layout_job(job);
    p.galley(egui::pos2(left, rect.center().y - text.size().y / 2.0), text, ink);
    theme::focus_ring(p, &resp, rect, theme::RADIUS);
    // Un champ ou un calendrier peut s'y trouver : un clic dedans ne la ferme pas.
    egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).gap(theme::GAP_TIGHT).show(|ui| {
        ui.set_max_width(MENU);
        ui.spacing_mut().item_spacing.y = theme::GAP_TIGHT;
        list(ui);
    });
    resp.on_hover_text(label)
}

/// Un choix parmi quelques-uns, tous visibles.
pub fn choice(ui: &mut egui::Ui, label: &str, on: bool, width: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, theme::ROW), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, label));
    let (fill, ink) = match () {
        () if on => (theme::TEXT(), theme::BG()),
        () if resp.hovered() => (theme::SURFACE_HI(), theme::TEXT()),
        () => (theme::BG(), theme::TEXT()),
    };
    let p = ui.painter();
    p.rect(rect, theme::RADIUS, fill, egui::Stroke::new(1.0, if on { fill } else { theme::BORDER() }), egui::StrokeKind::Inside);
    p.text(rect.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(theme::BODY), ink);
    theme::focus_ring(p, &resp, rect, theme::RADIUS);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Bouton ordinaire, de la hauteur d'une ligne.
pub fn plain(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(egui::Button::new(label).min_size(egui::vec2(0.0, theme::ROW)))
}

/// Champ d'une ligne, avec son nom pour les lecteurs d'écran.
pub fn field(ui: &mut egui::Ui, text: &mut String, label: &str, hint: &str) -> egui::Response {
    let edit = egui::TextEdit::singleline(text).hint_text(hint).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(theme::GAP_INSET as i8, theme::GAP as i8));
    let resp = ui.add_sized([ui.available_width(), theme::ROW], edit.align(egui::Align2::LEFT_CENTER));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
    theme::focus_ring(ui.painter(), &resp, resp.rect, theme::RADIUS);
    resp
}

/// Choix nombreux dans un menu : la liste défile.
pub fn list(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::vertical().max_height(6.0 * (theme::ROW + theme::GAP_TIGHT)).show(ui, body);
}

/// Filtre : pastille avec son nombre.
pub fn chip(ui: &mut egui::Ui, icon: &icons::Icon, n: usize, label: &str, on: bool) -> egui::Response {
    counted(ui, icon, n, label, on, true)
}

/// Bouton avec un nombre.
pub fn count_button(ui: &mut egui::Ui, icon: &icons::Icon, n: usize, label: &str) -> egui::Response {
    counted(ui, icon, n, label, false, false)
}

/// Bouton de lancement d'une carte, à la place `rect`. `why` : la raison s'il est désactivé.
pub fn play(ui: &egui::Ui, rect: egui::Rect, label: &str, why: Option<&str>) -> bool {
    let enabled = why.is_none();
    let resp = ui.interact(rect, ui.scope_id().with(label), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let p = ui.painter();
    let ink = if enabled { theme::BG() } else { theme::TEXT_DISABLED() };
    if enabled {
        let mix = if resp.is_pointer_button_down_on() || resp.hovered() { 0.10 } else { 0.0 };
        p.rect_filled(rect, theme::RADIUS, theme::blend(theme::ACCENT(), theme::BG(), mix));
    } else {
        p.rect_filled(rect, theme::RADIUS, theme::BG());
        disabled_border(p, rect);
    }
    icons::paint(p, egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(theme::ICON_BIG)), &icons::PLAY, ink);
    theme::focus_ring(p, &resp, rect, theme::RADIUS);
    let resp = resp.on_hover_text(why.unwrap_or(label));
    enabled && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Titre d'un panneau et son bouton à droite ; vrai au clic. `over` : le projet, ou rien.
pub fn panel_head(ui: &mut egui::Ui, over: &str, title: &str, icon: &icons::Icon, tip: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = theme::GAP_TIGHT;
            if !over.is_empty() {
                ui.label(RichText::new(over).small().color(theme::TEXT_FAINT()));
            }
            ui.label(RichText::new(title).font(theme::title_font(theme::PANEL)));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close = icons::small_button(ui, icon, tip, true).clicked();
        });
    });
    ui.add_space(theme::GAP_INSET);
    close
}

/// Laisse la barre de défilement déborder dans la marge de droite : le contenu garde les mêmes bords que le reste.
pub fn with_scroll_bar<R>(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let area = ui.available_rect_before_wrap();
    let mut wide = ui.new_child(egui::UiBuilder::new().max_rect(area.with_max_x(area.right() + theme::SCROLL_BAR)).id_salt("defilement"));
    let result = body(&mut wide);
    let used = wide.min_rect();
    ui.advance_cursor_after_rect(used.with_max_x(used.right().min(area.right())));
    result
}

/// Grand bouton à la taille `size`, icône et texte centrés.
pub fn wide_button(ui: &mut egui::Ui, icon: Option<&icons::Icon>, label: &str, main: bool, size: egui::Vec2) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let (fill, ink) = if main { (theme::TEXT(), theme::BG()) } else { (theme::SURFACE_HI(), theme::TEXT()) };
    let mix = if resp.is_pointer_button_down_on() {
        0.10
    } else if resp.hovered() {
        0.06
    } else {
        0.0
    };
    let border = if main { fill } else { theme::CONTROL_BORDER() };
    ui.painter().rect(rect, theme::RADIUS, theme::blend(fill, ink, mix), egui::Stroke::new(1.0, border), egui::StrokeKind::Inside);
    let font = if main { theme::title_font(theme::BODY) } else { egui::FontId::proportional(theme::BODY) };
    let text = ui.painter().layout_no_wrap(label.to_owned(), font, ink);
    let shift = if icon.is_some() { theme::ICON + theme::GAP } else { 0.0 };
    let left = rect.center().x - (text.size().x + shift) / 2.0;
    if let Some(icon) = icon {
        icons::paint(ui.painter(), egui::Rect::from_center_size(egui::pos2(left + theme::ICON / 2.0, rect.center().y), egui::Vec2::splat(theme::ICON)), icon, ink);
    }
    ui.painter().galley(egui::pos2(left + shift, rect.center().y - text.size().y / 2.0), text, ink);
    theme::focus_ring(ui.painter(), &resp, rect, theme::RADIUS);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Bandeau à liseré : titre en gras, explication, puis d'éventuelles actions.
pub fn banner(ui: &mut egui::Ui, icon: &icons::Icon, color: egui::Color32, title: &str, text: &str, more: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(theme::SURFACE()).stroke(egui::Stroke::new(1.0, color)).corner_radius(theme::RADIUS_BLOCK).inner_margin(theme::GAP_INSET).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = theme::GAP;
            icons::show(ui, icon, theme::ICON, color);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = theme::GAP_ICON;
                ui.label(RichText::new(title).font(theme::title_font(theme::BODY)));
                if !text.is_empty() {
                    ui.label(RichText::new(text).color(theme::TEXT_MUTED()));
                }
                more(ui);
            });
        });
    });
}

/// Champ de recherche : Ctrl+F l'atteint, Échap le vide.
pub fn search_field(ui: &mut egui::Ui, query: &mut String, width: f32, label: &str) -> egui::Response {
    let edit = egui::TextEdit::singleline(query).hint_text("Ctrl+F").align(egui::Align2::LEFT_CENTER).margin(egui::Margin { left: 28, right: 8, top: 8, bottom: 8 });
    let mut resp = ui.add_sized([width, theme::ROW], edit);
    let icon = egui::Rect::from_center_size(resp.rect.left_center() + egui::vec2(16.0, 0.0), egui::Vec2::splat(theme::ICON));
    theme::focus_ring(ui.painter(), &resp, resp.rect, theme::RADIUS);
    icons::paint(ui.painter(), icon, &icons::SEARCH, theme::TEXT_FAINT());
    // Un panneau ouvert par-dessus : le clavier est pour lui.
    if ui.memory(|m| m.top_modal_layer()).is_none_or(|top| top == ui.layer_id()) {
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
