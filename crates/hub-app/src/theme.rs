//! Couleurs, polices et styles (valeurs de `design/tokens.rs`).
#![allow(non_snake_case)] // mêmes noms que dans WorkTable, repris par `matiere.rs` et `titlebar.rs`

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Rect, Stroke, StrokeKind, TextStyle};

const fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

macro_rules! colors {
    ($($name:ident = $value:literal;)*) => { $(pub const fn $name() -> Color32 { rgb($value) })* };
}

colors! {
    BG = 0x0E0E0E;
    SURFACE = 0x161616;
    SURFACE_HI = 0x1F1F1F;
    BORDER = 0x2A2A2A;
    TEXT = 0xEDEDED;
    TEXT_MUTED = 0xB0B0B0;
    TEXT_FAINT = 0x9C9C9C;
    LINK = 0x4C9AFF;
    ACCENT = 0xC9B27C;
    DANGER = 0xF08278;
    CONTROL_BORDER = 0x787878;
    TEXT_DISABLED = 0x666666;
    DOC_PAPER = 0xF4F4F1;
    PAPER_META = 0x555555;
}

/// Espace à gauche pour que la barre flottante ne recouvre jamais le contenu.
pub const CONTENT_LEFT_INSET: i8 = 104;
pub const CONTENT_LEFT_NARROW: i8 = 88;

/// Sous cette largeur de fenêtre, les marges se réduisent.
pub const NARROW_W: f32 = 900.0;

/// Taille du texte courant.
pub const BODY: f32 = 14.0;

const TITLE_FONT: &str = "titres";
const TEXT_FONT: &str = "documents";

pub fn title_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(TITLE_FONT.into()))
}

/// Texte des documents.
pub fn text_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(TEXT_FONT.into()))
}

/// Voile clair, de la couleur du texte.
pub fn overlay(alpha: u8) -> Color32 {
    let t = TEXT();
    Color32::from_rgba_unmultiplied(t.r(), t.g(), t.b(), alpha)
}

pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Anneau de focus clavier d'un élément peint à la main.
pub fn focus_ring(painter: &egui::Painter, resp: &egui::Response, rect: Rect, radius: u8) {
    if resp.has_focus() {
        painter.rect_stroke(rect.expand(2.0), CornerRadius::same(radius.saturating_add(2)), Stroke::new(2.0, TEXT()), StrokeKind::Outside);
    }
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("inter".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Inter-Regular.otf"))));
    fonts.font_data.insert("inter-bold".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Inter-Bold.otf"))));
    let base = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    // Inter en repli : symboles absents d'Ubuntu.
    let mut interface = base.clone();
    interface.insert(interface.len().min(1), "inter".into());
    fonts.families.insert(FontFamily::Proportional, interface);
    fonts.families.insert(FontFamily::Name(TITLE_FONT.into()), std::iter::once("inter-bold".into()).chain(base).collect());
    let mut documents = fonts.families[&FontFamily::Proportional].clone();
    documents.insert(0, "inter".into());
    fonts.families.insert(FontFamily::Name(TEXT_FONT.into()), documents);
    ctx.set_fonts(fonts);

    ctx.set_visuals(egui::Visuals::dark());
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, FontId::proportional(28.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Small, FontId::proportional(11.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);

        let v = &mut style.visuals;
        v.override_text_color = Some(TEXT());
        v.panel_fill = BG();
        v.window_fill = SURFACE();
        v.extreme_bg_color = BG();
        v.faint_bg_color = SURFACE();
        v.window_stroke = Stroke::new(1.0, BORDER());
        v.selection.bg_fill = blend(SURFACE_HI(), TEXT(), 0.18);
        v.selection.stroke = Stroke::new(1.0, TEXT());
        v.hyperlink_color = LINK();
        v.window_shadow.color = Color32::from_black_alpha(96);
        v.popup_shadow.color = Color32::from_black_alpha(96);

        let w = &mut v.widgets;
        for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            s.corner_radius = CornerRadius::same(8);
            s.fg_stroke = Stroke::new(1.0, TEXT());
        }
        for (s, fill) in [
            (&mut w.noninteractive, SURFACE()),
            (&mut w.inactive, SURFACE_HI()),
            (&mut w.hovered, blend(SURFACE_HI(), TEXT(), 0.06)),
            (&mut w.active, blend(SURFACE_HI(), TEXT(), 0.10)),
            (&mut w.open, SURFACE_HI()),
        ] {
            s.bg_fill = fill;
            s.weak_bg_fill = fill;
        }
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_MUTED());
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER());
        w.inactive.bg_stroke = Stroke::new(1.0, CONTROL_BORDER());
        w.hovered.bg_stroke = Stroke::new(1.0, TEXT_MUTED());
        // egui donne ce style au contrôle qui a le focus : contour bien visible.
        w.active.bg_stroke = Stroke::new(2.0, TEXT());
    });
}
