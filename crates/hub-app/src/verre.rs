//! Image de projet vue à travers un verre dépoli, derrière les projets récents et la page d'un projet.
//! Elle est transparente : la teinte de fond de l'app reste dessous, et le texte lisible dessus.

use eframe::egui::{self, Color32, ColorImage, Mesh, Rect, TextureId, pos2};

/// Un verre : ce qu'il laisse voir de l'image.
struct Pane {
    /// Présence sur la teinte de fond, de 0 à 1.
    strength: f32,
    /// Luminosité à ne pas dépasser (0 à 255) : une image blanche ne doit pas éblouir.
    bright: f32,
    /// Éclat du reflet qui le traverse, ajouté à la lumière (0 à 255).
    sheen: f32,
}

/// Derrière une page entière : discret.
const PAGE: Pane = Pane { strength: 0.44, bright: 84.0, sheen: 30.0 };
/// Bas d'une vignette : il laisse passer plus de lumière. Le texte y est en `TEXT`.
const CARD: Pane = Pane { strength: 0.82, bright: 82.0, sheen: 10.0 };
/// Rayon du flou, en part de la largeur : les masses se devinent, le manque de détail disparaît.
const BLUR: f32 = 0.022;

/// Le quart en bas à gauche est complet ; au-delà, l'image s'efface vers la teinte de fond.
const FULL: f32 = 0.5;
/// Fin du dégradé, en part de l'espace qui reste après ce quart.
const FADE: f32 = 2.0 / 3.0;
/// Force du grain du verre dépoli.
const GRAIN: f32 = 0.014;

/// Présence de l'image, de 0 à 1. `x` depuis la gauche et `y` depuis le bas, en part de la fenêtre.
fn presence(x: f32, y: f32) -> f32 {
    let past = |p: f32| ((p - FULL) / ((1.0 - FULL) * FADE)).max(0.0);
    1.0 - smooth(0.0, 1.0, past(x).hypot(past(y)))
}

/// Image posée sur la fenêtre, avec son dégradé. `corner` : arrondi en bas à gauche, le seul coin qu'elle touche.
pub fn mesh(texture: TextureId, window: Rect, uv: Rect, corner: f32, opacity: f32) -> Mesh {
    const STEPS: u32 = 24;
    let steps = |n: u32| (0..=n).map(move |i| i as f32 / n as f32);
    let fade = || steps(STEPS).map(|t| FULL + (1.0 - FULL) * FADE * t);
    // Des rangées serrées suivent l'arrondi.
    let round = corner.min(window.height() * FULL * 0.5).max(0.0);
    let rows: Vec<f32> = steps(12).map(|t| t * round / window.height().max(1.0)).chain(fade()).collect();
    let columns: Vec<f32> = std::iter::once(0.0).chain(fade()).collect();
    let mut mesh = Mesh::with_texture(texture);
    for y in &rows {
        let up = y * window.height();
        let inset = if up < round { round - (round.powi(2) - (round - up).powi(2)).max(0.0).sqrt() } else { 0.0 };
        for x in &columns {
            let at = pos2(window.left() + (x * window.width()).max(inset), window.bottom() - up);
            let place = (at - window.min) / window.size();
            let alpha = (255.0 * opacity * presence(*x, *y)).round() as u8;
            mesh.vertices.push(eframe::egui::epaint::Vertex { pos: at, uv: uv.min + place * uv.size(), color: Color32::from_white_alpha(alpha) });
        }
    }
    let wide = columns.len() as u32;
    for row in 0..rows.len() as u32 - 1 {
        for i in (row * wide..).take(columns.len() - 1) {
            mesh.add_triangle(i, i + 1, i + wide);
            mesh.add_triangle(i + 1, i + wide, i + wide + 1);
        }
    }
    mesh
}

/// Image posée sur `area`, qui s'efface vers ses quatre bords sur `fade` points.
pub fn soft(texture: TextureId, area: Rect, uv: Rect, fade: f32, opacity: f32) -> Mesh {
    const STEPS: usize = 8;
    // Serré dans les bords, une seule case au milieu.
    let cuts = |from: f32, to: f32| -> Vec<(f32, f32)> {
        let fade = fade.min((to - from) / 2.0);
        let edge = (0..=STEPS).map(|i| i as f32 / STEPS as f32);
        let near = edge.clone().map(|t| (from + fade * t, smooth(0.0, 1.0, t)));
        near.chain(edge.rev().map(|t| (to - fade * t, smooth(0.0, 1.0, t)))).collect()
    };
    let (columns, rows) = (cuts(area.left(), area.right()), cuts(area.top(), area.bottom()));
    let mut mesh = Mesh::with_texture(texture);
    for (j, (y, down)) in rows.iter().enumerate() {
        for (i, (x, across)) in columns.iter().enumerate() {
            let place = (pos2(*x, *y) - area.min) / area.size().max(egui::Vec2::splat(1.0));
            let color = Color32::from_white_alpha((255.0 * opacity * down * across).round() as u8);
            mesh.vertices.push(egui::epaint::Vertex { pos: pos2(*x, *y), uv: uv.min + place * uv.size(), color });
            if i > 0 && j > 0 {
                let (here, wide) = ((j * columns.len() + i) as u32, columns.len() as u32);
                mesh.add_triangle(here - wide - 1, here - wide, here - 1);
                mesh.add_triangle(here - wide, here - 1, here);
            }
        }
    }
    mesh
}

/// Verre d'une page. À lancer hors du fil de l'interface.
pub fn glass(source: &ColorImage) -> ColorImage {
    through(source, &PAGE)
}

/// Verre du bas d'une vignette, plus clair. À lancer hors du fil de l'interface.
pub fn card(source: &ColorImage) -> ColorImage {
    through(source, &CARD)
}

fn through(source: &ColorImage, pane: &Pane) -> ColorImage {
    let [w, h] = source.size;
    let raw: Vec<u8> = source.pixels.iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect();
    let Some(image) = image::RgbImage::from_raw(w as u32, h as u32, raw).filter(|_| w > 1 && h > 1) else {
        return ColorImage::filled([1, 1], Color32::TRANSPARENT);
    };
    let blurred = image::imageops::fast_blur(&image, w as f32 * BLUR);
    let pixels = blurred.enumerate_pixels().map(|(x, y, p)| {
        let c = p.0.map(f32::from);
        let light = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        // Un peu plus vif : le fond sombre éteint les couleurs.
        let vivid = c.map(|c| (light + (c - light) * 1.3).clamp(0.0, 255.0));
        // Clarté vue par l'œil : un vert pur compte plus que sa moyenne.
        let seen = (0.2126 * vivid[0].powi(2) + 0.7152 * vivid[1].powi(2) + 0.0722 * vivid[2].powi(2)).sqrt();
        let gain = (pane.bright / seen.max(1.0)).min(1.0);
        let shine = pane.sheen * sheen(x as f32 / w as f32, y as f32 / h as f32);
        // Peu de nuances restent sur un fond si sombre : l'arrondi varie d'un pixel à l'autre, sinon des bandes se voient.
        let chance = speck(x, y, 6);
        let [r, g, b] = vivid.map(|c| ((c * gain + shine).clamp(0.0, 255.0) * pane.strength + chance) as u8);
        Color32::from_rgba_premultiplied(r, g, b, (pane.strength * 255.0 + chance) as u8)
    });
    ColorImage::new([w, h], pixels.collect())
}

/// Reflet de 0 à 1 : une large bande en biais, et une plus fine à côté, aux bords doux.
fn sheen(u: f32, v: f32) -> f32 {
    let across = u + 0.55 * v;
    let band = |from: f32, to: f32, soft: f32| smooth(from - soft, from + soft, across) * (1.0 - smooth(to - soft, to + soft, across));
    band(0.34, 0.62, 0.035) + 0.6 * band(0.69, 0.75, 0.02)
}

/// Côté du motif de grain, en pixels de l'écran.
pub const TILE: usize = 256;

/// Grain fin du verre, répété par-dessus au pixel près : il cache le manque de détail de l'image.
pub fn grain() -> ColorImage {
    let pixels = (0..TILE * TILE).map(|i| {
        let height = speck((i % TILE) as u32, (i / TILE) as u32, 9) - 0.5;
        let alpha = (height.abs() * 2.0 * GRAIN * 255.0).round() as u8;
        if height > 0.0 { Color32::from_white_alpha(alpha) } else { Color32::from_black_alpha(alpha.saturating_mul(3)) }
    });
    ColorImage::new([TILE, TILE], pixels.collect())
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Hasard fixe pour chaque point, de 0 à presque 1.
fn speck(x: u32, y: u32, seed: u32) -> f32 {
    let mut n = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77) ^ seed.wrapping_mul(0xc2b2_ae3d);
    n = (n ^ (n >> 15)).wrapping_mul(0x2c1b_3c6d);
    n = (n ^ (n >> 12)).wrapping_mul(0x297a_2d39);
    ((n ^ (n >> 15)) & 0xffff) as f32 / 65536.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;

    fn luminance(c: Color32) -> f32 {
        let one = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * one(c.r()) + 0.7152 * one(c.g()) + 0.0722 * one(c.b())
    }

    #[test]
    fn complet_en_bas_a_gauche_puis_efface_aux_deux_tiers() {
        let end = 0.5 + 0.5 * 2.0 / 3.0;
        for p in [(0.0, 0.0), (0.5, 0.5), (0.5, 0.0), (0.0, 0.5)] {
            assert_eq!(presence(p.0, p.1), 1.0, "{p:?}");
        }
        for p in [(end + 0.001, 0.0), (0.0, end + 0.001), (1.0, 1.0)] {
            assert_eq!(presence(p.0, p.1), 0.0, "{p:?}");
        }
        assert!((presence((0.5 + end) / 2.0, 0.2) - 0.5).abs() < 0.01);
        let window = Rect::from_min_size(pos2(10.0, 20.0), eframe::egui::vec2(900.0, 600.0));
        let m = mesh(TextureId::default(), window, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), 13.0, 1.0);
        assert!(m.is_valid() && m.vertices.iter().all(|v| window.contains(v.pos)));
    }

    #[test]
    fn efface_vers_les_quatre_bords() {
        let area = Rect::from_min_max(pos2(10.0, 20.0), pos2(910.0, 320.0));
        let m = soft(TextureId::default(), area, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), 40.0, 1.0);
        assert!(m.is_valid());
        for v in &m.vertices {
            let edge = (v.pos.x - 10.0).min(910.0 - v.pos.x).min(v.pos.y - 20.0).min(320.0 - v.pos.y);
            assert!(edge >= 0.0 && (edge > 0.0 || v.color.a() == 0) && (edge < 40.0 || v.color.a() == 255), "{:?}", v.pos);
        }
    }

    #[test]
    fn vignette_lisible_meme_sur_une_image_blanche_ou_vive() {
        for color in [Color32::WHITE, Color32::YELLOW, Color32::GREEN, Color32::RED, Color32::BLUE, Color32::BLACK] {
            for p in &card(&ColorImage::filled([160, 90], color)).pixels {
                let under = luminance(theme::BG().blend(*p)) + 0.05;
                let contrast = |ink: Color32| (luminance(ink) + 0.05) / under;
                assert!(contrast(theme::TEXT()) >= 4.5, "{color:?} : texte {}", contrast(theme::TEXT()));
                for ink in [theme::TEXT_MUTED(), theme::ACCENT(), theme::DANGER()] {
                    assert!(contrast(ink) >= 3.0, "{color:?} : icône {ink:?} {}", contrast(ink));
                }
            }
        }
    }

    #[test]
    fn texte_lisible_meme_sur_une_image_blanche_ou_vive() {
        // Au pire endroit : sous le grain le plus clair.
        let brightest = grain().pixels.into_iter().max_by_key(|p| p.r()).unwrap();
        for color in [Color32::WHITE, Color32::YELLOW, Color32::GREEN, Color32::RED, Color32::BLACK] {
            let out = glass(&ColorImage::filled([160, 90], color));
            assert_eq!(out.size, [160, 90]);
            for p in &out.pixels {
                let under = theme::BG().blend(*p).blend(brightest);
                let contrast = (luminance(theme::TEXT_MUTED()) + 0.05) / (luminance(under) + 0.05);
                assert!(contrast >= 4.5, "{color:?} : {contrast}");
            }
        }
        assert_eq!(glass(&ColorImage::filled([1, 1], Color32::RED)).size, [1, 1]);
    }
}
