//! Affichage d'un PDF en livre ouvert, dont les pages tournent (géométrie de `lecteur.html`).

use std::collections::HashMap;
use std::f32::consts::PI;
use std::time::Duration;

use eframe::egui::containers::scroll_area::{DragScroll, ScrollSource};
use eframe::egui::emath::GuiRounding;
use eframe::egui::epaint::{Mesh, Shadow, Vertex, WHITE_UV};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, EventFilter, FontId, Key, Modifiers, Painter, Rect, Role, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureId, Vec2, lerp, pos2,
    vec2,
};

use crate::pdf::{Book, Event};
use crate::{icons, theme};

const MARGIN: f32 = theme::GAP_INSET;
/// En dessous, deux pages seraient illisibles.
const MIN_PAGE: f32 = 300.0;
const SINGLE_MAX: f32 = 560.0;
const TURN_S: f64 = 0.45;
/// Appuis plus rapprochés (touche maintenue) : pas d'animation.
const REPEAT_S: f64 = 0.15;
/// La page qui tourne : bandes, rangées, souplesse, relief.
const STRIPS: usize = 24;
const ROWS: usize = 4;
const BEND: f32 = 0.35;
const LIFT: f32 = 0.06;
/// Largeur de l'ombre du pli, en part de la page.
const FOLD: f32 = 0.07;
/// Plus grand côté d'une page dessinée, en pixels.
const PAGE_PIXELS: f32 = 4096.0;

/// Pages de chaque ouverture : la première seule, comme une couverture, puis deux par deux.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Plan {
    pages: usize,
    two: bool,
}

impl Plan {
    fn count(self) -> usize {
        if self.two { self.pages / 2 + 1 } else { self.pages }
    }

    /// Ouverture qui contient une page.
    fn of(self, page: usize) -> usize {
        if self.two { page.div_ceil(2) } else { page }
    }

    /// Page de gauche, page de droite.
    fn spread(self, s: usize) -> [Option<usize>; 2] {
        if !self.two {
            return [None, Some(s)];
        }
        [(s > 0).then(|| 2 * s - 1), Some(2 * s).filter(|p| *p < self.pages)]
    }

    fn first(self, s: usize) -> usize {
        if self.two { (2 * s).saturating_sub(1) } else { s }
    }
}

/// Page en l'air, entre l'ouverture `low` et la suivante.
struct Turn {
    low: usize,
    /// 0 : posée à droite ; 1 : posée à gauche.
    at: f64,
    forward: bool,
    time: f64,
}

struct Drawn {
    size: (u32, u32),
    texture: TextureHandle,
}

pub(super) struct View {
    book: Book,
    sizes: Vec<Vec2>,
    /// Document en paysage : une page à la fois.
    slides: bool,
    plan: Plan,
    page: usize,
    turn: Option<Turn>,
    pressed: f64,
    /// Le système demande de réduire les animations.
    still: bool,
    zoom: f32,
    offset: Vec2,
    stage: Vec2,
    to_top: bool,
    /// Largeur de page, et moment de son dernier changement.
    width: (f32, f64),
    drawn: HashMap<usize, Drawn>,
    failed: HashMap<usize, String>,
    /// Depuis quand une page à l'écran est attendue.
    waiting: HashMap<usize, f64>,
}

/// Deux pages côte à côte, et boîte de chaque page.
fn layout(stage: Vec2, slides: bool, zoom: f32) -> (bool, Vec2) {
    let ratio = if slides { 16.0 / 9.0 } else { 210.0 / 297.0 };
    let room = (stage - Vec2::splat(2.0 * MARGIN)).max(Vec2::splat(40.0));
    let alone = room.x.min(room.y * ratio);
    let pair = (room.x / 2.0).min(room.y * ratio);
    let two = !slides && pair >= MIN_PAGE;
    let width = match (two, slides || alone >= MIN_PAGE) {
        (true, _) => pair,
        (false, true) => alone,
        // Trop petite en entier : ajustée à la largeur, et défilante.
        (false, false) => room.x.min(SINGLE_MAX),
    };
    let width = (width * zoom).floor();
    (two, vec2(width, (width / ratio).floor()))
}

impl View {
    pub fn new(book: Book, sizes: Vec<Vec2>) -> View {
        let slides = sizes.iter().filter(|s| s.x > s.y).count() * 2 > sizes.len();
        let plan = Plan { pages: sizes.len(), two: false };
        View {
            book,
            sizes,
            slides,
            plan,
            page: 0,
            turn: None,
            pressed: f64::MIN,
            still: reduced_motion(),
            zoom: 1.0,
            offset: Vec2::ZERO,
            stage: Vec2::ZERO,
            // egui garde le défilement du document précédent.
            to_top: true,
            width: (0.0, 0.0),
            drawn: HashMap::new(),
            failed: HashMap::new(),
            waiting: HashMap::new(),
        }
    }

    /// « Pages 4-5 / 50 », ou « 4-5 / 50 » en court.
    pub fn label(&self, short: bool) -> String {
        let n = self.plan.pages;
        let (one, both) = if short { ("", "") } else { (t!("Page ", "Page "), t!("Pages ", "Pages ")) };
        match self.plan.spread(self.plan.of(self.page)) {
            [Some(l), Some(r)] => format!("{both}{}-{} / {n}", l + 1, r + 1),
            [l, r] => format!("{one}{} / {n}", l.or(r).unwrap_or(0) + 1),
        }
    }

    pub fn can_turn(&self, forward: bool) -> bool {
        let s = self.plan.of(self.page);
        if forward { s + 1 < self.plan.count() } else { s > 0 }
    }

    pub fn turn(&mut self, ctx: &egui::Context, forward: bool) {
        let time = ctx.input(|i| i.time);
        let repeated = time - self.pressed < REPEAT_S;
        self.pressed = time;
        if !self.can_turn(forward) {
            return;
        }
        let s = self.plan.of(self.page);
        let low = if forward { s } else { s - 1 };
        self.page = self.plan.first(if forward { s + 1 } else { s - 1 });
        self.to_top = true;
        self.turn = match self.turn.take() {
            _ if self.still || self.zoom > 1.0 || repeated => None,
            // Demi-tour : la même page revient d'où elle est.
            Some(t) if t.low == low && t.forward != forward => Some(Turn { forward, ..t }),
            _ => Some(Turn { low, at: if forward { 0.0 } else { 1.0 }, forward, time }),
        };
        ctx.request_repaint();
    }

    pub fn show(&mut self, ui: &mut egui::Ui, area: Rect, zoom: f32) {
        self.receive(ui.ctx());
        let time = ui.input(|i| i.time);
        let (two, page) = layout(area.size(), self.slides, zoom);
        if two != self.plan.two || zoom != self.zoom {
            self.turn = None;
        }
        self.plan.two = two;
        if self.width.0 != page.x {
            self.width = (page.x, time);
        }
        if let Some(t) = &mut self.turn {
            let step = (time - t.time) / TURN_S;
            t.at = (t.at + if t.forward { step } else { -step }).clamp(0.0, 1.0);
            t.time = time;
            if t.at == if t.forward { 1.0 } else { 0.0 } {
                self.turn = None;
            } else {
                ui.ctx().request_repaint();
            }
        }

        let content = (vec2(if two { 2.0 * page.x } else { page.x }, page.y) + Vec2::splat(2.0 * MARGIN)).max(area.size());
        let id = egui::Id::unique("livre");
        let scrolls = content.y > area.height() + 0.5;
        self.keys(ui, id, scrolls);
        let source = ScrollSource { drag: DragScroll::Always, ..ScrollSource::ALL };
        let mut scroll = egui::ScrollArea::both().id_salt("scene").auto_shrink(false).scroll_source(source);
        if zoom != self.zoom {
            // Le centre de l'écran reste au même endroit du livre.
            let half = self.stage / 2.0;
            scroll = scroll.scroll_offset(((self.offset + half) * (zoom / self.zoom) - half).max(Vec2::ZERO));
            self.zoom = zoom;
        } else if std::mem::take(&mut self.to_top) {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        self.stage = area.size();
        let out = ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            scroll.show(ui, |ui| {
                let delta = self.scroll_keys(ui, id, scrolls);
                if delta != Vec2::ZERO {
                    ui.scroll_with_delta(delta);
                }
                let (rect, _) = ui.allocate_exact_size(content, Sense::hover());
                let resp = ui.interact(rect, id, Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(Role::Image, true, self.label(false)));
                self.paint(ui, rect, page, time);
                theme::focus_ring(ui.painter(), &resp, self.opening(rect.center(), page), 0);
            })
        });
        self.offset = out.inner.state.clamped_offset();
        self.ask(ui, page, time);
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(Some(event)) = self.book.event() {
            let Event::Page((page, size), result) = event else { continue };
            match result {
                Ok(image) => {
                    let texture = ctx.load_texture("page", image, egui::TextureOptions::LINEAR);
                    self.drawn.insert(page, Drawn { size, texture });
                }
                Err(e) => {
                    self.failed.insert(page, e);
                }
            }
            self.waiting.remove(&page);
        }
    }

    /// Le clavier est au livre s'il a le focus, ou si rien ne l'a.
    fn has_keys(ui: &egui::Ui, id: egui::Id) -> bool {
        ui.memory(|m| m.top_modal_layer().is_none() && m.focused().is_none_or(|f| f == id))
    }

    fn keys(&mut self, ui: &egui::Ui, id: egui::Id, scrolls: bool) {
        if ui.memory(|m| m.top_modal_layer().is_some()) || ui.ctx().text_edit_focused() {
            return;
        }
        let arrows = self.zoom <= 1.0 && Self::has_keys(ui, id);
        ui.memory_mut(|m| m.set_focus_lock_filter(id, EventFilter { horizontal_arrows: true, vertical_arrows: scrolls, ..Default::default() }));
        let (forward, back) = ui.input_mut(|i| {
            let mut hit = |key| i.consume_key(Modifiers::NONE, key);
            (hit(Key::PageDown) || arrows && hit(Key::ArrowRight), hit(Key::PageUp) || arrows && hit(Key::ArrowLeft))
        });
        if forward != back {
            self.turn(ui.ctx(), forward);
        }
    }

    /// Au-delà de 100 %, ou si la page dépasse, les flèches font défiler.
    fn scroll_keys(&self, ui: &egui::Ui, id: egui::Id, scrolls: bool) -> Vec2 {
        if !Self::has_keys(ui, id) || !(scrolls || self.zoom > 1.0) {
            return Vec2::ZERO;
        }
        ui.input_mut(|i| {
            let mut hit = |key| f32::from(u8::from(i.consume_key(Modifiers::NONE, key)));
            60.0 * vec2(hit(Key::ArrowLeft) - hit(Key::ArrowRight), hit(Key::ArrowUp) - hit(Key::ArrowDown))
        })
    }

    /// Demande les pages qui manquent, et oublie celles qui ne servent plus.
    fn ask(&mut self, ui: &egui::Ui, cell: Vec2, time: f64) {
        let s = self.plan.of(self.page);
        let mut wanted: Vec<usize> = self.plan.spread(s).into_iter().flatten().collect();
        // Agrandies, les pages pèsent lourd : seulement celles à l'écran.
        if self.zoom <= 1.0 {
            for near in [Some(s + 1).filter(|n| *n < self.plan.count()), s.checked_sub(1)].into_iter().flatten() {
                wanted.extend(self.plan.spread(near).into_iter().flatten());
            }
        }
        let mut kept = wanted.clone();
        if let Some(t) = &self.turn {
            kept.extend([t.low, t.low + 1].into_iter().flat_map(|s| self.plan.spread(s)).flatten());
        }
        self.drawn.retain(|p, _| kept.contains(p));
        self.waiting.retain(|p, _| kept.contains(p));

        let max = PAGE_PIXELS.min(ui.input(|i| i.max_texture_side) as f32);
        // Pendant un redimensionnement, les anciennes images sont étirées.
        let calm = time - self.width.1 >= 0.15;
        let mut missing = Vec::new();
        for p in wanted.into_iter().filter(|p| !self.failed.contains_key(p)) {
            let pixels = self.fit(p, cell) * ui.pixels_per_point();
            let pixels = pixels * (max / pixels.max_elem()).min(1.0);
            let size = (pixels.x.round().max(1.0) as u32, pixels.y.round().max(1.0) as u32);
            match self.drawn.get(&p) {
                Some(d) if d.size == size => {}
                Some(_) if !calm => ui.ctx().request_repaint_after(Duration::from_millis(160)),
                _ => missing.push((p, size)),
            }
        }
        self.book.want(missing);
    }

    /// Taille d'une page, entière dans sa boîte.
    fn fit(&self, page: usize, cell: Vec2) -> Vec2 {
        let s = self.sizes[page];
        s * (cell.x / s.x).min(cell.y / s.y)
    }

    /// Page collée au pli, à gauche ou à droite, centrée en hauteur.
    fn rect(&self, page: usize, right: bool, fold: egui::Pos2, cell: Vec2) -> Rect {
        let size = self.fit(page, cell);
        let left = if right { fold.x } else { fold.x - size.x };
        Rect::from_min_size(pos2(left, fold.y - size.y / 2.0), size)
    }

    /// Cadre des pages de l'ouverture affichée.
    fn opening(&self, center: egui::Pos2, cell: Vec2) -> Rect {
        let s = self.plan.of(self.page);
        let fold = center + vec2(self.shift(s, cell), 0.0);
        let [l, r] = self.plan.spread(s);
        let rects = [l.map(|p| self.rect(p, false, fold, cell)), r.map(|p| self.rect(p, true, fold, cell))];
        rects.into_iter().flatten().fold(Rect::NOTHING, Rect::union)
    }

    /// Décalage du pli : une page seule est centrée.
    fn shift(&self, s: usize, cell: Vec2) -> f32 {
        match self.plan.spread(s) {
            [None, Some(r)] => -self.fit(r, cell).x / 2.0,
            [Some(l), None] => self.fit(l, cell).x / 2.0,
            _ => 0.0,
        }
    }

    fn paint(&mut self, ui: &egui::Ui, content: Rect, cell: Vec2, time: f64) {
        let center = content.center();
        let Some(turn) = &self.turn else {
            let s = self.plan.of(self.page);
            let fold = pos2(center.x + self.shift(s, cell), center.y).round_to_pixels(ui.pixels_per_point());
            let [l, r] = self.plan.spread(s);
            self.flat(ui, [l, r], fold, cell, if l.is_some() && r.is_some() { 1.0 } else { 0.0 }, time);
            return;
        };
        let (a, b) = (turn.low, turn.low + 1);
        let e = egui::emath::easing::cubic_in_out(turn.at as f32);
        let fold = pos2(center.x + lerp(self.shift(a, cell)..=self.shift(b, cell), e), center.y);
        let ([left, front], [back, right]) = (self.plan.spread(a), self.plan.spread(b));
        let Some(front) = front else { return };
        let front_size = self.fit(front, cell);
        if self.plan.two {
            let both = |s| if matches!(self.plan.spread(s), [Some(_), Some(_)]) { 1.0 } else { 0.0 };
            let crease = lerp(both(a)..=both(b), e);
            self.flat(ui, [left, right], fold, cell, crease, time);
            let size = back.map_or(front_size, |p| lerp_size(front_size, self.fit(p, cell), e));
            let leaf = Leaf::new(fold, size, PI * e, BEND);
            // Ombre portée sur la page que celle-ci découvre ou recouvre.
            let end = leaf.end();
            let under = if e < 0.5 { right.map(|p| self.rect(p, true, fold, cell)) } else { left.map(|p| self.rect(p, false, fold, cell)) };
            if let Some(under) = under.filter(|r| (r.left()..r.right()).contains(&end)) {
                let reach = if e < 0.5 { (end + cell.x * 0.15).min(under.right()) } else { (end - cell.x * 0.15).max(under.left()) };
                gradient(ui.painter(), end, reach, under, 69.0 * (PI * e).sin());
            }
            leaf.paint(ui.painter(), self.skin(front), back.map(|p| self.skin(p)), crease);
        } else {
            self.flat(ui, [None, right], fold, cell, 0.0, time);
            let leaf = Leaf::new(fold, front_size, PI / 2.0 * e, 0.0);
            if let Some(under) = right.map(|p| self.rect(p, true, fold, cell)) {
                gradient(ui.painter(), leaf.end(), (leaf.end() + cell.x * 0.15).min(under.right()), under, 69.0 * (PI / 2.0 * e).sin());
            }
            leaf.paint(ui.painter(), self.skin(front), None, 0.0);
        }
    }

    /// Pages posées à plat, avec leur ombre et le pli (de 0 à 1).
    fn flat(&mut self, ui: &egui::Ui, pages: [Option<usize>; 2], fold: egui::Pos2, cell: Vec2, crease: f32, time: f64) {
        const SHADOW: Shadow = Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(140) };
        let rects = [false, true].map(|right| pages[usize::from(right)].map(|p| (p, right, self.rect(p, right, fold, cell))));
        for (_, _, rect) in rects.iter().flatten() {
            ui.painter().add(SHADOW.as_shape(*rect, 0));
        }
        for (page, right, rect) in rects.into_iter().flatten() {
            self.sheet(ui, page, rect, time);
            if crease > 0.0 {
                let side = if right { 1.0 } else { -1.0 };
                gradient(ui.painter(), fold.x, fold.x + side * rect.width() * FOLD, rect, 56.0 * crease);
                let line = Rect::from_x_y_ranges(if right { fold.x..=fold.x + 1.0 } else { fold.x - 1.0..=fold.x }, rect.y_range());
                ui.painter().rect_filled(line, 0, Color32::from_black_alpha((72.0 * crease) as u8));
            }
        }
    }

    fn sheet(&mut self, ui: &egui::Ui, page: usize, rect: Rect, time: f64) {
        let p = ui.painter();
        let (texture, color) = self.skin(page);
        if let Some(texture) = texture {
            p.image(texture, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), color);
            return;
        }
        p.rect_filled(rect, 0, color);
        let at = |dy: f32| rect.center() + vec2(0.0, dy);
        if let Some(cause) = self.failed.get(&page) {
            p.rect_stroke(rect, CornerRadius::ZERO, Stroke::new(1.0, theme::DANGER()), StrokeKind::Inside);
            icons::paint(p, Rect::from_center_size(at(-theme::GAP_PART), Vec2::splat(theme::GAP_PART)), &icons::WARNING, theme::DANGER());
            let title = t!(format!("Page {} illisible", page + 1), format!("Page {} cannot be read", page + 1));
            p.text(at(theme::GAP), Align2::CENTER_CENTER, title, theme::title_font(theme::SECTION), theme::TEXT());
            p.text(at(theme::GAP_PART), Align2::CENTER_CENTER, cause, FontId::proportional(theme::DETAIL), theme::TEXT_MUTED());
            return;
        }
        // Une page rapide à dessiner n'affiche jamais l'attente.
        let left = 0.2 - (time - *self.waiting.entry(page).or_insert(time));
        if left > 0.0 {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(left));
        } else {
            if !self.still {
                egui::Spinner::new().color(theme::PAPER_META()).paint_at(ui, Rect::from_center_size(at(-theme::GAP_INSET), Vec2::splat(theme::ICON_BIG)));
            }
            p.text(at(theme::GAP_INSET), Align2::CENTER_CENTER, format!("Page {}…", page + 1), FontId::proportional(theme::BODY), theme::PAPER_META());
        }
    }

    /// Image d'une page, ou à défaut couleur de son papier.
    fn skin(&self, page: usize) -> (Option<TextureId>, Color32) {
        match self.drawn.get(&page) {
            Some(d) => (Some(d.texture.id()), Color32::WHITE),
            None if self.failed.contains_key(&page) => (None, theme::SURFACE_HI()),
            None => (None, theme::DOC_PAPER()),
        }
    }
}

fn lerp_size(a: Vec2, b: Vec2, t: f32) -> Vec2 {
    vec2(lerp(a.x..=b.x, t), lerp(a.y..=b.y, t))
}

/// Dégradé noir horizontal, de `alpha` en `from` à rien en `to`, sur la hauteur de `page`.
fn gradient(p: &Painter, from: f32, to: f32, page: Rect, alpha: f32) {
    if alpha < 1.0 || from == to {
        return;
    }
    let mut mesh = Mesh::default();
    for (x, a) in [(from, alpha), (to, 0.0)] {
        for y in [page.top(), page.bottom()] {
            mesh.colored_vertex(pos2(x, y), Color32::from_black_alpha(a as u8));
        }
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    p.add(mesh);
}

/// Tranche de la page qui tourne : position, hauteur et angle à chaque limite de bande.
struct Leaf {
    middle: f32,
    height: f32,
    edges: Vec<(f32, f32, f32)>,
}

impl Leaf {
    /// `angle` : 0 à plat à droite, π à plat à gauche. Le bord extérieur traîne de `bend`.
    fn new(fold: egui::Pos2, size: Vec2, angle: f32, bend: f32) -> Leaf {
        let local = |u: f32| angle - bend * angle.sin() * u;
        let step = size.x / STRIPS as f32;
        let (mut x, mut z) = (fold.x, 0.0);
        let mut edges = vec![(x, 1.0, local(0.0))];
        for i in 0..STRIPS {
            let t = local((i as f32 + 0.5) / STRIPS as f32);
            x += step * t.cos();
            z += step * t.sin();
            edges.push((x, 1.0 + LIFT * z / size.x, local((i + 1) as f32 / STRIPS as f32)));
        }
        Leaf { middle: fold.y, height: size.y, edges }
    }

    /// Position du bord extérieur.
    fn end(&self) -> f32 {
        self.edges[STRIPS].0
    }

    /// `crease` : force de l'ombre du pli, comme sur les pages posées.
    fn paint(&self, p: &Painter, front: (Option<TextureId>, Color32), back: Option<(Option<TextureId>, Color32)>, crease: f32) {
        // Du pli vers le bord : les bandes les plus hautes couvrent les autres.
        for i in 0..STRIPS {
            let (near, far) = (self.edges[i], self.edges[i + 1]);
            let is_front = far.0 >= near.0;
            let Some((texture, color)) = (if is_front { Some(front) } else { back }) else { continue };
            let mut mesh = Mesh::with_texture(texture.unwrap_or_default());
            for (n, (x, scale, angle)) in [(i, near), (i + 1, far)] {
                let u = n as f32 / STRIPS as f32;
                let light = (1.0 - 0.22 * angle.sin().max(0.0)) * (1.0 - 0.22 * crease * (1.0 - u / FOLD).max(0.0));
                let shade = |c: u8| (f32::from(c) * light) as u8;
                let color = Color32::from_rgb(shade(color.r()), shade(color.g()), shade(color.b()));
                for row in 0..=ROWS {
                    let v = row as f32 / ROWS as f32;
                    let uv = if texture.is_some() { pos2(if is_front { u } else { 1.0 - u }, v) } else { WHITE_UV };
                    mesh.vertices.push(Vertex { pos: pos2(x, self.middle + (v - 0.5) * self.height * scale), uv, color });
                }
            }
            for row in 0..ROWS as u32 {
                let other = row + ROWS as u32 + 1;
                mesh.add_triangle(row, row + 1, other);
                mesh.add_triangle(row + 1, other, other + 1);
            }
            p.add(mesh);
        }
        // Les maillages ne sont pas lissés : le contour l'est.
        let side = |s: f32| self.edges.iter().map(move |(x, scale, _)| pos2(*x, self.middle + s * self.height * scale / 2.0));
        p.add(Shape::line(side(-1.0).chain(side(1.0).rev()).collect(), Stroke::new(1.0, Color32::from_black_alpha(90))));
    }
}

/// Le système demande de réduire les animations (lu une fois : ni winit ni egui ne le donnent).
pub(super) fn reduced_motion() -> bool {
    static REDUCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *REDUCED.get_or_init(system_reduces_motion)
}

#[cfg(windows)]
fn system_reduces_motion() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
    let mut on: i32 = 1;
    // SAFETY : cette demande écrit un BOOL à l'adresse donnée, valide pendant l'appel.
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    ok != 0 && on == 0
}

/// Sous Linux, réglage de KDE.
#[cfg(not(windows))]
fn system_reduces_motion() -> bool {
    let file = directories::BaseDirs::new().map(|d| d.config_dir().join("kdeglobals"));
    file.and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|text| animations_off(&text))
}

#[cfg(not(windows))]
fn animations_off(kdeglobals: &str) -> bool {
    kdeglobals.lines().filter_map(|l| l.trim().strip_prefix("AnimationDurationFactor=")).any(|v| v.trim().parse() == Ok(0.0_f32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn couverture_seule_puis_deux_par_deux() {
        let all = |pages, two| {
            let plan = Plan { pages, two };
            (0..plan.count()).map(|s| plan.spread(s)).collect::<Vec<_>>()
        };
        assert_eq!(all(1, true), [[None, Some(0)]]);
        assert_eq!(all(4, true), [[None, Some(0)], [Some(1), Some(2)], [Some(3), None]]);
        assert_eq!(all(5, true), [[None, Some(0)], [Some(1), Some(2)], [Some(3), Some(4)]]);
        assert_eq!(all(2, false), [[None, Some(0)], [None, Some(1)]]);
        for two in [true, false] {
            let plan = Plan { pages: 7, two };
            for page in 0..7 {
                assert!(plan.spread(plan.of(page)).contains(&Some(page)));
            }
            for s in 0..plan.count() {
                assert_eq!(plan.of(plan.first(s)), s);
            }
        }
    }

    #[test]
    fn mise_en_page_de_la_maquette() {
        let (two, page) = layout(vec2(992.0, 564.0), false, 1.0);
        assert!(two && (370.0..390.0).contains(&page.x), "{page}");
        assert!(!layout(vec2(651.0, 340.0), false, 1.0).0);
        assert_eq!(layout(vec2(651.0, 340.0), false, 1.0).1.x, SINGLE_MAX);
        assert!(layout(vec2(992.0, 564.0), false, 4.0).0, "le zoom ne change pas la mise en page");
        let (two, page) = layout(vec2(992.0, 564.0), true, 1.0);
        assert!(!two && page.y <= 564.0 - 2.0 * MARGIN && page.x <= 992.0 - 2.0 * MARGIN);
    }

    #[test]
    fn la_page_part_de_droite_et_arrive_a_gauche() {
        let fold = pos2(100.0, 50.0);
        let size = vec2(80.0, 100.0);
        assert!((Leaf::new(fold, size, 0.0, BEND).end() - 180.0).abs() < 0.01);
        assert!((Leaf::new(fold, size, PI, BEND).end() - 20.0).abs() < 0.01);
        assert!(Leaf::new(fold, size, PI / 2.0, BEND).edges.iter().all(|e| e.1 >= 1.0 && e.1 <= 1.0 + LIFT));
    }

    #[cfg(not(windows))]
    #[test]
    fn animations_coupees_dans_kde() {
        assert!(animations_off("[KDE]\nAnimationDurationFactor=0\n"));
        assert!(!animations_off("[KDE]\nAnimationDurationFactor=0.5\n") && !animations_off(""));
    }

    /// Tourner, revenir en route, appuyer vite, zoomer : la page suit, sans erreur de dessin.
    #[test]
    fn tourner_les_pages() {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/docs/50-pages.pdf");
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let book = Book::open(&ctx, &file);
        let sizes = loop {
            match book.event() {
                Ok(Some(Event::Opened(Ok(sizes)))) => break sizes,
                Ok(_) => std::thread::sleep(Duration::from_millis(1)),
                Err(()) => panic!("fil arrêté"),
            }
        };
        let mut view = View::new(book, sizes);
        view.still = false;
        let mut time = 0.0;
        let mut frame = |view: &mut View, step: f64, zoom: f32, key: Option<Key>| {
            time += step;
            let area = Rect::from_min_size(egui::Pos2::ZERO, vec2(992.0, 564.0));
            let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }).into_iter().collect();
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(area), time: Some(time), events, ..Default::default() }, |ui| view.show(ui, area, zoom));
            let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
            out.textures_delta.clear();
        };
        frame(&mut view, 1.0, 1.0, None);
        assert_eq!((view.label(false).as_str(), view.can_turn(false)), ("Page 1 / 50", false));
        frame(&mut view, 1.0, 1.0, Some(Key::ArrowRight));
        assert_eq!(view.label(false), "Pages 2-3 / 50", "le numéro n'attend pas");
        frame(&mut view, 0.2, 1.0, None);
        let at = view.turn.as_ref().unwrap().at;
        assert!((0.4..0.5).contains(&at), "{at}");
        // Demi-tour en route : sans saut.
        frame(&mut view, 0.0, 1.0, Some(Key::PageUp));
        assert_eq!(view.turn.as_ref().map(|t| (t.at, t.forward)), None.or(Some((at, false))));
        assert_eq!(view.page, 0);
        frame(&mut view, 0.3, 1.0, None);
        assert!(view.turn.is_none());
        // Touche maintenue : sans animation.
        frame(&mut view, 1.0, 1.0, Some(Key::PageDown));
        frame(&mut view, 0.05, 1.0, Some(Key::PageDown));
        assert!(view.turn.is_none());
        assert_eq!(view.label(true), "4-5 / 50");
        // Agrandi : la flèche fait défiler, Page bas tourne sans animation.
        frame(&mut view, 1.0, 2.0, None);
        frame(&mut view, 1.0, 2.0, Some(Key::ArrowRight));
        assert_eq!(view.page, 3);
        frame(&mut view, 1.0, 2.0, Some(Key::PageDown));
        assert!(view.page == 5 && view.turn.is_none());
        // Jusqu'au bout, avec les pages dessinées.
        for _ in 0..40 {
            frame(&mut view, 1.0, 1.0, Some(Key::PageDown));
        }
        assert_eq!((view.label(false).as_str(), view.can_turn(true)), ("Page 50 / 50", false));
        for _ in 0..200 {
            frame(&mut view, 0.02, 1.0, None);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(view.drawn.contains_key(&49) && view.failed.is_empty());
        assert!(view.drawn.len() <= 6, "{}", view.drawn.len());
    }
}
