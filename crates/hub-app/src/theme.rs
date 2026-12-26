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
    UNSENT = 0xE5484D;
    BEHIND = 0x9B72F2;
    CONTROL_BORDER = 0x787878;
    TEXT_DISABLED = 0x666666;
    DOC_PAPER = 0xF4F4F1;
    PAPER_META = 0x555555;
}

/// Marge unique : bord de la fenêtre, tour des pilules, et entre deux blocs.
pub const EDGE: f32 = GAP_BLOCK;
/// Haut du contenu et de la première pilule, sous la barre de titre.
pub const CONTENT_TOP: f32 = 40.0 + EDGE;
/// Gauche du contenu : la barre flottante, avec la même marge de chaque côté.
pub const CONTENT_LEFT: f32 = EDGE + ROW_TALL + EDGE;
/// Barre de défilement, prise dans la marge de droite.
pub const SCROLL_BAR: f32 = 14.0;

/// Sous cette largeur de fenêtre, les marges se réduisent.
pub const NARROW_W: f32 = 900.0;

// Échelle de l'interface, en points. Aucune autre valeur dans les écrans.
// Textes : × racine du nombre d'or (1,272) à chaque cran, depuis 14.
/// Date, poids, chemin, auteur.
pub const DETAIL: f32 = 11.0;
/// Phrases, boutons, noms dans les listes.
pub const BODY: f32 = 14.0;
/// Titre d'un bloc.
pub const SECTION: f32 = 18.0;
/// Titre d'un panneau.
pub const PANEL: f32 = 23.0;
/// Grand titre d'une page.
pub const PAGE: f32 = 37.0;
/// Nom d'un projet sur son image : la plus grande qui tient.
pub const NAMES: [f32; 5] = [59.0, 47.0, 37.0, 29.0, 23.0];

// Espaces : × nombre d'or (1,618) à chaque cran.
/// Entre un nom et son détail.
pub const GAP_TIGHT: f32 = 3.0;
/// Entre une icône et son texte.
pub const GAP_ICON: f32 = 5.0;
/// Entre deux éléments d'un même groupe.
pub const GAP: f32 = 8.0;
/// Marge intérieure d'un bloc.
pub const GAP_INSET: f32 = 13.0;
/// Entre deux blocs.
pub const GAP_BLOCK: f32 = 21.0;
/// Entre deux grandes parties.
pub const GAP_PART: f32 = 34.0;
/// Vide autour d'un message centré.
pub const GAP_VOID: f32 = 55.0;

/// Hauteur d'un bouton ou d'une ligne, puis d'une ligne à deux textes.
pub const ROW: f32 = 34.0;
pub const ROW_TALL: f32 = 55.0;
pub const ICON: f32 = 13.0;
pub const ICON_BIG: f32 = 21.0;
/// Dans les grands boutons d'un projet, puis dans « Ouvrir ».
pub const ICON_LARGE: f32 = 27.0;
pub const ICON_HUGE: f32 = 43.0;
pub const RADIUS: u8 = 8;
pub const RADIUS_BLOCK: u8 = 13;
/// Part de la grande colonne, à côté d'une petite.
pub const GOLDEN: f32 = 0.618;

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

/// Papiers des post-its ; `TEXT` y reste très lisible.
pub const POSTITS: [Color32; 6] = [rgb(0x4A4022), rgb(0x2F4631), rgb(0x2C4258), rgb(0x4A3152), rgb(0x5A322B), rgb(0x3A3A3A)];
/// Auteur et date d'un post-it.
pub const POSTIT_META: Color32 = rgb(0xD4D4D4);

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
            (TextStyle::Heading, FontId::proportional(PAGE)),
            (TextStyle::Body, FontId::proportional(BODY)),
            (TextStyle::Button, FontId::proportional(BODY)),
            (TextStyle::Small, FontId::proportional(DETAIL)),
            (TextStyle::Monospace, FontId::monospace(DETAIL)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(GAP, GAP);
        style.spacing.button_padding = egui::vec2(GAP_INSET, GAP);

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
            s.corner_radius = CornerRadius::same(RADIUS);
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    fn sources(dir: &Path, all: &mut Vec<(String, String)>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let path = e.path();
            if path.is_dir() {
                sources(&path, all);
            } else if path.extension().is_some_and(|x| x == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                all.push((path.display().to_string(), text.split("#[cfg(test)]").next().unwrap().to_owned()));
            }
        }
    }

    /// Une taille ou un espace écrit en chiffres échapperait à l'échelle.
    #[test]
    fn tailles_de_l_echelle() {
        let mut all = Vec::new();
        sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        let calls = ["title_font(", "text_font(", "FontId::proportional(", "FontId::monospace(", ".size(", "add_space(", "corner_radius(", "Spinner::new().size("];
        let mut wrong = Vec::new();
        // L'aperçu d'un document imite une page, à son échelle à elle.
        for (file, text) in all.iter().filter(|(f, _)| !f.ends_with("theme.rs")) {
            for (n, line) in text.lines().enumerate() {
                let literal = calls.iter().any(|c| line.match_indices(c).any(|(i, _)| line[i + c.len()..].starts_with(|d: char| d.is_ascii_digit())));
                if literal && !line.contains("hors échelle") {
                    wrong.push(format!("{file}:{} {}", n + 1, line.trim()));
                }
            }
        }
        assert!(wrong.is_empty(), "à remplacer par une valeur du thème :\n{}", wrong.join("\n"));
    }
}
