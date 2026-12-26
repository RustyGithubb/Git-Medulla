//! Versions en grand : tout l'historique, son graphe, et les fichiers de la version choisie.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Shape, Stroke, pos2, vec2};
use hub_core::Result;
use hub_core::vcs::{self, Change, ChangeKind, Content, Entry, Name, Overview, Place};

use super::cloning::{detail, hint};
use super::project::since;
use super::receiving::{FOOT, Line, big, centre, columns, foot_line, kind, rows};
use super::{Library, ago, versions};
use crate::jobs::{Job, Poll};
use crate::overlay::{Panel, large_area, panel_scroll};
use crate::{icons, theme, widgets};

/// Versions lues d'un coup.
const PAGE: usize = 200;
const ROW: f32 = theme::ROW;
/// Voies du graphe ; au-delà, elles se partagent la dernière.
const LANES: usize = 3;
const LANE: f32 = theme::GAP_BLOCK;
const GRAPH: f32 = theme::GAP_INSET + LANES as f32 * LANE;

pub(super) struct Browser {
    pub panel: Panel,
    file: PathBuf,
    /// État montré : l'historique est relu quand il change.
    seen: Option<Overview>,
    max: usize,
    reading: Option<Job<Result<vcs::History>>>,
    list: Option<Result<(vcs::History, Vec<Drawn>)>>,
    /// Identifiant de la version choisie ; vide pour les changements en cours.
    chosen: String,
    /// À amener à l'écran.
    reveal: bool,
    contents: HashMap<String, Result<Content>>,
    opening: Option<(String, Job<Result<Content>>)>,
}

impl Browser {
    /// Projet montré et ses versions, une fois lues.
    pub fn versions(&self) -> Option<(&PathBuf, &vcs::History)> {
        Some((&self.file, &self.list.as_ref()?.as_ref().ok()?.0))
    }
}

enum Do {
    Choose(String),
    More,
    Retry,
    Check,
    Receive,
    Send,
    Close,
}

impl Default for Browser {
    fn default() -> Self {
        Browser {
            panel: Panel::new("versions"),
            file: PathBuf::new(),
            seen: None,
            max: PAGE,
            reading: None,
            list: None,
            chosen: String::new(),
            reveal: false,
            contents: HashMap::new(),
            opening: None,
        }
    }
}

/// Traits d'une ligne du graphe, dont le point est sur la voie `lane`.
#[derive(Clone, Debug, Default, PartialEq)]
struct Drawn {
    lane: usize,
    /// Depuis le haut : voie, vers le point ou tout droit, et version du serveur seulement.
    top: Vec<(usize, bool, bool)>,
    /// Vers le bas : voie, depuis le point ou tout droit, et version du serveur seulement.
    bottom: Vec<(usize, bool, bool)>,
}

/// Place chaque version sur une voie. Celle d'ici garde la première.
fn draw_lanes(entries: &[Entry], here: Option<&str>, changes: bool) -> Vec<Drawn> {
    // Version attendue sur chaque voie, trait venu du serveur, et trait déjà commencé.
    let mut lanes: Vec<Option<(String, bool, bool)>> = vec![here.map(|id| (id.to_owned(), false, changes))];
    let mut all = Vec::new();
    for e in entries {
        let id = &e.version.id;
        let waiting = |l: &Option<(String, bool, bool)>| l.as_ref().is_some_and(|l| l.0 == *id);
        let lane = lanes.iter().position(waiting).or_else(|| lanes.iter().position(Option::is_none)).unwrap_or_else(|| {
            lanes.push(None);
            lanes.len() - 1
        });
        let mut d = Drawn { lane, ..Default::default() };
        for (i, l) in lanes.iter_mut().enumerate() {
            let Some((wanted, server, started)) = l.clone() else { continue };
            let arrives = wanted == *id;
            if started {
                d.top.push((i, arrives, server));
            }
            if arrives {
                *l = None;
            } else if started {
                d.bottom.push((i, false, server));
            }
        }
        let server = e.version.place == Place::Server;
        for (n, parent) in e.parents.iter().enumerate() {
            let known = lanes.iter().position(|l| l.as_ref().is_some_and(|l| l.0 == *parent && (n > 0 || l.2)));
            let to = match known {
                // Déjà attendue ailleurs : la première garde sa voie, et la rejoindra plus bas.
                Some(i) if n > 0 => i,
                _ if n == 0 => {
                    lanes[lane] = Some((parent.clone(), server, true));
                    lane
                }
                _ => {
                    let free = lanes.iter().position(Option::is_none).unwrap_or(lanes.len());
                    if free == lanes.len() {
                        lanes.push(None);
                    }
                    lanes[free] = Some((parent.clone(), server, true));
                    free
                }
            };
            if let Some(l) = &mut lanes[to] {
                l.2 = true;
            }
            d.bottom.push((to, true, server));
        }
        all.push(d);
    }
    all
}

impl Library {
    pub fn history_open(&self) -> bool {
        self.browser.panel.is_open()
    }

    /// `chosen` : identifiant d'une version, ou vide pour la première ligne.
    pub(super) fn open_history(&mut self, ctx: &egui::Context, file: &Path, chosen: String) {
        let b = &mut self.browser;
        if b.file != file {
            (b.list, b.contents, b.max, b.seen) = (None, HashMap::new(), PAGE, None);
        }
        (b.file, b.chosen, b.reveal) = (file.to_path_buf(), chosen, true);
        if !b.panel.is_open() {
            b.panel.toggle(ctx);
        }
        ctx.request_repaint();
    }

    pub(super) fn update_history(&mut self, ctx: &egui::Context) {
        let file = self.browser.file.clone();
        let state = match self.servers.get(&file).and_then(|s| s.state.as_ref()) {
            Some(Ok(Some(o))) => Some(o.clone()),
            _ => None,
        };
        let b = &mut self.browser;
        if !b.panel.is_open() {
            // Fermé : rien ne continue, et une lecture abandonnée sera refaite.
            if b.reading.is_some() {
                b.seen = None;
            }
            (b.reading, b.opening) = (None, None);
            return;
        }
        let Some(dir) = file.parent().map(Path::to_path_buf) else { return };
        if b.reading.is_none() && (b.list.is_none() || (state.is_some() && state != b.seen)) {
            b.seen = state;
            let (dir, max) = (dir.clone(), b.max);
            b.reading = Some(Job::start(ctx, move || vcs::history(&dir, max)));
        }
        match b.reading.as_ref().map(Job::poll) {
            Some(Poll::Done(done)) => {
                let changed = b.seen.as_ref().map_or(0, |o| o.changed);
                b.list = Some(done.map(|h| {
                    let here = h.entries.iter().find(|e| e.names.iter().any(|n| n.current)).or_else(|| h.entries.iter().find(|e| e.version.place != Place::Server));
                    let drawn = draw_lanes(&h.entries, here.map(|e| e.version.id.as_str()), changed > 0);
                    if (b.chosen.is_empty() && changed == 0) || (!b.chosen.is_empty() && !h.entries.iter().any(|e| e.version.id == b.chosen)) {
                        b.chosen = h.entries.first().map(|e| e.version.id.clone()).unwrap_or_default();
                    }
                    (h, drawn)
                }));
                b.reading = None;
            }
            Some(Poll::Lost) => {
                b.list = Some(Err(hub_core::Error::new(t!("La lecture s'est arrêtée. Réessaie.", "Reading stopped. Try again."), "fil de lecture interrompu")));
                b.reading = None;
            }
            _ => {}
        }
        match b.opening.as_ref().map(|(_, job)| job.poll()) {
            Some(Poll::Done(done)) => {
                if let Some((id, _)) = b.opening.take() {
                    b.contents.insert(id, done);
                }
            }
            Some(Poll::Lost) => {
                if let Some((id, _)) = b.opening.take() {
                    b.contents.insert(id, Err(hub_core::Error::new(t!("La lecture s'est arrêtée. Réessaie.", "Reading stopped. Try again."), "fil de lecture interrompu")));
                }
            }
            _ => {}
        }
        // Une seule lecture à la fois : en descendant vite, les versions traversées ne sont pas toutes lues.
        if b.opening.is_none() && matches!(b.list, Some(Ok(_))) && !b.chosen.is_empty() && !b.contents.contains_key(&b.chosen) {
            let id = b.chosen.clone();
            b.opening = Some((b.chosen.clone(), Job::start(ctx, move || vcs::content(&dir, &id))));
        }
    }

    pub fn show_history(&mut self, ctx: &egui::Context) {
        let file = self.browser.file.clone();
        let mut panel = std::mem::replace(&mut self.browser.panel, Panel::new("versions"));
        let checking = self.servers.get(&file).is_some_and(|s| s.checking());
        let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let mut action = None;
        let b = &mut self.browser;
        panel.show(ctx, large_area, |ui, bottom, opening| {
            if widgets::panel_head(ui, &name, t!("Versions", "Versions"), &icons::SHRINK, t!("Réduire (Échap)", "Shrink (Esc)")) {
                action = Some(Do::Close);
            }
            let asked = body(ui, b, checking, bottom - FOOT, opening);
            foot_line(ui);
            action = foot(ui, b.seen.as_ref()).or(asked).or(action.take());
        });
        self.browser.panel = panel;
        let b = &mut self.browser;
        match action {
            Some(Do::Choose(id)) => (b.chosen, b.reveal) = (id, true),
            Some(Do::More) => {
                b.max += PAGE;
                b.seen = None;
            }
            Some(Do::Retry) => {
                b.contents.retain(|_, c| c.is_ok());
                if matches!(b.list, Some(Err(_))) {
                    b.list = None;
                }
            }
            Some(Do::Check) => self.check_server(ctx, &file),
            Some(Do::Receive) => {
                b.panel.close(ctx);
                self.open_receiving(ctx, &file);
            }
            Some(Do::Send) => {
                b.panel.close(ctx);
                self.open_sending(ctx, &file);
            }
            Some(Do::Close) => b.panel.close(ctx),
            None => {}
        }
    }
}

fn body(ui: &mut egui::Ui, b: &mut Browser, checking: bool, bottom: f32, opening: bool) -> Option<Do> {
    let mut action = None;
    let changed = b.seen.as_ref().map_or(0, |o| o.changed);
    match &b.list {
        None => centre(ui, bottom, |ui| {
            ui.add(egui::Spinner::new().size(theme::ICON_BIG));
            ui.label(RichText::new(t!("Lecture des versions…", "Reading versions…")).font(theme::title_font(theme::SECTION)));
        }),
        Some(Err(e)) => panel_scroll(ui, bottom, opening, |ui| {
            widgets::banner(ui, &icons::WARNING, theme::DANGER(), t!("Versions illisibles", "Unreadable versions"), &e.message, |ui| {
                if ui.button(t!("Réessayer", "Try again")).clicked() {
                    action = Some(Do::Retry);
                }
                widgets::error_detail(ui, e);
            });
        }),
        Some(Ok((h, _))) if h.entries.is_empty() && changed == 0 => centre(ui, bottom, |ui| {
            big(ui, &icons::CLOCK, t!("Aucune version", "No version"));
            hint(ui, t!("Envoie une première version pour la voir ici.", "Send a first version to see it here."));
        }),
        Some(Ok((h, drawn))) => {
            let mut asked = None;
            let mut reveal = std::mem::take(&mut b.reveal);
            let list = |ui: &mut egui::Ui, height: f32| {
                if let Some(a) = server_line(ui, b.seen.as_ref(), checking) {
                    asked = Some(a);
                }
                let height = height - (theme::ROW - ui.text_style_height(&egui::TextStyle::Body)).max(0.0);
                if let Some(a) = timeline(ui, h, drawn, changed, &b.chosen, height, std::mem::take(&mut reveal)) {
                    asked = Some(a);
                }
            };
            let entry = h.entries.iter().find(|e| e.version.id == b.chosen);
            columns(ui, bottom, opening, false, theme::GOLDEN, list, |ui| match entry {
                Some(e) => {
                    if version(ui, e, b.contents.get(&b.chosen), bottom) {
                        action = Some(Do::Retry);
                    }
                }
                None => {
                    ui.label(RichText::new(pending(changed)).font(theme::title_font(theme::SECTION)));
                    hint(ui, t!("Ils ne sont pas encore dans une version. Envoyer montre leur liste.", "They are not in a version yet. Send shows their list."));
                }
            });
            action = asked.or(action);
        }
    }
    action
}

fn pending(n: usize) -> String {
    if n == 1 {
        t!("Changements en cours (1\u{a0}fichier)", "Changes in progress (1\u{a0}file)").to_owned()
    } else {
        t!(format!("Changements en cours ({n}\u{a0}fichiers)"), format!("Changes in progress ({n}\u{a0}files)"))
    }
}

fn server_line(ui: &mut egui::Ui, state: Option<&Overview>, checking: bool) -> Option<Do> {
    let mut action = None;
    ui.horizontal(|ui| {
        ui.set_min_height(theme::ROW);
        ui.spacing_mut().item_spacing.x = theme::GAP;
        let Some(o) = state.filter(|o| o.remote) else {
            return hint(ui, t!("Aucun serveur", "No server"));
        };
        if checking {
            ui.add(egui::Spinner::new().size(theme::ICON));
            return hint(ui, t!("Vérification du serveur…", "Checking the server…"));
        }
        match o.fetched.map(|d| ago(since(d))) {
            Some(d) => hint(ui, &t!(format!("Serveur vérifié {d}"), format!("Server checked {d}"))),
            None => hint(ui, t!("Serveur non vérifié", "Server not checked")),
        }
        if icons::small_button(ui, &icons::REFRESH, t!("Vérifier le serveur", "Check the server"), true).clicked() {
            action = Some(Do::Check);
        }
    });
    action
}

/// Liste et graphe. Haut et bas changent de version.
fn timeline(ui: &mut egui::Ui, h: &vcs::History, drawn: &[Drawn], changed: usize, chosen: &str, height: f32, reveal: bool) -> Option<Do> {
    let mut action = None;
    let first = usize::from(changed > 0);
    let total = first + h.entries.len();
    // En étroit, tout défile : la liste garde ses lignes.
    let height = if h.more && ui.ctx().content_rect().width() >= theme::NARROW_W { height - ROW - theme::GAP } else { height };
    let id_of = |i: usize| if i < first { String::new() } else { h.entries[i - first].version.id.clone() };
    let at = if chosen.is_empty() { 0 } else { first + h.entries.iter().position(|e| e.version.id == chosen).unwrap_or_default() };
    let focus = ui.scope_id().with("versions_clavier");
    if reveal {
        ui.memory_mut(|m| m.request_focus(focus));
    }
    if ui.memory(|m| m.has_focus(focus)) {
        let pressed = |k| ui.input(|i| i.num_presses(k)) as isize;
        let page = (height / ROW).max(2.0) as isize - 1;
        let by = pressed(egui::Key::ArrowDown) - pressed(egui::Key::ArrowUp) + page * (pressed(egui::Key::PageDown) - pressed(egui::Key::PageUp));
        let to = at.saturating_add_signed(by).min(first + h.entries.len().max(1) - 1);
        if to != at && to < first + h.entries.len() {
            action = Some(Do::Choose(id_of(to)));
        }
    }
    let frame = egui::Frame::new().stroke(Stroke::new(1.0, theme::BORDER())).corner_radius(theme::RADIUS_BLOCK).inner_margin(theme::GAP_ICON - 1.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let height = (height - 2.0 * theme::GAP_ICON).min(total as f32 * ROW);
        egui::ScrollArea::vertical().id_salt("historique").max_height(height).min_scrolled_height(height).auto_shrink([false, true]).show_rows(ui, ROW, total, |ui, shown| {
            if reveal {
                let top = ui.max_rect().top() + (at as f32 - shown.start as f32) * ROW;
                ui.scroll_to_rect(Rect::from_min_size(pos2(ui.max_rect().left(), top), vec2(1.0, ROW)), None);
            }
            let names = versions::names_width(ui.painter(), h.entries.iter().map(|e| e.version.author.as_str()), ui.available_width() - GRAPH);
            for i in shown {
                let entry = i.checked_sub(first).map(|n| (&h.entries[n], &drawn[n]));
                if row(ui, entry, changed, i == at, names) {
                    action = Some(Do::Choose(id_of(i)));
                    ui.memory_mut(|m| m.request_focus(focus));
                }
            }
        });
    });
    let rect = frame.response.rect;
    let resp = ui.interact(rect, focus, Sense::focusable_noninteractive());
    resp.widget_info(|| {
        let name = if at < first { pending(changed) } else { h.entries[at - first].version.message.clone() };
        egui::WidgetInfo::labeled(egui::Role::List, true, t!(format!("Versions, choisie : {name}"), format!("Versions, chosen: {name}")))
    });
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(focus, egui::EventFilter { vertical_arrows: true, ..Default::default() }));
    }
    theme::focus_ring(ui.painter(), &resp, rect, theme::RADIUS_BLOCK);
    if h.more {
        ui.add_space((theme::GAP - ui.spacing().item_spacing.y).max(0.0));
        if ui.button(t!("Afficher plus de versions", "Show more versions")).clicked() {
            action = Some(Do::More);
        }
    }
    action
}

/// `None` : changements en cours. Vrai au clic.
fn row(ui: &mut egui::Ui, entry: Option<(&Entry, &Drawn)>, changed: usize, on: bool, names: f32) -> bool {
    // Le clavier passe par la liste entière : une seule étape de Tab.
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let key = entry.map_or("", |(e, _)| e.version.id.as_str());
    let resp = ui.interact(rect, ui.scope_id().with(("version", key)), Sense::CLICK);
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let text_area = Rect::from_min_max(pos2(rect.left() + GRAPH, rect.top()), rect.max);
    if on {
        p.rect_filled(text_area, theme::RADIUS, theme::TEXT());
    } else if resp.hovered() {
        p.rect_filled(text_area, theme::RADIUS, theme::SURFACE_HI());
    }
    let (ink, muted) = if on { (theme::BG(), theme::BG()) } else { (theme::TEXT(), theme::TEXT_MUTED()) };
    let y = rect.center().y;
    let mut x = text_area.left() + theme::GAP;
    let mut right = rect.right() - theme::GAP;
    let icon = |icon: &icons::Icon, x: f32, color: Color32| icons::paint(&p, Rect::from_center_size(pos2(x + theme::ICON / 2.0, y), egui::Vec2::splat(theme::ICON)), icon, color);
    let mut tip;
    let message = match entry {
        None => {
            icon(&icons::PENCIL, x + (theme::ICON_BIG - theme::ICON) / 2.0, muted);
            x += theme::ICON_BIG + theme::GAP;
            tip = pending(changed);
            tip.clone()
        }
        Some((e, _)) => {
            let v = &e.version;
            let (author, date) = (v.author.trim(), ago(since(v.date)));
            versions::author_badge(&p, pos2(x + theme::ICON_BIG / 2.0, y), theme::ICON_BIG / 2.0, author, &v.email);
            x += theme::ICON_BIG + theme::GAP;
            x += versions::author_name(&p, pos2(x, y), names, author, ink);
            tip = format!("{}\n{author} · {date}", v.message);
            right = p.text(pos2(right, y), egui::Align2::RIGHT_CENTER, &date, egui::FontId::proportional(theme::DETAIL), muted).left() - theme::GAP;
            if let Some((i, color, words)) = versions::place(v.place) {
                icon(i, right - theme::ICON, if on { ink } else { color });
                right -= theme::ICON + theme::GAP;
                tip += &format!("\n{words}");
            }
            for n in &e.names {
                x += tag(&p, n, pos2(x, y), (right - x) * 0.4, ink) + theme::GAP_ICON;
                tip += &format!("\n{}", name_words(n));
            }
            v.message.clone()
        }
    };
    let mut job = egui::text::LayoutJob::simple_singleline(message, egui::FontId::proportional(theme::BODY), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width((right - x).max(0.0));
    let galley = p.layout_job(job);
    p.galley(pos2(x, y - galley.size().y / 2.0), galley, ink);
    graph(&p, rect, entry, on);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &tip));
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn name_words(n: &Name) -> String {
    match (n.server, n.current) {
        (true, _) => t!(format!("Serveur : {}", n.text), format!("Server: {}", n.text)),
        (_, true) => t!(format!("Branche ouverte : {}", n.text), format!("Open branch: {}", n.text)),
        _ => t!(format!("Branche : {}", n.text), format!("Branch: {}", n.text)),
    }
}

/// Étiquette : icône et nom, liseré pointillé pour le serveur. Rend sa largeur.
fn tag(p: &egui::Painter, n: &Name, left: Pos2, max: f32, ink: Color32) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(n.text.clone(), egui::FontId::proportional(theme::DETAIL), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width((max - theme::ICON - 2.0 * theme::GAP).max(0.0));
    let text = p.layout_job(job);
    let width = theme::ICON + text.size().x + theme::GAP_TIGHT + 2.0 * theme::GAP_ICON;
    let rect = Rect::from_min_size(left - vec2(0.0, theme::ICON_BIG / 2.0), vec2(width, theme::ICON_BIG));
    if n.server {
        let r = rect.shrink(0.5);
        p.extend(Shape::dashed_line(&[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()], Stroke::new(1.0, ink), 4.0, 3.0));
    } else {
        p.rect_stroke(rect, theme::GAP_ICON, Stroke::new(1.0, ink), egui::StrokeKind::Inside);
    }
    let icon = match (n.server, n.current) {
        (true, _) => &icons::CLOUD,
        (_, true) => &icons::CHECK,
        _ => &icons::FOLDER,
    };
    icons::paint(p, Rect::from_center_size(pos2(rect.left() + theme::GAP_ICON + theme::ICON / 2.0, left.y), egui::Vec2::splat(theme::ICON)), icon, ink);
    p.galley(pos2(rect.left() + theme::GAP_ICON + theme::ICON + theme::GAP_TIGHT, left.y - text.size().y / 2.0), text, ink);
    width
}

fn graph(p: &egui::Painter, rect: Rect, entry: Option<(&Entry, &Drawn)>, on: bool) {
    let x = |lane: usize| rect.left() + theme::GAP_INSET + lane.min(LANES - 1) as f32 * LANE;
    let y = rect.center().y;
    let trace = |from: Pos2, to: Pos2, server: bool| {
        let stroke = Stroke::new(1.5, if server { theme::ACCENT() } else { theme::TEXT_MUTED() });
        let path = if from.x == to.x {
            vec![from, to]
        } else {
            let mid = (from.y + to.y) / 2.0;
            let curve = egui::epaint::CubicBezierShape::from_points_stroke([from, pos2(from.x, mid), pos2(to.x, mid), to], false, Color32::TRANSPARENT, Stroke::NONE);
            curve.flatten(Some(0.2))
        };
        if server {
            p.extend(Shape::dashed_line(&path, stroke, 6.0, 3.0));
        } else {
            p.add(Shape::line(path, stroke));
        }
    };
    let Some((e, d)) = entry else {
        // Relié à la version ouverte, toujours sur la première voie.
        trace(pos2(x(0), y), pos2(x(0), rect.bottom()), false);
        dot(p, pos2(x(0), y), on, theme::SURFACE(), theme::TEXT());
        return;
    };
    let center = pos2(x(d.lane), y);
    for &(lane, arrives, server) in &d.top {
        trace(pos2(x(lane), rect.top()), if arrives { center } else { pos2(x(lane), y) }, server);
    }
    for &(lane, leaves, server) in &d.bottom {
        trace(if leaves { center } else { pos2(x(lane), y) }, pos2(x(lane), rect.bottom()), server);
    }
    let color = if e.version.place == Place::Server { theme::ACCENT() } else { theme::TEXT_MUTED() };
    dot(p, center, on, if e.parents.len() > 1 { theme::SURFACE() } else { color }, color);
    if e.parents.len() > 1 {
        p.circle_filled(center, 2.0, color);
    }
}

fn dot(p: &egui::Painter, c: Pos2, on: bool, fill: Color32, border: Color32) {
    p.circle(c, 5.0, fill, Stroke::new(1.5, border));
    if on {
        p.circle_stroke(c, 8.0, Stroke::new(1.5, theme::TEXT()));
    }
}

/// Version choisie. Vrai pour relire ses fichiers.
fn version(ui: &mut egui::Ui, e: &Entry, content: Option<&Result<Content>>, bottom: f32) -> bool {
    let mut retry = false;
    let v = &e.version;
    ui.spacing_mut().item_spacing.y = theme::GAP_INSET;
    ui.label(RichText::new(&v.message).font(theme::title_font(theme::SECTION)));
    versions::signed(ui, v);
    // Le reste du message : la première ligne est déjà le titre.
    if let Some(Ok(c)) = content
        && let Some(rest) = c.message.split_once('\n').map(|(_, r)| r.trim()).filter(|r| !r.is_empty())
    {
        ui.label(RichText::new(rest).color(theme::TEXT_MUTED()));
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = theme::GAP_TIGHT;
        if let Some((_, _, words)) = versions::place(v.place) {
            detail(ui, words);
        }
        e.names.iter().for_each(|n| detail(ui, &name_words(n)));
        if e.parents.len() > 1 {
            detail(ui, t!("Réunit deux suites de versions", "Joins two lines of versions"));
        }
    });
    ui.horizontal(|ui| {
        ui.set_min_height(theme::ROW);
        ui.spacing_mut().item_spacing.x = theme::GAP_ICON;
        ui.label(RichText::new(v.id.chars().take(10).collect::<String>()).small().monospace().color(theme::TEXT_MUTED())).on_hover_text(&v.id);
        if icons::small_button(ui, &icons::COPY, t!("Copier l'identifiant", "Copy the identifier"), true).clicked() {
            ui.ctx().copy_text(v.id.clone());
        }
    });
    match content {
        None => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(theme::ICON));
                hint(ui, t!("Lecture des fichiers…", "Reading the files…"));
            });
        }
        Some(Err(e)) => {
            widgets::error(ui, e);
            retry = ui.button(t!("Réessayer", "Try again")).clicked();
        }
        Some(Ok(c)) if c.alone => hint(
            ui,
            t!(
                "La version d'avant n'est pas sur cette machine : ses fichiers ne peuvent pas être comparés.",
                "The version before it is not on this computer: its files cannot be compared."
            ),
        ),
        Some(Ok(c)) if c.changes.is_empty() => hint(ui, t!("Aucun fichier changé.", "No file changed.")),
        Some(Ok(c)) => {
            hint(ui, &totals(&c.changes));
            // Au moins deux fichiers et demi ; sinon jusqu'en bas du panneau, marge de la zone comprise.
            let height = (bottom - ui.cursor().top() - theme::GAP_ICON).max(2.5 * theme::ROW_TALL);
            rows(ui, &v.id, c.changes.len(), height, |i| {
                let c = &c.changes[i];
                let (icon, state) = kind(c.kind, c.size);
                Line::new(icon, &c.path, state)
            });
        }
    }
    retry
}

fn totals(changes: &[Change]) -> String {
    let n = |k| changes.iter().filter(|c| c.kind == k).count();
    let parts = [
        (n(ChangeKind::Added), t!("ajouté", "added"), t!("ajoutés", "added")),
        (n(ChangeKind::Modified), t!("modifié", "modified"), t!("modifiés", "modified")),
        (n(ChangeKind::Deleted), t!("supprimé", "deleted"), t!("supprimés", "deleted")),
    ];
    parts.iter().filter(|p| p.0 > 0).map(|(n, one, many)| format!("{n} {}", if *n == 1 { one } else { many })).collect::<Vec<_>>().join(" · ")
}

fn foot(ui: &mut egui::Ui, state: Option<&Overview>) -> Option<Do> {
    let mut action = None;
    widgets::foot(ui, |ui| {
        if let Some(o) = state {
            if o.incoming > 0 && ui.button(format!("{} {}", t!("Récupérer", "Get"), o.incoming)).clicked() {
                action = Some(Do::Receive);
            }
            if o.changed + o.unsent > 0 && ui.button(t!("Envoyer", "Send")).clicked() {
                action = Some(Do::Send);
            }
        }
        if ui.button(t!("Fermer", "Close")).clicked() {
            action = Some(Do::Close);
        }
        ""
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::server::Server;
    use std::time::{Duration, SystemTime};

    fn entry(id: &str, parents: &[&str], place: Place, message: &str, author: &str) -> Entry {
        let date = SystemTime::now() - Duration::from_secs(90_000);
        Entry {
            version: vcs::Version { id: id.into(), author: author.into(), email: String::new(), message: message.into(), date, place },
            parents: parents.iter().map(|p| (*p).to_owned()).collect(),
            names: vec![],
        }
    }

    fn sample() -> Vec<Entry> {
        let mut all = vec![
            entry("s2", &["s1"], Place::Server, "Réglage du brouillard", "Camille"),
            entry("s1", &["b"], Place::Server, "Sons du port", "Alex"),
            entry("m", &["l1", "x1"], Place::Local, "Réunion avec les versions du serveur", "Sacha"),
            entry("l1", &["b"], Place::Local, "Lumière tournante du phare", "Sacha"),
            entry("x1", &["b"], Place::Both, "Vagues près du quai", "Alex"),
            entry("b", &["a"], Place::Both, "Premier port jouable", "Sacha"),
            entry("a", &[], Place::Both, "Création du projet", "Sacha"),
        ];
        all[0].names.push(Name { text: "origin".into(), server: true, current: false });
        all[2].names.push(Name { text: "main".into(), server: false, current: true });
        all
    }

    #[test]
    fn voies_du_graphe() {
        let d = draw_lanes(&sample(), Some("m"), false);
        assert_eq!(d.iter().map(|d| d.lane).collect::<Vec<_>>(), [1, 1, 0, 0, 2, 0, 0]);
        // Rien au-dessus de la version ouverte, sans changement en cours ; un trait sinon.
        assert!(!d[2].top.iter().any(|t| t.0 == 0) && draw_lanes(&sample(), Some("m"), true)[2].top.contains(&(0, true, false)));
        // La réunion part vers ses deux versions, et tout se rejoint sur « b ».
        assert!(d[2].bottom.contains(&(0, true, false)) && d[2].bottom.contains(&(2, true, false)));
        assert_eq!(d[5].top, [(0, true, false), (1, true, true), (2, true, false)]);
        assert!(d[6].bottom.is_empty());
        // Chaque trait qui sort d'une ligne entre dans la suivante, sur la même voie.
        for w in d.windows(2) {
            let lanes = |l: &[(usize, bool, bool)]| l.iter().map(|t| t.0).collect::<std::collections::BTreeSet<_>>();
            assert_eq!(lanes(&w[0].bottom), lanes(&w[1].top));
        }
    }

    fn cases() -> Vec<(&'static str, Library, Vec<&'static str>)> {
        let change = |path: &str, kind, size| Change { path: path.into(), kind, size };
        let content = Content {
            message: "Réglage du brouillard\n\nPlus dense la nuit.".into(),
            changes: vec![
                change("Content/Blueprints/BP_Bateau.uasset", ChangeKind::Modified, Some(180_000)),
                change("Content/FX/Brouillard.uasset", ChangeKind::Added, Some(2_400_000)),
                change("Vieux.uasset", ChangeKind::Deleted, None),
            ],
            alone: false,
        };
        let state = Overview { changed: 3, incoming: 2, unsent: 2, remote: true, compared: true, fetched: Some(SystemTime::now()), ..Default::default() };
        let list = || {
            let entries = sample();
            let drawn = draw_lanes(&entries, Some("m"), true);
            Some(Ok((vcs::History { entries, more: true }, drawn)))
        };
        let words = vec![
            "Versions",
            "Changements en cours (3\u{a0}fichiers)",
            "Sons du port",
            "main",
            "origin",
            "Plus dense la nuit.",
            "1 ajouté · 1 modifié · 1 supprimé",
            "Brouillard.uasset",
            "Pas encore récupérée",
            "Récupérer 2",
            "Afficher plus de versions",
        ];
        [
            ("grand", list(), "s2", words),
            ("changements", list(), "", vec!["Ils ne sont pas encore dans une version."]),
            ("lecture", None, "", vec!["Lecture des versions…"]),
            ("erreur", Some(Err(hub_core::Error::new("Git a échoué.", "détail"))), "", vec!["Versions illisibles", "Réessayer"]),
            ("vide", Some(Ok(Default::default())), "", vec!["Aucune version"]),
        ]
        .into_iter()
        .map(|(name, list, chosen, words)| {
            let mut l = Library::with(Default::default(), None, None);
            let file = PathBuf::from("/jeux/Lanterne Creuse.uproject");
            l.servers.insert(file.clone(), Server { state: Some(Ok(Some(state.clone()))), checked: true, ..Default::default() });
            let b = &mut l.browser;
            (b.file, b.list, b.chosen) = (file, list, chosen.into());
            b.seen = (name != "vide").then(|| state.clone());
            b.contents.insert("s2".into(), Ok(content.clone()));
            (name, l, words)
        })
        .collect()
    }

    fn read(shape: &Shape, all: &mut String) {
        match shape {
            Shape::Text(t) => *all += &format!("{}\n", t.galley.text()),
            Shape::Vec(v) => v.iter().for_each(|s| read(s, all)),
            _ => {}
        }
    }

    fn frame(ctx: &egui::Context, l: &mut Library, size: egui::Vec2, key: Option<egui::Key>) -> String {
        let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }).into_iter().collect();
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| l.show_history(ui.ctx()));
        out.textures_delta.clear();
        let mut text = String::new();
        out.shapes.iter().for_each(|s| read(&s.shape, &mut text));
        text
    }

    #[test]
    fn chaque_etat_s_affiche() {
        for size in [vec2(1280.0, 800.0), vec2(683.0, 1600.0)] {
            for (name, mut l, words) in cases() {
                let ctx = egui::Context::default();
                theme::apply(&ctx);
                l.browser.panel.toggle(&ctx);
                let mut text = String::new();
                for _ in 0..4 {
                    text = frame(&ctx, &mut l, size, None);
                }
                for w in words.into_iter() {
                    assert!(text.contains(w), "{name} {size:?} : « {w} » absent de :\n{text}");
                }
            }
        }
    }

    #[test]
    fn fleches_et_echap() {
        let size = vec2(1280.0, 800.0);
        // Autant de Tab qu'il en faut pour atteindre la liste ; la flèche descend alors d'une version.
        let reached = (0..8).find_map(|tabs| {
            let ctx = egui::Context::default();
            theme::apply(&ctx);
            let (_, mut l, _) = cases().swap_remove(0);
            l.browser.panel.toggle(&ctx);
            frame(&ctx, &mut l, size, None);
            for _ in 0..tabs {
                frame(&ctx, &mut l, size, Some(egui::Key::Tab));
            }
            frame(&ctx, &mut l, size, Some(egui::Key::ArrowDown));
            (l.browser.chosen == "s1").then_some((ctx, l))
        });
        let (ctx, mut l) = reached.expect("liste hors d'atteinte au clavier");
        frame(&ctx, &mut l, size, Some(egui::Key::ArrowUp));
        frame(&ctx, &mut l, size, Some(egui::Key::ArrowUp));
        assert_eq!(l.browser.chosen, "");
        frame(&ctx, &mut l, size, Some(egui::Key::Escape));
        assert!(!l.history_open());
    }
}
