//! Passage d'une page à l'autre : l'ancienne se floute et s'efface, la nouvelle apparaît.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, ColorImage, Pos2, Rect};

use crate::app::Page;

const LENGTH: f32 = 0.30;
/// Attente de la capture au plus ; au-delà (fenêtre réduite…), passage sans flou.
const PATIENCE: Duration = Duration::from_millis(250);

pub struct Transition {
    /// `None` : la nouvelle page est déjà en place.
    next: Option<Page>,
    shot: Arc<Mutex<Option<ColorImage>>>,
    texture: Option<egui::TextureHandle>,
    asked: Instant,
    started: Option<Instant>,
    /// Toute la largeur, navigation comprise : elle n'existe pas dans le lecteur.
    pub full: bool,
}

impl Transition {
    pub fn start(ctx: &egui::Context, next: Page, full: bool) -> Transition {
        let shot = Arc::new(Mutex::new(None));
        let (slot, c) = (shot.clone(), ctx.clone());
        ctx.request_screenshot(move |image| {
            // Flou calculé hors du fil de l'interface.
            std::thread::spawn(move || {
                let blurred = crate::overlay::blur(&image, 4, 3);
                if let Ok(mut s) = slot.lock() {
                    *s = Some(blurred);
                }
                c.request_repaint();
            });
        });
        ctx.request_repaint();
        Transition { next: Some(next), shot, texture: None, asked: Instant::now(), started: None, full }
    }

    /// Page à mettre en place maintenant, au milieu du passage.
    pub fn step(&mut self, ctx: &egui::Context) -> Option<Page> {
        ctx.request_repaint();
        if self.started.is_none() {
            let image = self.shot.lock().ok().and_then(|mut s| s.take());
            if image.is_none() && self.asked.elapsed() < PATIENCE {
                return None;
            }
            self.texture = image.map(|i| ctx.load_texture("passage", i, egui::TextureOptions::LINEAR));
            self.started = Some(Instant::now());
        }
        if self.time() >= 0.5 { self.next.take() } else { None }
    }

    /// La nouvelle page est en place.
    pub fn arrived(&self) -> bool {
        self.next.is_none()
    }

    pub fn done(&self) -> bool {
        self.arrived() && self.time() >= 1.0
    }

    /// Avancement, de 0 à 1.
    fn time(&self) -> f32 {
        self.started.map_or(0.0, |t| (t.elapsed().as_secs_f32() / LENGTH).min(1.0))
    }

    /// Présence de l'image floutée : 0 aux deux bouts, 1 au milieu.
    fn veil(&self) -> f32 {
        1.0 - (2.0 * ease(self.time()) - 1.0).abs()
    }

    /// Opacité de la page elle-même.
    pub fn page_opacity(&self) -> f32 {
        1.0 - self.veil()
    }

    /// Image floutée, sur la zone de la page seulement : la navigation ne bouge pas.
    pub fn paint(&self, painter: &egui::Painter, window: Rect, area: Rect) {
        let Some(texture) = &self.texture else { return };
        let at = |p: Pos2| ((p - window.min) / window.size()).to_pos2();
        painter.image(texture.id(), area, Rect::from_min_max(at(area.min), at(area.max)), Color32::from_white_alpha((255.0 * self.veil()) as u8));
    }
}

/// Ease-in-out cubique.
fn ease(t: f32) -> f32 {
    if t < 0.5 { 4.0 * t.powi(3) } else { 1.0 - (2.0 - 2.0 * t).powi(3) / 2.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn courbe_symetrique() {
        for (t, v) in [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0)] {
            assert_eq!(ease(t), v);
        }
        assert!(ease(0.1) < 0.1 && ease(0.9) > 0.9);
        assert!((ease(0.3) + ease(0.7) - 1.0).abs() < 1e-6);
    }
}
