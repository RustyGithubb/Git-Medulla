//! Navigation : pilules flottantes à gauche (pages au centre, réglages en bas).

use eframe::egui::{self, Color32, CornerRadius, Margin, Order, Painter, Pos2, Rect, Sense, Shadow, Stroke, vec2};

use crate::app::Page;
use crate::theme;

const PILL_W: f32 = theme::ROW_TALL;
const BUTTON: f32 = theme::ROW_TALL - 2.0 * theme::GAP;
const PADDING: f32 = theme::GAP;
const SCREEN_MARGIN: f32 = theme::EDGE;
/// Pilule Compte, sous la barre de titre.
const ACCOUNT_TOP: f32 = theme::CONTENT_TOP;

/// Pilule des pages ; renvoie la page cliquée.
pub fn pages(ctx: &egui::Context, window: Rect, current: &Page) -> Option<Page> {
    let n = Page::ALL.len() as f32;
    let height = n * BUTTON + (n - 1.0) * PADDING + 2.0 * PADDING;
    let mut clicked = None;
    // Centrée, mais jamais sous la pilule ⚙️ ni sur la pilule Compte.
    let lowest = window.bottom() - 2.0 * SCREEN_MARGIN - PILL_W - height;
    let top = (window.center().y - height / 2.0).min(lowest).max(window.top() + ACCOUNT_TOP + PILL_W + SCREEN_MARGIN);
    pill(ctx, "nav_pages", Pos2::new(window.left() + SCREEN_MARGIN, top), |ui| {
        for page in Page::ALL {
            let icon = match page {
                Page::Login | Page::Library | Page::Project(_) | Page::Online(_) | Page::Document { .. } => library_icon,
            };
            // La page d'un projet fait partie de la bibliothèque.
            let on = page == *current || matches!((&page, current), (Page::Library, Page::Project(_) | Page::Online(_)));
            if button(ui, page.label(), on, icon) {
                clicked = Some(page);
            }
        }
    });
    clicked
}

/// Pilule ⚙️ ; vrai au clic. `news` : une mise à jour attend, une pastille le dit.
pub fn gear(ctx: &egui::Context, window: Rect, open: bool, news: bool) -> bool {
    let pos = Pos2::new(window.left() + SCREEN_MARGIN, window.bottom() - SCREEN_MARGIN - PILL_W);
    let mut clicked = false;
    pill(ctx, "nav_reglages", pos, |ui| {
        let label = if news { t!("Réglages : mise à jour disponible", "Settings: update available") } else { t!("Réglages", "Settings") };
        let at = ui.cursor().min + vec2(BUTTON - theme::GAP_ICON, theme::GAP_ICON);
        clicked = button(ui, label, open, gear_icon);
        if news {
            ui.painter().circle(at, theme::GAP / 2.0, theme::ACCENT(), Stroke::new(1.5, theme::BG()));
        }
    });
    clicked
}

/// Pilule Compte, en haut ; vrai au clic. `paint` dessine l'image dans un rond de centre et rayon donnés.
pub fn account(ctx: &egui::Context, window: Rect, open: bool, name: Option<&str>, paint: impl FnOnce(&Painter, Pos2, f32)) -> bool {
    let pos = window.min + vec2(SCREEN_MARGIN, ACCOUNT_TOP);
    egui::Area::new(egui::Id::unique("nav_compte"))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(vec2(PILL_W, PILL_W), Sense::click());
            resp.widget_info(|| {
                let who = name.unwrap_or(t!("non connecté", "not signed in"));
                egui::WidgetInfo::selected(egui::Role::Button, true, open, t!(format!("Compte : {who}"), format!("Account: {who}")))
            });
            let radius = PILL_W / 2.0;
            let p = ui.painter();
            p.add(Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(140) }.as_shape(rect, radius));
            p.circle_filled(rect.center(), radius, theme::blend(theme::BG(), theme::TEXT(), 0.04));
            let (width, color) = if open {
                (2.0, theme::TEXT())
            } else if resp.hovered() {
                (1.0, theme::TEXT_MUTED())
            } else {
                (1.0, theme::BORDER())
            };
            paint(p, rect.center(), radius - width);
            p.circle_stroke(rect.center(), radius - width / 2.0, Stroke::new(width, color));
            theme::focus_ring(p, &resp, rect, radius as u8);
            resp.on_hover_text(t!("Compte", "Account")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
        })
        .inner
}

fn pill(ctx: &egui::Context, id: &str, pos: Pos2, body: impl FnOnce(&mut egui::Ui)) {
    egui::Area::new(egui::Id::unique(id)).order(Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
        egui::Frame::new()
            .fill(theme::blend(theme::BG(), theme::TEXT(), 0.04))
            .stroke(Stroke::new(1.0, theme::BORDER()))
            .corner_radius(CornerRadius::same((PILL_W / 2.0) as u8))
            .inner_margin(Margin::same(PADDING as i8))
            .shadow(Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(140) })
            .show(ui, |ui| {
                ui.set_width(BUTTON);
                ui.spacing_mut().item_spacing.y = PADDING;
                body(ui);
            });
    });
}

fn button(ui: &mut egui::Ui, label: &str, on: bool, icon: fn(&Painter, Rect, Color32)) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(BUTTON, BUTTON), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
    let (fill, ink) = if on {
        (theme::TEXT(), theme::BG())
    } else if resp.is_pointer_button_down_on() {
        (theme::blend(theme::SURFACE_HI(), theme::TEXT(), 0.10), theme::TEXT())
    } else if resp.hovered() {
        (theme::blend(theme::SURFACE_HI(), theme::TEXT(), 0.06), theme::TEXT())
    } else {
        (Color32::TRANSPARENT, theme::TEXT_MUTED())
    };
    let radius = (BUTTON / 2.0) as u8;
    ui.painter().rect_filled(rect, CornerRadius::same(radius), fill);
    icon(ui.painter(), Rect::from_center_size(rect.center(), egui::Vec2::splat(theme::ICON_BIG)), ink);
    theme::focus_ring(ui.painter(), &resp, rect, radius);
    resp.on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn library_icon(p: &Painter, r: Rect, c: Color32) {
    crate::icons::paint(p, r, &crate::icons::HOME, c);
}

fn gear_icon(p: &Painter, r: Rect, c: Color32) {
    let (center, rad) = (r.center(), r.width() / 2.0);
    p.circle_stroke(center, rad * 0.62, Stroke::new(1.6, c));
    p.circle_stroke(center, rad * 0.24, Stroke::new(1.6, c));
    for i in 0..8 {
        let d = egui::Vec2::angled(i as f32 * std::f32::consts::TAU / 8.0);
        p.line_segment([center + d * rad * 0.62, center + d * rad], Stroke::new(2.6, c));
    }
}
