//! Icônes de la maquette, dessinées au trait sur une grille de 16 × 16.

use eframe::egui::{self, Color32, CornerRadius, Painter, Rect, Response, Sense, Stroke, pos2, vec2};

use crate::theme;

pub enum Icon {
    /// Tracés ouverts ; pour fermer, le premier point est répété.
    Lines(&'static [&'static [(f32, f32)]]),
    /// Cadran : cercle et tracé intérieur.
    Dial(&'static [(f32, f32)]),
    DashedCircle,
    Lens,
    /// Tête et épaules : aucun compte.
    Person,
}

use Icon::{DashedCircle, Dial, Lens, Lines};

pub const PERSON: Icon = Icon::Person;

pub const CHECK: Icon = Lines(&[&[(3.0, 8.5), (6.2, 11.5), (13.0, 4.5)]]);
pub const PENCIL: Icon = Lines(&[&[(10.5, 2.5), (13.5, 5.5), (6.0, 13.0), (2.0, 14.0), (3.0, 10.0), (10.5, 2.5)]]);
pub const HEADING: Icon = Lines(&[&[(3.5, 2.5), (3.5, 13.5)], &[(12.5, 2.5), (12.5, 13.5)], &[(3.5, 8.0), (12.5, 8.0)]]);
pub const BOLD: Icon = Lines(&[&[
    (4.5, 8.0),
    (4.5, 2.5),
    (9.0, 2.5),
    (11.0, 3.6),
    (11.3, 5.4),
    (10.6, 7.2),
    (9.0, 8.0),
    (4.5, 8.0),
    (4.5, 13.5),
    (9.6, 13.5),
    (11.8, 12.3),
    (12.2, 10.6),
    (11.5, 8.9),
    (9.6, 8.0),
]]);
pub const LIST: Icon = Lines(&[
    &[(2.5, 4.0), (3.3, 4.0)],
    &[(6.0, 4.0), (14.0, 4.0)],
    &[(2.5, 8.0), (3.3, 8.0)],
    &[(6.0, 8.0), (14.0, 8.0)],
    &[(2.5, 12.0), (3.3, 12.0)],
    &[(6.0, 12.0), (14.0, 12.0)],
]);
pub const CHECKBOX: Icon = Lines(&[&[(2.5, 2.5), (13.5, 2.5), (13.5, 13.5), (2.5, 13.5), (2.5, 2.5)], &[(5.0, 8.2), (7.2, 10.4), (11.0, 5.8)]]);
pub const LINK: Icon = Lines(&[
    &[(7.0, 4.8), (9.2, 2.6), (11.4, 2.2), (13.4, 3.6), (13.8, 5.8), (12.8, 7.4), (10.9, 9.3)],
    &[(9.0, 11.2), (6.8, 13.4), (4.6, 13.8), (2.6, 12.4), (2.2, 10.2), (3.2, 8.6), (5.1, 6.7)],
    &[(6.0, 10.0), (10.0, 6.0)],
]);
pub const UNDO: Icon = Lines(&[&[(5.5, 2.5), (2.5, 5.5), (5.5, 8.5)], &[(2.5, 5.5), (9.5, 5.5), (12.3, 6.6), (13.5, 9.2), (12.3, 11.9), (9.5, 13.0), (6.0, 13.0)]]);
pub const REDO: Icon = Lines(&[&[(10.5, 2.5), (13.5, 5.5), (10.5, 8.5)], &[(13.5, 5.5), (6.5, 5.5), (3.7, 6.6), (2.5, 9.2), (3.7, 11.9), (6.5, 13.0), (10.0, 13.0)]]);
pub const CALENDAR: Icon =
    Lines(&[&[(2.5, 3.5), (13.5, 3.5), (13.5, 13.5), (2.5, 13.5), (2.5, 3.5)], &[(2.5, 7.0), (13.5, 7.0)], &[(5.5, 1.5), (5.5, 5.0)], &[(10.5, 1.5), (10.5, 5.0)]]);
pub const UP: Icon = Lines(&[&[(8.0, 11.0), (8.0, 3.0)], &[(4.5, 6.0), (8.0, 2.5), (11.5, 6.0)], &[(3.0, 14.0), (13.0, 14.0)]]);
pub const DOWN: Icon = Lines(&[&[(8.0, 2.0), (8.0, 10.0)], &[(4.5, 7.0), (8.0, 10.5), (11.5, 7.0)], &[(3.0, 14.0), (13.0, 14.0)]]);
/// Projet sur GitHub.
pub const GITHUB: Icon = Lines(&[
    &[
        (6.0, 14.5),
        (6.0, 11.8),
        (3.7, 10.9),
        (2.3, 8.4),
        (2.9, 5.7),
        (2.8, 2.8),
        (5.4, 4.0),
        (8.0, 3.7),
        (10.6, 4.0),
        (13.2, 2.8),
        (13.1, 5.7),
        (13.7, 8.4),
        (12.3, 10.9),
        (10.0, 11.8),
        (10.0, 14.5),
    ],
    &[(6.0, 13.4), (4.2, 13.2), (2.6, 11.8)],
]);
/// Projet sur un autre serveur.
pub const SERVER: Icon = Lines(&[
    &[(2.5, 2.5), (13.5, 2.5), (13.5, 7.0), (2.5, 7.0), (2.5, 2.5)],
    &[(2.5, 9.0), (13.5, 9.0), (13.5, 13.5), (2.5, 13.5), (2.5, 9.0)],
    &[(5.0, 4.75), (5.9, 4.75)],
    &[(5.0, 11.25), (5.9, 11.25)],
]);
pub const NO_GIT: Icon = DashedCircle;
pub const WARNING: Icon = Lines(&[&[(8.0, 2.0), (14.5, 13.5), (1.5, 13.5), (8.0, 2.0)], &[(8.0, 6.5), (8.0, 9.7)], &[(8.0, 11.2), (8.0, 12.0)]]);
pub const CLOUD: Icon = Lines(&[
    &[
        (4.5, 12.5),
        (2.6, 11.9),
        (1.5, 9.9),
        (2.2, 7.8),
        (4.2, 6.5),
        (5.0, 4.4),
        (7.2, 3.2),
        (9.8, 3.5),
        (11.5, 5.0),
        (12.0, 6.0),
        (14.0, 7.0),
        (14.9, 9.2),
        (14.0, 11.4),
        (11.7, 12.5),
        (4.5, 12.5),
    ],
    &[(8.0, 7.6), (8.0, 8.4)],
    &[(8.0, 10.0), (8.0, 10.8)],
]);
pub const CLOCK: Icon = Dial(&[(8.0, 4.5), (8.0, 8.0), (10.5, 9.5)]);
pub const CUBE: Icon =
    Lines(&[&[(8.0, 1.5), (13.5, 4.5), (13.5, 11.5), (8.0, 14.5), (2.5, 11.5), (2.5, 4.5), (8.0, 1.5)], &[(2.5, 4.5), (8.0, 7.5), (13.5, 4.5)], &[(8.0, 7.5), (8.0, 14.5)]]);
pub const DISK: Icon = Lines(&[&[(2.0, 9.5), (14.0, 9.5), (14.0, 13.5), (2.0, 13.5), (2.0, 9.5), (4.0, 2.5), (12.0, 2.5), (14.0, 9.5)], &[(11.0, 11.5), (11.8, 11.5)]]);
pub const FOLDER: Icon = Lines(&[&[(2.0, 4.5), (2.0, 13.0), (14.0, 13.0), (14.0, 5.5), (8.0, 5.5), (6.5, 3.5), (2.0, 3.5), (2.0, 4.5)]]);
pub const BACK: Icon = Lines(&[&[(9.5, 3.0), (4.5, 8.0), (9.5, 13.0)]]);
pub const NEXT: Icon = Lines(&[&[(6.5, 3.0), (11.5, 8.0), (6.5, 13.0)]]);
pub const DOCUMENT: Icon = Lines(&[&[(3.5, 1.5), (9.5, 1.5), (12.5, 4.5), (12.5, 14.5), (3.5, 14.5), (3.5, 1.5)], &[(9.5, 1.5), (9.5, 4.5), (12.5, 4.5)]]);
pub const FIT: Icon = Lines(&[
    &[(2.0, 5.5), (2.0, 2.0), (5.5, 2.0)],
    &[(10.5, 2.0), (14.0, 2.0), (14.0, 5.5)],
    &[(14.0, 10.5), (14.0, 14.0), (10.5, 14.0)],
    &[(5.5, 14.0), (2.0, 14.0), (2.0, 10.5)],
]);
pub const SHRINK: Icon = Lines(&[
    &[(5.5, 2.0), (5.5, 5.5), (2.0, 5.5)],
    &[(10.5, 2.0), (10.5, 5.5), (14.0, 5.5)],
    &[(14.0, 10.5), (10.5, 10.5), (10.5, 14.0)],
    &[(5.5, 14.0), (5.5, 10.5), (2.0, 10.5)],
]);
pub const ELSEWHERE: Icon = Lines(&[&[(7.0, 3.0), (2.5, 3.0), (2.5, 13.5), (13.0, 13.5), (13.0, 9.0)], &[(9.5, 2.0), (14.0, 2.0), (14.0, 6.5)], &[(14.0, 2.0), (7.5, 8.5)]]);
pub const MINUS: Icon = Lines(&[&[(3.5, 8.0), (12.5, 8.0)]]);
pub const PLUS: Icon = Lines(&[&[(3.5, 8.0), (12.5, 8.0)], &[(8.0, 3.5), (8.0, 12.5)]]);
pub const GET: Icon = Lines(&[&[(8.0, 1.5), (8.0, 10.0)], &[(4.5, 6.5), (8.0, 10.0), (11.5, 6.5)], &[(2.0, 10.0), (2.0, 14.5), (14.0, 14.5), (14.0, 10.0)]]);
pub const SEND: Icon = Lines(&[&[(8.0, 10.0), (8.0, 1.5)], &[(4.5, 5.0), (8.0, 1.5), (11.5, 5.0)], &[(2.0, 10.0), (2.0, 14.5), (14.0, 14.5), (14.0, 10.0)]]);
pub const TRASH: Icon = Lines(&[&[(2.5, 4.5), (13.5, 4.5)], &[(6.0, 4.5), (6.0, 2.5), (10.0, 2.5), (10.0, 4.5)], &[(4.0, 4.5), (4.6, 13.5), (11.4, 13.5), (12.0, 4.5)]]);
pub const CLOSE: Icon = Lines(&[&[(4.0, 4.0), (12.0, 12.0)], &[(12.0, 4.0), (4.0, 12.0)]]);
pub const COPY: Icon = Lines(&[&[(5.5, 5.5), (13.5, 5.5), (13.5, 13.5), (5.5, 13.5), (5.5, 5.5)], &[(3.5, 10.5), (2.5, 10.5), (2.5, 2.5), (10.5, 2.5), (10.5, 3.5)]]);
pub const REFRESH: Icon = Lines(&[
    &[(13.0, 5.5), (10.9, 3.4), (8.0, 2.5), (4.8, 3.6), (2.8, 6.3), (2.6, 9.4), (4.4, 12.2), (7.4, 13.5), (10.6, 12.9), (12.9, 10.8)],
    &[(13.3, 2.0), (13.3, 5.8), (9.5, 5.8)],
]);
pub const PIN: Icon = Lines(&[&[(5.0, 2.0), (11.0, 2.0), (10.0, 7.0), (12.0, 9.0), (4.0, 9.0), (6.0, 7.0), (5.0, 2.0)], &[(8.0, 9.0), (8.0, 14.0)]]);
pub const EYE_OFF: Icon = Lines(&[
    &[(1.5, 8.0), (3.5, 5.5), (5.7, 4.0), (8.0, 3.5), (10.3, 4.0), (12.5, 5.5), (14.5, 8.0), (12.5, 10.5), (10.3, 12.0), (8.0, 12.5), (5.7, 12.0), (3.5, 10.5), (1.5, 8.0)],
    &[(2.5, 13.5), (13.5, 2.5)],
]);
pub const GRID: Icon = Lines(&[
    &[(2.5, 2.5), (6.5, 2.5), (6.5, 6.5), (2.5, 6.5), (2.5, 2.5)],
    &[(9.5, 2.5), (13.5, 2.5), (13.5, 6.5), (9.5, 6.5), (9.5, 2.5)],
    &[(2.5, 9.5), (6.5, 9.5), (6.5, 13.5), (2.5, 13.5), (2.5, 9.5)],
    &[(9.5, 9.5), (13.5, 9.5), (13.5, 13.5), (9.5, 13.5), (9.5, 9.5)],
]);
/// Curseurs : la configuration.
pub const SLIDERS: Icon = Lines(&[
    &[(2.0, 5.0), (8.5, 5.0)],
    &[(11.5, 5.0), (14.0, 5.0)],
    &[(8.5, 3.0), (11.5, 3.0), (11.5, 7.0), (8.5, 7.0), (8.5, 3.0)],
    &[(2.0, 11.0), (4.5, 11.0)],
    &[(7.5, 11.0), (14.0, 11.0)],
    &[(4.5, 9.0), (7.5, 9.0), (7.5, 13.0), (4.5, 13.0), (4.5, 9.0)],
]);
pub const BRANCH: Icon = Lines(&[
    &[(4.5, 5.0), (4.5, 11.0)],
    &[(3.0, 2.0), (6.0, 2.0), (6.0, 5.0), (3.0, 5.0), (3.0, 2.0)],
    &[(3.0, 11.0), (6.0, 11.0), (6.0, 14.0), (3.0, 14.0), (3.0, 11.0)],
    &[(10.0, 4.0), (13.0, 4.0), (13.0, 7.0), (10.0, 7.0), (10.0, 4.0)],
    &[(11.5, 7.0), (11.0, 8.6), (9.5, 9.4), (4.5, 9.8)],
]);
/// Marque-page : un asset réservé.
pub const BOOKMARK: Icon = Lines(&[&[(4.0, 2.0), (12.0, 2.0), (12.0, 14.0), (8.0, 10.5), (4.0, 14.0), (4.0, 2.0)]]);
pub const UNFOLD: Icon = Lines(&[&[(3.5, 6.0), (8.0, 10.5), (12.5, 6.0)]]);
/// Trois petits points : le menu.
pub const MORE: Icon = Lines(&[&[(3.0, 7.4), (3.0, 8.6)], &[(8.0, 7.4), (8.0, 8.6)], &[(13.0, 7.4), (13.0, 8.6)]]);
/// Maison : l'accueil.
pub const HOME: Icon = Lines(&[&[(2.0, 7.5), (8.0, 2.0), (14.0, 7.5)], &[(3.5, 6.2), (3.5, 14.0), (6.5, 14.0), (6.5, 9.5), (9.5, 9.5), (9.5, 14.0), (12.5, 14.0), (12.5, 6.2)]]);
pub const SEARCH: Icon = Lens;
pub const PLAY: Icon = Lines(&[&[(5.0, 3.0), (13.0, 8.0), (5.0, 13.0), (5.0, 3.0)]]);

pub fn paint(p: &Painter, rect: Rect, icon: &Icon, color: Color32) {
    let k = rect.width() / 16.0;
    let stroke = Stroke::new(1.5 * k.max(0.75), color);
    let at = |&(x, y): &(f32, f32)| rect.min + vec2(x, y) * k;
    let line = |points: &[(f32, f32)]| {
        p.line(points.iter().map(at).collect(), stroke);
    };
    match icon {
        Lines(lines) => lines.iter().for_each(|l| line(l)),
        Dial(hands) => {
            p.circle_stroke(at(&(8.0, 8.0)), 6.0 * k, stroke);
            line(hands);
        }
        Lens => {
            p.circle_stroke(at(&(7.0, 7.0)), 4.5 * k, stroke);
            line(&[(10.3, 10.3), (14.0, 14.0)]);
        }
        Icon::Person => {
            p.circle_stroke(at(&(8.0, 5.5)), 3.0 * k, stroke);
            line(&[(2.5, 14.0), (3.2, 11.8), (5.2, 10.5), (8.0, 10.2), (10.8, 10.5), (12.8, 11.8), (13.5, 14.0)]);
        }
        DashedCircle => {
            const N: u8 = 8;
            for i in 0..N {
                let point = |t: f32| {
                    let d = egui::Vec2::angled((f32::from(i) + t) * std::f32::consts::TAU / f32::from(N));
                    pos2(8.0 + 6.0 * d.x, 8.0 + 6.0 * d.y).into()
                };
                line(&[point(0.0), point(0.25), point(0.5)]);
            }
        }
    }
}

/// Icône décorative, placée dans le texte.
pub fn show(ui: &mut egui::Ui, icon: &Icon, size: f32, color: Color32) {
    // Centrée sur la première ligne du texte qui suit.
    let (rect, _) = ui.allocate_exact_size(vec2(size, size.max(ui.text_style_height(&egui::TextStyle::Body))), Sense::hover());
    paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(size, size)), icon, color);
}

/// Bouton à icône seule : bulle et nom accessible identiques.
pub fn button(ui: &egui::Ui, rect: Rect, icon: &Icon, label: &str, fill: Color32) -> Response {
    icon_button(ui, ui.interact(rect, ui.scope_id().with(label), Sense::click()), icon, label, fill, true)
}

/// Le même, de la hauteur d'une ligne, placé à la suite.
pub fn small_button(ui: &mut egui::Ui, icon: &Icon, label: &str, enabled: bool) -> Response {
    let (_, resp) = ui.allocate_exact_size(egui::Vec2::splat(theme::ROW), if enabled { Sense::click() } else { Sense::hover() });
    icon_button(ui, resp, icon, label, Color32::TRANSPARENT, enabled)
}

fn icon_button(ui: &egui::Ui, resp: Response, icon: &Icon, label: &str, fill: Color32, enabled: bool) -> Response {
    let rect = resp.rect;
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let (fill, ink) = if !enabled {
        (fill, theme::TEXT_DISABLED())
    } else if resp.is_pointer_button_down_on() {
        (theme::blend(theme::SURFACE_HI(), theme::TEXT(), 0.10), theme::TEXT())
    } else if resp.hovered() {
        (theme::blend(theme::SURFACE_HI(), theme::TEXT(), 0.06), theme::TEXT())
    } else {
        (fill, if fill == Color32::TRANSPARENT { theme::TEXT_MUTED() } else { theme::TEXT() })
    };
    ui.painter().rect_filled(rect, CornerRadius::same(theme::RADIUS), fill);
    paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), icon, ink);
    theme::focus_ring(ui.painter(), &resp, rect, theme::RADIUS);
    let resp = resp.on_hover_text(label);
    if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}
