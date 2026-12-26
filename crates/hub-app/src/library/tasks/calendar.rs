//! Petit calendrier pour choisir un jour.

use eframe::egui::{self, FontId, RichText, Sense, Stroke, StrokeKind, Vec2, vec2};
use hub_core::date;

use crate::{icons, theme};

/// Premier jour du mois de `day`, décalé de `by` mois.
fn month(day: i64, by: i64) -> i64 {
    let (y, m, _) = date::civil(day);
    let n = y * 12 + m - 1 + by;
    date::number(n.div_euclid(12), n.rem_euclid(12) + 1, 1)
}

/// `shown` : un jour du mois montré. Renvoie le jour cliqué.
pub(super) fn show(ui: &mut egui::Ui, shown: &mut i64, chosen: Option<i64>) -> Option<i64> {
    let mut picked = None;
    let today = date::today();
    let first = month(*shown, 0);
    let (year, m, _) = date::civil(first);
    let names = t!(
        ["Janvier", "Février", "Mars", "Avril", "Mai", "Juin", "Juillet", "Août", "Septembre", "Octobre", "Novembre", "Décembre"],
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]
    );
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    ui.set_width(7.0 * theme::ROW);
    ui.horizontal(|ui| {
        if icons::small_button(ui, &icons::BACK, t!("Mois précédent", "Previous month"), true).clicked() {
            *shown = month(first, -1);
        }
        let name = RichText::new(format!("{} {year}", names[m as usize - 1])).font(theme::title_font(theme::BODY));
        ui.add_sized([5.0 * theme::ROW, theme::ROW], egui::Label::new(name));
        if icons::small_button(ui, &icons::NEXT, t!("Mois suivant", "Next month"), true).clicked() {
            *shown = month(first, 1);
        }
    });
    ui.horizontal(|ui| {
        for d in t!(["L", "M", "M", "J", "V", "S", "D"], ["M", "T", "W", "T", "F", "S", "S"]) {
            ui.add_sized([theme::ROW, theme::GAP_BLOCK], egui::Label::new(RichText::new(d).size(theme::DETAIL).color(theme::TEXT_MUTED())));
        }
    });
    // Le 1ᵉʳ janvier 1970 était un jeudi.
    let start = first - (first + 3).rem_euclid(7);
    for week in 0..6 {
        ui.horizontal(|ui| {
            for day in start + week * 7..start + week * 7 + 7 {
                let (_, dm, d) = date::civil(day);
                let (rect, resp) = ui.allocate_exact_size(vec2(theme::ROW, theme::ROW), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen == Some(day), date::text(day)));
                let p = ui.painter();
                let (cell, on) = (rect.shrink(2.0), chosen == Some(day));
                if on || resp.hovered() {
                    p.rect_filled(cell, theme::RADIUS, if on { theme::TEXT() } else { theme::SURFACE_HI() });
                }
                if day == today {
                    p.rect_stroke(cell, theme::RADIUS, Stroke::new(1.0, theme::ACCENT()), StrokeKind::Inside);
                }
                let ink = match () {
                    () if on => theme::BG(),
                    () if dm != m => theme::TEXT_DISABLED(),
                    () => theme::TEXT(),
                };
                p.text(rect.center(), egui::Align2::CENTER_CENTER, d.to_string(), FontId::proportional(theme::BODY), ink);
                theme::focus_ring(p, &resp, cell, theme::RADIUS);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    picked = Some(day);
                }
            }
        });
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mois_voisins() {
        let day = |t: &str| date::parse(t).unwrap();
        assert_eq!((month(day("2026-12-25"), 1), month(day("2026-01-31"), -1), month(day("2024-02-29"), 0)), (day("2027-01-01"), day("2025-12-01"), day("2024-02-01")));
    }
}
