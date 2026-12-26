//! Panneau « Dernières versions » de la page d'un projet, avec les nouveautés du serveur.

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Shape, Stroke, pos2, vec2};
use hub_core::vcs::{Overview, Place, Version};

use super::ago;
use super::project::since;
use crate::icons::{self, Icon};
use crate::theme;

const SHOWN: usize = 4;
const ROW: f32 = theme::ROW;
/// Rayon du rond de l'auteur.
const BADGE: f32 = theme::ICON_BIG / 2.0;
/// Place du graphe, à gauche des lignes.
const GRAPH: f32 = theme::GAP_VOID;
/// Colonnes du graphe : les versions d'ici, celles du serveur.
const HERE: f32 = theme::GAP_INSET;
const SERVER: f32 = theme::GAP_PART;

/// `state` : `None` tant que le dépôt n'est pas lu, `Some(None)` sans Git.
/// Rend la version à voir en grand, vide pour les changements en cours.
pub(super) fn show(ui: &mut egui::Ui, state: Option<Option<&Overview>>) -> Option<String> {
    let mut chosen = None;
    let frame = egui::Frame::new().fill(theme::SURFACE()).stroke(Stroke::new(1.0, theme::BORDER())).corner_radius(theme::RADIUS_BLOCK).inner_margin(theme::GAP_BLOCK);
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = theme::GAP;
        ui.horizontal(|ui| {
            ui.set_min_height(theme::ROW);
            icons::show(ui, &icons::CLOCK, theme::ICON_BIG, theme::ACCENT());
            ui.label(RichText::new(t!("Dernières versions", "Latest versions")).font(theme::title_font(theme::SECTION)));
            if let Some(Some(o)) = state {
                counter(ui, &icons::DOWN, o.incoming, theme::ACCENT(), &to_get(o.incoming));
                counter(ui, &icons::UP, o.unsent, theme::TEXT(), &to_send(o.unsent));
                if !o.versions.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::small_button(ui, &icons::FIT, t!("Voir les versions en grand", "Show versions in full"), true).clicked() {
                            chosen = Some(if o.changed > 0 { String::new() } else { o.versions[0].id.clone() });
                        }
                    });
                }
            }
        });
        match state {
            None => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(theme::ICON));
                    ui.label(RichText::new(t!("Lecture des versions…", "Reading versions…")).color(theme::TEXT_MUTED()));
                });
            }
            Some(None) => nothing(ui, t!("Sans Git", "No Git")),
            Some(Some(o)) if o.versions.is_empty() && o.changed == 0 => nothing(ui, t!("Aucune version", "No version")),
            Some(Some(o)) => {
                if let Some(id) = list(ui, o) {
                    chosen = Some(id);
                }
            }
        }
    });
    chosen
}

fn nothing(ui: &mut egui::Ui, title: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(theme::GAP_BLOCK);
        ui.label(RichText::new(title).font(theme::title_font(theme::BODY)).color(theme::TEXT_MUTED()));
        ui.add_space(theme::GAP_BLOCK);
    });
}

pub(super) fn to_get(n: usize) -> String {
    match n {
        0 => t!("Rien à récupérer", "Nothing to get").to_owned(),
        1 => t!("1 version à récupérer", "1 version to get").to_owned(),
        n => t!(format!("{n} versions à récupérer"), format!("{n} versions to get")),
    }
}

pub(super) fn to_send(n: usize) -> String {
    match n {
        0 => t!("Rien à envoyer", "Nothing to send").to_owned(),
        1 => t!("1 version à envoyer", "1 version to send").to_owned(),
        n => t!(format!("{n} versions à envoyer"), format!("{n} versions to send")),
    }
}

fn counter(ui: &mut egui::Ui, icon: &Icon, n: usize, color: Color32, tip: &str) {
    if n == 0 {
        return;
    }
    let text = ui.painter().layout_no_wrap(n.to_string(), egui::FontId::proportional(theme::DETAIL), color);
    let (rect, resp) = ui.allocate_exact_size(vec2(theme::ICON + theme::GAP_ICON + text.size().x, theme::GAP_BLOCK), Sense::hover());
    icons::paint(ui.painter(), Rect::from_center_size(rect.left_center() + vec2(theme::ICON / 2.0, 0.0), egui::Vec2::splat(theme::ICON)), icon, color);
    ui.painter().galley(pos2(rect.left() + theme::ICON + theme::GAP_ICON, rect.center().y - text.size().y / 2.0), text, color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, tip));
    resp.on_hover_text(tip);
}

fn list(ui: &mut egui::Ui, o: &Overview) -> Option<String> {
    let mut chosen = None;
    // Sans version, rien à voir en grand.
    let open = !o.versions.is_empty();
    ui.spacing_mut().item_spacing.y = 0.0;
    let shown = &o.versions[..o.versions.len().min(SHOWN)];
    let mut dots = Vec::new();
    let names = names_width(ui.painter(), shown.iter().map(|v| v.author.as_str()), ui.available_width());
    if o.changed > 0 {
        let text = match o.changed {
            1 => t!("Changements en cours (1 fichier)", "Changes in progress (1 file)").to_owned(),
            n => t!(format!("Changements en cours ({n} fichiers)"), format!("Changes in progress ({n} files)")),
        };
        let (dot, clicked) = row(ui, None, &text, open, names);
        dots.push((dot, None));
        if clicked {
            chosen = Some(String::new());
        }
    }
    // La copie de travail est sur la première version d'ici ; le serveur, sur sa première version connue.
    let here = o.versions.iter().position(|v| v.place != Place::Server);
    let server = if o.remote && o.compared { o.versions.iter().position(|v| v.place != Place::Local) } else { None };
    for (i, v) in shown.iter().enumerate() {
        let tags = [(here == Some(i), &icons::CHECK, t!("Copie de travail (ici)", "Working copy (here)")), (server == Some(i), &icons::CLOUD, t!("Serveur", "Server"))];
        let (dot, clicked) = row(ui, Some((v, &tags)), &v.message, open, names);
        dots.push((dot, Some(v.place)));
        if clicked {
            chosen = Some(v.id.clone());
        }
    }
    graph(ui.painter(), &dots);
    chosen
}

/// Image GitHub de l'auteur dans un rond ; sinon son initiale.
pub(super) fn author_badge(p: &egui::Painter, center: Pos2, radius: f32, author: &str, email: &str) {
    if let Some(face) = super::faces::face(p.ctx(), email) {
        let rect = Rect::from_center_size(center, egui::Vec2::splat(2.0 * radius));
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        p.add(egui::epaint::RectShape::filled(rect, egui::CornerRadius::same(radius.round() as u8), Color32::WHITE).with_texture(face.id(), whole));
        p.circle_stroke(center, radius, Stroke::new(1.0, theme::CONTROL_BORDER()));
        return;
    }
    let initial: String = author.chars().next().into_iter().flat_map(char::to_uppercase).collect();
    // Toujours la même couleur pour la même personne ; le gris est trop proche du fond.
    let sum = author.to_lowercase().bytes().fold(0x811c_9dc5_u32, |a, b| (a ^ u32::from(b)).wrapping_mul(0x0100_0193)) >> 8;
    let color = theme::blend(theme::POSTITS[sum as usize % (theme::POSTITS.len() - 1)], theme::TEXT(), 0.15);
    p.circle(center, radius, color, Stroke::new(1.0, theme::CONTROL_BORDER()));
    let size = if radius > theme::ICON { theme::SECTION } else { theme::DETAIL };
    p.text(center, egui::Align2::CENTER_CENTER, initial, theme::title_font(size), theme::TEXT());
}

/// Largeur commune des noms d'une liste, pour aligner les messages.
pub(super) fn names_width<'a>(p: &egui::Painter, names: impl Iterator<Item = &'a str>, room: f32) -> f32 {
    let width = |n: &str| p.layout_no_wrap(n.trim().to_owned(), theme::title_font(theme::BODY), theme::TEXT()).size().x;
    names.map(width).fold(0.0, f32::max).min(room * (1.0 - theme::GOLDEN))
}

/// Nom de l'auteur, en gras dans sa colonne. Rend la place prise, écart compris.
pub(super) fn author_name(p: &egui::Painter, left: Pos2, width: f32, author: &str, ink: Color32) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(author.to_owned(), theme::title_font(theme::BODY), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.0));
    let text = p.layout_job(job);
    p.galley(left - vec2(0.0, text.size().y / 2.0), text, ink);
    width + theme::GAP_INSET
}

/// Auteur et date d'une version, en tête de son détail.
pub(super) fn signed(ui: &mut egui::Ui, v: &Version) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP;
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(theme::ROW), Sense::hover());
        author_badge(ui.painter(), rect.center(), theme::ROW / 2.0, v.author.trim(), &v.email);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add(egui::Label::new(RichText::new(v.author.trim()).font(theme::title_font(theme::BODY))).truncate());
            ui.label(RichText::new(ago(since(v.date))).size(theme::DETAIL).color(theme::TEXT_MUTED()));
        });
    });
}

/// Où se trouve une version, si ce n'est pas des deux côtés.
pub(super) fn place(place: Place) -> Option<(&'static Icon, Color32, &'static str)> {
    match place {
        Place::Server => Some((&icons::DOWN, theme::ACCENT(), t!("Pas encore récupérée", "Not received yet"))),
        Place::Local => Some((&icons::UP, theme::TEXT(), t!("Pas encore envoyée", "Not sent yet"))),
        Place::Both => None,
    }
}

/// Étiquette réduite à son icône : présente ou non, icône, bulle.
type Tag = (bool, &'static Icon, &'static str);

/// Une ligne ; rend le bord gauche de son milieu, et vrai au clic.
fn row(ui: &mut egui::Ui, version: Option<(&Version, &[Tag])>, text: &str, open: bool, names: f32) -> (Pos2, bool) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), if open { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    if open && resp.hovered() {
        p.rect_filled(rect.with_min_x(rect.left() + GRAPH - theme::GAP_ICON), theme::RADIUS, theme::SURFACE_HI());
    }
    theme::focus_ring(p, &resp, rect, theme::RADIUS);
    let y = rect.center().y;
    let mut x = rect.left() + GRAPH;
    let mut right = rect.right() - theme::GAP;
    let mut tip = text.to_owned();
    if let Some((v, tags)) = version {
        let author = v.author.trim();
        let date = ago(since(v.date));
        author_badge(p, pos2(x + BADGE, y), BADGE, author, &v.email);
        x += 2.0 * BADGE + theme::GAP;
        x += author_name(p, pos2(x, y), names, author, theme::TEXT());
        let drawn = p.text(pos2(right, y), egui::Align2::RIGHT_CENTER, &date, egui::FontId::proportional(theme::DETAIL), theme::TEXT_MUTED());
        right = drawn.left() - theme::GAP;
        tip = format!("{text}\n{author} · {date}");
        if let Some((icon, color, words)) = place(v.place) {
            icons::paint(p, Rect::from_center_size(pos2(right - theme::ICON / 2.0, y), egui::Vec2::splat(theme::ICON)), icon, color);
            right -= theme::ICON + theme::GAP;
            tip += &format!("\n{words}");
        }
        for (_, icon, words) in tags.iter().filter(|t| t.0) {
            let frame = Rect::from_min_size(pos2(x, y - BADGE), egui::Vec2::splat(theme::ICON_BIG));
            p.rect_stroke(frame, theme::GAP_ICON, Stroke::new(1.0, theme::CONTROL_BORDER()), egui::StrokeKind::Inside);
            icons::paint(p, Rect::from_center_size(frame.center(), egui::Vec2::splat(theme::ICON)), icon, theme::TEXT());
            x = frame.right() + theme::GAP_ICON;
            tip += &format!("\n{words}");
        }
    } else {
        icons::paint(p, Rect::from_center_size(pos2(x + BADGE, y), egui::Vec2::splat(theme::ICON)), &icons::PENCIL, theme::TEXT_MUTED());
        x += 2.0 * BADGE + theme::GAP;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), egui::FontId::proportional(theme::BODY), theme::TEXT());
    job.wrap = egui::text::TextWrapping::truncate_at_width((right - x).max(0.0));
    let galley = p.layout_job(job);
    p.galley(pos2(x, y - galley.size().y / 2.0), galley, theme::TEXT());
    resp.widget_info(|| egui::WidgetInfo::labeled(if open { egui::Role::Button } else { egui::Role::Label }, true, &tip));
    let mut resp = resp.on_hover_text(tip);
    if open {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    (pos2(rect.left(), y), resp.clicked())
}

/// `None` : changements en cours. Les versions du serveur rejoignent en pointillé la première partagée.
fn graph(p: &egui::Painter, dots: &[(Pos2, Option<Place>)]) {
    let here = Stroke::new(1.5, theme::TEXT_MUTED());
    let server = Stroke::new(1.5, theme::ACCENT());
    let at = |(pos, place): &(Pos2, Option<Place>)| *pos + vec2(if *place == Some(Place::Server) { SERVER } else { HERE }, 0.0);
    let is_server = |d: &&(Pos2, Option<Place>)| d.1 == Some(Place::Server);
    let mine: Vec<Pos2> = dots.iter().filter(|d| !is_server(d)).map(at).collect();
    if let (Some(a), Some(b)) = (mine.first(), mine.last()) {
        p.line_segment([*a, *b], here);
    }
    let theirs: Vec<Pos2> = dots.iter().filter(is_server).map(at).collect();
    if let (Some(a), Some(b)) = (theirs.first(), theirs.last()) {
        p.extend(Shape::dashed_line(&[*a, *b], server, 6.0, 3.0));
        match dots.iter().find(|d| d.1 == Some(Place::Both)).map(at) {
            Some(join) => {
                // Descend dans sa colonne, puis rejoint l'autre sur la hauteur d'une ligne.
                let turn = pos2(b.x, join.y - ROW);
                let curve = egui::epaint::CubicBezierShape::from_points_stroke(
                    [turn, turn + vec2(0.0, ROW * 0.6), pos2(join.x + ROW * 0.6, join.y), join],
                    false,
                    Color32::TRANSPARENT,
                    Stroke::NONE,
                );
                let mut path = vec![*b];
                path.extend(curve.flatten(Some(0.2)));
                p.extend(Shape::dashed_line(&path, server, 6.0, 3.0));
            }
            // La version partagée est plus bas que la liste.
            None => p.extend(Shape::dashed_line(&[*b, pos2(b.x, dots[dots.len() - 1].0.y + ROW / 2.0)], server, 6.0, 3.0)),
        }
    }
    for d in dots {
        let c = at(d);
        match d.1 {
            None => p.circle(c, 5.0, theme::SURFACE(), Stroke::new(1.0, theme::TEXT())),
            Some(place) => p.circle(c, 4.5, if place == Place::Server { theme::ACCENT() } else { theme::TEXT_MUTED() }, Stroke::new(1.0, theme::SURFACE())),
        };
    }
}
