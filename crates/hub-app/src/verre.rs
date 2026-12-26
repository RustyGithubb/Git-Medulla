//! Image de projet vue à travers un verre dépoli, derrière les projets récents et la page d'un projet.
//! Elle est transparente : la teinte de fond de l'app reste dessous, et le texte lisible dessus.

use eframe::egui::epaint::Vertex;
use eframe::egui::{Color32, ColorImage, Mesh, Rect, TextureId, pos2, vec2};

/// Présence du verre sur le fond, la même partout.
const STRENGTH: f32 = 0.44;
/// Luminosité à ne pas dépasser (0 à 255) : une image blanche ne doit pas éblouir.
const BRIGHT: f32 = 84.0;
/// Rayon du flou, en part de la largeur : les masses se devinent, le manque de détail disparaît.
const BLUR: f32 = 0.022;
/// Éclat du reflet qui traverse le verre, ajouté à la lumière (0 à 255).
const SHEEN: f32 = 30.0;

/// Force du grain du verre dépoli.
const GRAIN: f32 = 0.014;

/// Image posée sur `area`, limitée aux coins arrondis de la fenêtre. `fade` : hauteur du fondu en haut et en bas.
pub fn mesh(texture: TextureId, area: Rect, uv: Rect, window: Rect, corner: f32, fade: f32, opacity: f32) -> Mesh {
    // Des rangées serrées suivent le fondu et l'arrondi.
    const STEP: f32 = 3.0;
    let rows = (area.height() / STEP).ceil().clamp(1.0, 2000.0) as u32;
    let mut mesh = Mesh::with_texture(texture);
    for row in 0..=rows {
        let down = row as f32 / rows as f32;
        let y = area.top() + down * area.height();
        let edge = (y - area.top()).min(area.bottom() - y);
        let presence = if fade > 0.0 { smooth(0.0, fade, edge) } else { 1.0 };
        let near = (y - window.top()).min(window.bottom() - y).clamp(0.0, corner);
        let inset = corner - (corner.powi(2) - (corner - near).powi(2)).max(0.0).sqrt();
        for x in [area.left().max(window.left() + inset), area.right().min(window.right() - inset)] {
            let place = vec2((x - area.left()) / area.width().max(1.0), down);
            mesh.vertices.push(Vertex { pos: pos2(x, y), uv: uv.min + place * uv.size(), color: Color32::from_white_alpha((255.0 * opacity * presence).round() as u8) });
        }
        if row > 0 {
            let i = 2 * row;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    mesh
}

/// À lancer hors du fil de l'interface.
pub fn glass(source: &ColorImage) -> ColorImage {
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
        let gain = (BRIGHT / seen.max(1.0)).min(1.0);
        let shine = SHEEN * sheen(x as f32 / w as f32, y as f32 / h as f32);
        // Peu de nuances restent sur un fond si sombre : l'arrondi varie d'un pixel à l'autre, sinon des bandes se voient.
        let chance = speck(x, y, 6);
        let [r, g, b] = vivid.map(|c| ((c * gain + shine).clamp(0.0, 255.0) * STRENGTH + chance) as u8);
        Color32::from_rgba_premultiplied(r, g, b, (STRENGTH * 255.0 + chance) as u8)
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
    fn bande_fondue_en_haut_et_en_bas_dans_la_fenetre() {
        let window = Rect::from_min_size(pos2(10.0, 20.0), vec2(900.0, 600.0));
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let band = Rect::from_min_size(pos2(10.0, 200.0), vec2(900.0, 300.0));
        let m = mesh(TextureId::default(), band, whole, window, 13.0, 34.0, 1.0);
        assert!(m.is_valid() && m.vertices.iter().all(|v| band.contains(v.pos)));
        let alpha = |y: f32| m.vertices.iter().min_by(|a, b| (a.pos.y - y).abs().total_cmp(&(b.pos.y - y).abs())).unwrap().color.a();
        assert_eq!((alpha(200.0), alpha(350.0), alpha(500.0)), (0, 255, 0));

        // Toute la fenêtre : pleine partout, et les coins restent vides.
        let m = mesh(TextureId::default(), window, whole, window, 13.0, 0.0, 1.0);
        assert!(m.vertices.iter().all(|v| v.color.a() == 255 && window.contains(v.pos)));
        assert_eq!((m.vertices[0].pos.x, m.vertices[1].pos.x), (23.0, 897.0));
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
