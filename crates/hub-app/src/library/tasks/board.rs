//! Les trois colonnes et leurs cartes, à glisser de l'une à l'autre.

use eframe::egui::{self, Color32, DragAndDrop, FontId, Id, LayerId, Order, Painter, Rect, RichText, Sense, Shape, Stroke, StrokeKind, UiBuilder, Vec2, pos2, vec2};
use hub_core::date;
use hub_core::tasks::{Column, Entry, Task};

use super::column_name;
use crate::library::versions::author_badge;
use crate::{icons, theme};

pub(super) enum Do {
    New,
    Open(String),
    Move(String, Column),
    Enlarge,
    Shrink,
    Save,
    Delete,
    Close,
    /// Enregistrer à part, comme tâche neuve.
    SaveApart,
    /// Fermer le Hub sans enregistrer.
    Quit,
    PickAsset,
    Follow(String),
}

pub(super) struct Looks<'a> {
    /// Cartes par colonne ; les autres sont dans le grand tableau.
    pub limit: Option<usize>,
    /// Rien ne se déplace pendant un enregistrement ou une récupération.
    pub frozen: bool,
    pub me: &'a str,
}

/// Carte en main.
struct Held(String);

const BADGE: f32 = theme::ICON_BIG / 2.0;
/// Colonne sans carte.
const EMPTY: f32 = theme::ROW_TALL;

/// `keep` : les tâches montrées.
pub(super) fn show(ui: &mut egui::Ui, list: &[Entry], keep: impl Fn(&Task) -> bool, looks: &Looks) -> Option<Do> {
    let mut action = None;
    let gap = theme::GAP_INSET;
    let all = ui.available_rect_before_wrap();
    let width = ((all.width() - 2.0 * gap) / 3.0).floor();
    let backs: Vec<_> = Column::ALL.iter().map(|_| ui.painter().add(Shape::Noop)).collect();
    let mut bottom = all.top();
    for (i, column) in Column::ALL.into_iter().enumerate() {
        let left = all.left() + i as f32 * (width + gap);
        let place = Rect::from_min_size(pos2(left, all.top()), vec2(width, f32::INFINITY)).shrink(theme::GAP);
        let mut inner = ui.new_child(UiBuilder::new().max_rect(place).id_salt(i));
        // Une tâche illisible reste visible dans la première colonne.
        let cards: Vec<&Entry> = list.iter().filter(|e| e.task.as_ref().map_or(i == 0, |t| t.column == column && keep(t))).collect();
        action = fill(&mut inner, column, &cards, looks).or(action);
        bottom = bottom.max(inner.min_rect().bottom() + theme::GAP);
    }
    let pointer = ui.input(|i| i.pointer.interact_pos()).filter(|p| ui.clip_rect().contains(*p));
    let held = DragAndDrop::has_payload_of_type::<Held>(ui.ctx());
    for (i, column) in Column::ALL.into_iter().enumerate() {
        let rect = Rect::from_min_max(pos2(all.left() + i as f32 * (width + gap), all.top()), pos2(all.left() + i as f32 * (width + gap) + width, bottom));
        let over = held && pointer.is_some_and(|p| rect.contains(p));
        let border = if over { theme::ACCENT() } else { theme::BORDER() };
        ui.painter().set(backs[i], egui::epaint::RectShape::new(rect, theme::RADIUS, theme::BG(), Stroke::new(1.0, border), StrokeKind::Inside));
        if over
            && ui.input(|i| i.pointer.any_released())
            && let Some(card) = DragAndDrop::take_payload::<Held>(ui.ctx())
        {
            action = Some(Do::Move(card.0.clone(), column));
        }
    }
    ui.advance_cursor_after_rect(Rect::from_min_max(all.min, pos2(all.right(), bottom)));
    action
}

fn fill(ui: &mut egui::Ui, column: Column, cards: &[&Entry], looks: &Looks) -> Option<Do> {
    let mut action = None;
    ui.spacing_mut().item_spacing.y = theme::GAP;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP;
        ui.label(RichText::new(column_name(column)).font(theme::title_font(theme::BODY)));
        ui.label(RichText::new(cards.len().to_string()).color(theme::TEXT_MUTED()));
    });
    if cards.is_empty() {
        ui.allocate_space(vec2(ui.available_width(), EMPTY));
    }
    let shown = looks.limit.unwrap_or(usize::MAX);
    for e in cards.iter().take(shown) {
        if ui.push_id(&e.id, |ui| card(ui, e, looks)).inner {
            action = Some(Do::Open(e.id.clone()));
        }
    }
    if cards.len() > shown {
        let more = cards.len() - shown;
        let label = t!(format!("+ {more} dans le tableau"), format!("+ {more} on the board"));
        if ui.add(egui::Button::new(RichText::new(label).size(theme::DETAIL).color(theme::TEXT_MUTED())).frame_when_inactive(false)).clicked() {
            action = Some(Do::Enlarge);
        }
    }
    action
}

/// Vrai si la carte est à ouvrir.
fn card(ui: &mut egui::Ui, e: &Entry, looks: &Looks) -> bool {
    let width = ui.available_width();
    let today = date::today();
    let title = e.task.as_ref().map_or(t!("Tâche illisible", "Unreadable task"), |t| t.title.as_str());
    let mut job = egui::text::LayoutJob::simple(title.to_owned(), FontId::proportional(theme::BODY), theme::TEXT(), width - 2.0 * theme::GAP_INSET);
    job.wrap.max_rows = 2;
    let title_text = ui.painter().layout_job(job);
    let foot = e.unsent || e.task.as_ref().is_ok_and(|t| t.due.is_some() || !t.owner.is_empty() || !t.tags.is_empty());
    let height = 2.0 * theme::GAP_INSET + title_text.size().y + if foot { theme::GAP + theme::ICON_BIG } else { 0.0 };
    let movable = !looks.frozen && e.task.is_ok();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), if movable { Sense::click_and_drag() } else { Sense::click() });
    let words = e.task.as_ref().map_or_else(|x| x.message.clone(), |t| spoken(t, today, e.unsent));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{title}. {words}")));
    if movable {
        resp.dnd_set_drag_payload(Held(e.id.clone()));
    }
    let paint = |p: &Painter, rect: Rect, lifted: bool| draw(p, rect, e, title_text.clone(), resp.hovered() || lifted, today, looks.me);
    if resp.dragged() {
        // La place d'origine reste marquée ; la carte suit la souris.
        ui.painter().rect_stroke(rect, theme::RADIUS, Stroke::new(1.0, theme::BORDER()), StrokeKind::Inside);
        if let Some(pointer) = ui.input(|i| i.pointer.interact_pos())
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
        {
            let p = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::unique("tache_en_main")));
            paint(&p, rect.translate(pointer - from), true);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        return false;
    }
    paint(ui.painter(), rect, false);
    theme::focus_ring(ui.painter(), &resp, rect, theme::RADIUS);
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let resp = if words.is_empty() { resp } else { resp.on_hover_text(words) };
    resp.clicked()
}

fn draw(p: &Painter, rect: Rect, e: &Entry, title: std::sync::Arc<egui::Galley>, lit: bool, today: i64, me: &str) {
    let border = match () {
        () if e.task.is_err() => theme::DANGER(),
        () if lit => theme::TEXT(),
        () => theme::BORDER(),
    };
    p.rect(rect, theme::RADIUS, theme::SURFACE_HI(), Stroke::new(1.0, border), StrokeKind::Inside);
    p.galley(rect.min + Vec2::splat(theme::GAP_INSET), title, theme::TEXT());
    let y = rect.bottom() - theme::GAP_INSET - BADGE;
    let (mut x, mut right) = (rect.left() + theme::GAP_INSET, rect.right() - theme::GAP_INSET);
    let icon = |x: f32, icon: &icons::Icon, color: Color32| icons::paint(p, Rect::from_center_size(pos2(x + theme::ICON / 2.0, y), Vec2::splat(theme::ICON)), icon, color);
    if e.unsent {
        right -= theme::ICON;
        icon(right, &icons::UP, theme::TEXT_MUTED());
        right -= theme::GAP;
    }
    let Ok(t) = &e.task else { return };
    if !t.owner.is_empty() {
        right -= 2.0 * BADGE;
        let center = pos2(right + BADGE, y);
        author_badge(p, center, BADGE, &t.owner, "");
        if super::same_person(&t.owner, me) {
            p.circle_stroke(center, BADGE, Stroke::new(1.0, theme::ACCENT()));
        }
        right -= theme::GAP;
    }
    if let Some(due) = t.due {
        let late = due < today && t.column != Column::Done;
        let color = if late { theme::DANGER() } else { theme::TEXT_MUTED() };
        icon(x, if late { &icons::WARNING } else { &icons::CALENDAR }, color);
        x += theme::ICON + theme::GAP_ICON;
        x = p.text(pos2(x, y), egui::Align2::LEFT_CENTER, short_date(due, today), FontId::proportional(theme::DETAIL), color).right() + theme::GAP;
    }
    if right - x > theme::ROW && !t.tags.is_empty() {
        let mut job = egui::text::LayoutJob::simple_singleline(t.tags.join(" · "), FontId::proportional(theme::DETAIL), theme::TEXT_MUTED());
        job.wrap = egui::text::TextWrapping::truncate_at_width(right - x);
        let tags = p.layout_job(job);
        p.galley(pos2(x, y - tags.size().y / 2.0), tags, theme::TEXT_MUTED());
    }
}

/// Ce que la carte montre par des signes.
fn spoken(t: &Task, today: i64, unsent: bool) -> String {
    let due = t.due.map(|d| {
        let date = short_date(d, today);
        if d < today && t.column != Column::Done {
            t!(format!("En retard : {date}"), format!("Overdue: {date}"))
        } else {
            t!(format!("Échéance : {date}"), format!("Due: {date}"))
        }
    });
    let unsent = unsent.then(|| t!("Pas encore envoyée", "Not sent yet").to_owned());
    [Some(t.owner.clone()), due, Some(t.tags.join(", ")), unsent].into_iter().flatten().filter(|w| !w.is_empty()).collect::<Vec<_>>().join("\n")
}

/// « demain », « 31 déc. », ou avec l'année si ce n'est pas celle-ci.
pub(super) fn short_date(day: i64, today: i64) -> String {
    match day - today {
        -1 => return t!("hier", "yesterday").to_owned(),
        0 => return t!("aujourd'hui", "today").to_owned(),
        1 => return t!("demain", "tomorrow").to_owned(),
        _ => {}
    }
    let (y, m, d) = date::civil(day);
    let names = t!(
        ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."],
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
    );
    let month = names[m as usize - 1];
    if y == date::civil(today).0 { format!("{d} {month}") } else { format!("{d} {month} {y}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_courtes() {
        let day = |t: &str| date::parse(t).unwrap();
        let today = day("2026-12-25");
        assert_eq!(short_date(today + 1, today), t!("demain", "tomorrow"));
        assert_eq!(short_date(day("2026-12-31"), today), t!("31 déc.", "31 Dec"));
        assert_eq!(short_date(day("2027-02-01"), today), t!("1 févr. 2027", "1 Feb 2027"));
    }
}
