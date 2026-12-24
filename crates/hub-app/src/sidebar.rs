//! Navigation : pilules flottantes à gauche (pages au centre, réglages en bas).

use eframe::egui::{self, Color32, CornerRadius, Margin, Order, Painter, Pos2, Rect, Sense, Shadow, Stroke, StrokeKind, vec2};

use crate::app::Page;
use crate::theme;

const PILL_W: f32 = 56.0;
const BUTTON: f32 = 40.0;
const PADDING: f32 = 8.0;
const SCREEN_MARGIN: f32 = 16.0;

/// Pilule des pages ; renvoie la page cliquée.
pub fn pages(ctx: &egui::Context, window: Rect, current: &Page) -> Option<Page> {
    let n = Page::ALL.len() as f32;
    let height = n * BUTTON + (n - 1.0) * PADDING + 2.0 * PADDING;
    let mut clicked = None;
    pill(ctx, "nav_pages", Pos2::new(window.left() + SCREEN_MARGIN, window.center().y - height / 2.0), |ui| {
        for page in Page::ALL {
            let icon = match page {
                Page::Library | Page::Project(_) | Page::Document { .. } => library_icon,
            };
            // La page d'un projet fait partie de la bibliothèque.
            let on = page == *current || matches!((&page, current), (Page::Library, Page::Project(_)));
            if button(ui, page.label(), on, icon) {
                clicked = Some(page);
            }
        }
    });
    clicked
}

/// Pilule ⚙️ ; vrai au clic.
pub fn gear(ctx: &egui::Context, window: Rect, open: bool) -> bool {
    let pos = Pos2::new(window.left() + SCREEN_MARGIN, window.bottom() - SCREEN_MARGIN - PILL_W);
    let mut clicked = false;
    pill(ctx, "nav_reglages", pos, |ui| clicked = button(ui, t!("Réglages", "Settings"), open, gear_icon));
    clicked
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
    icon(ui.painter(), Rect::from_center_size(rect.center(), vec2(18.0, 18.0)), ink);
    theme::focus_ring(ui.painter(), &resp, rect, radius);
    resp.on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Étagères : deux jaquettes en haut, deux plus basses dessous.
fn library_icon(p: &Painter, r: Rect, c: Color32) {
    let s = Stroke::new(1.5, c);
    for (x, y, h) in [(0.0, 0.0, 9.0), (10.0, 0.0, 9.0), (0.0, 12.0, 6.0), (10.0, 12.0, 6.0)] {
        p.rect_stroke(Rect::from_min_size(r.min + vec2(x, y), vec2(8.0, h)), CornerRadius::same(1), s, StrokeKind::Inside);
    }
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
