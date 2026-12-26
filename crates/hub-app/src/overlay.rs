//! Panneaux superposés : fond flouté, fondu, cadre.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, ColorImage, CornerRadius, Id, LayerId, Order, Pos2, Rect, Sense, Stroke};

/// Durée du fondu d'un overlay, à l'ouverture comme à la fermeture.
const FADE: f32 = 0.14;

/// Fond d'un panneau superposé : capture floutée de l'app, voile sombre,
/// apparition en fondu (et, si demandé, disparition par le même fondu inversé) ; un clic dessus
/// ferme l'overlay.
#[derive(Default)]
pub struct Backdrop {
    shot: Arc<Mutex<Option<Arc<ColorImage>>>>,
    texture: Option<egui::TextureHandle>,
    opened_at: Option<Instant>,
    /// Fermeture en cours : début et avancement du fondu à ce moment (fermé en pleine ouverture).
    closing: Option<(Instant, f32)>,
}

impl Backdrop {
    /// Ouverture : capture de l'image affichée (l'overlay est encore transparent).
    pub fn start(&mut self, ctx: &egui::Context) {
        // Rouvert pendant la disparition : le fondu repart de là où il en est, avec la même capture
        // (une nouvelle contiendrait le panneau à moitié effacé).
        if self.closing.is_some() {
            let k = self.progress();
            self.closing = None;
            self.opened_at = Instant::now().checked_sub(Duration::from_secs_f32(k * FADE));
            ctx.request_repaint();
            return;
        }
        self.texture = None;
        self.opened_at = Some(Instant::now());
        let slot = self.shot.clone();
        let c = ctx.clone();
        // Flou calculé dans un fil à part : l'interface ne se fige pas à l'ouverture (le fond
        // flouté apparaît dès qu'il est prêt, pendant le fondu).
        ctx.request_screenshot(move |img| {
            std::thread::spawn(move || {
                let mut blurred = blur(&img, 4, 3);
                // Opaque, même quand la fenêtre ne l'est pas.
                blurred.pixels.iter_mut().for_each(|p| *p = Color32::from_rgb(p.r(), p.g(), p.b()));
                if let Ok(mut s) = slot.lock() {
                    *s = Some(Arc::new(blurred));
                }
                c.request_repaint();
            });
        });
    }

    pub fn clear(&mut self) {
        self.texture = None;
        self.closing = None;
    }

    /// Avancement du fondu : 0 = invisible, 1 = ouvert.
    fn progress(&self) -> f32 {
        let opening = self.opened_at.map(|t| (t.elapsed().as_secs_f32() / FADE).min(1.0)).unwrap_or(1.0);
        match self.closing {
            Some((t, from)) => (from - t.elapsed().as_secs_f32() / FADE).max(0.0),
            None => opening,
        }
    }

    /// Lance la disparition : le même fondu qu'à l'ouverture, à l'envers.
    pub fn close(&mut self, ctx: &egui::Context) {
        if self.closing.is_none() {
            self.closing = Some((Instant::now(), self.progress()));
        }
        // Sans nouvelle image demandée, la disparition attendrait le prochain mouvement de souris.
        ctx.request_repaint();
    }

    pub fn is_closing(&self) -> bool {
        self.closing.is_some()
    }

    /// Disparition terminée : l'overlay peut être retiré.
    pub fn is_closed(&self) -> bool {
        self.closing.is_some() && self.progress() <= 0.0
    }

    /// Dessine le fond au niveau `order` ; renvoie (avancement du fondu 0..1, clic sur le fond).
    pub fn show_in(&mut self, ctx: &egui::Context, id: &str, order: egui::Order) -> (f32, bool) {
        let screen = ctx.content_rect();
        if let Some(img) = self.shot.lock().ok().and_then(|mut s| s.take()) {
            self.texture = Some(ctx.load_texture(format!("{id}_tex"), img, egui::TextureOptions::LINEAR));
        }
        let k = self.progress();
        if k < 1.0 {
            ctx.request_repaint();
        }
        let mut clicked = false;
        // Pendant la disparition, le fond ne retient plus les clics : l'app redevient utilisable.
        egui::Area::new(egui::Id::unique(id)).order(order).fixed_pos(screen.min).interactable(!self.is_closing()).show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            let p = ui.painter();
            // Coins de la fenêtre : rien ne dépasse de son arrondi.
            let corner = crate::titlebar::window_corner(ctx);
            if let Some(t) = &self.texture {
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                p.add(egui::epaint::RectShape::filled(r, corner, Color32::from_white_alpha((255.0 * k) as u8)).with_texture(t.id(), uv));
            }
            p.rect_filled(r, corner, Color32::from_black_alpha((80.0 * k) as u8));
            clicked = resp.clicked();
        });
        (k, clicked)
    }
}

/// Marge intérieure de `overlay_frame`.
pub const PADDING: f32 = crate::theme::GAP_BLOCK;

/// Panneau superposé : fond flouté, fondu, fermeture par Échap ou un clic à côté.
pub struct Panel {
    name: &'static str,
    /// Encore dessiné, disparition comprise.
    visible: bool,
    bg: Backdrop,
    /// Ouverture : fond devant les pilules, défilement en haut.
    opening: bool,
    /// Image d'après : la barre de titre repasse devant (dans la même image, egui garderait l'ancien ordre).
    raise_titlebar: bool,
    /// Élément qui avait le focus clavier à l'ouverture : il le retrouve à la fermeture.
    focus_before: Option<Id>,
}

impl Panel {
    pub fn new(name: &'static str) -> Panel {
        Panel { name, visible: false, bg: Backdrop::default(), opening: false, raise_titlebar: false, focus_before: None }
    }

    pub fn is_open(&self) -> bool {
        self.visible && !self.bg.is_closing()
    }

    pub fn close(&mut self, ctx: &egui::Context) {
        self.bg.close(ctx);
        if let Some(id) = self.focus_before.take() {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }

    pub fn toggle(&mut self, ctx: &egui::Context) {
        if self.is_open() {
            self.close(ctx);
        } else {
            self.visible = true;
            self.opening = true;
            self.focus_before = ctx.memory(|m| m.focused());
            self.bg.start(ctx);
        }
    }

    /// `area` : place du panneau dans la fenêtre. `body` reçoit la hauteur du bas utile, et vrai à l'ouverture.
    pub fn show(&mut self, ctx: &egui::Context, area: impl FnOnce(Rect) -> Rect, body: impl FnOnce(&mut egui::Ui, f32, bool)) {
        if !self.visible {
            return;
        }
        if self.bg.is_closed() {
            self.visible = false;
            self.bg.clear();
            return;
        }
        let back_name = format!("{}_fond", self.name);
        let id = Id::unique((self.name, "panneau"));
        let backdrop = LayerId::new(Order::Foreground, Id::unique(back_name.as_str()));
        let panel = LayerId::new(Order::Foreground, id);
        let opening = std::mem::take(&mut self.opening);
        let (k, clicked) = self.bg.show_in(ctx, &back_name, Order::Foreground);
        // Menu ou sélecteur de couleur ouvert : Échap et le clic à côté sont pour lui.
        // De même pour une fenêtre de question par-dessus.
        let under = ctx.memory(|m| m.top_modal_layer()).is_some_and(|top| top != backdrop);
        if self.is_open() && !under && !egui::Popup::is_any_open(ctx) && (clicked || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))) {
            self.close(ctx);
        }

        let area = area(ctx.content_rect());
        let pos = area.min - egui::vec2(0.0, (1.0 - k) * crate::theme::GAP_INSET);
        egui::Area::new(id).order(Order::Foreground).fixed_pos(pos).interactable(self.is_open()).show(ctx, |ui| {
            ui.multiply_opacity(k);
            overlay_frame().show(ui, |ui| {
                ui.set_width(area.width() - 2.0 * PADDING);
                body(ui, area.bottom() - PADDING, opening);
            });
        });
        if opening {
            ctx.move_to_top(backdrop);
            self.raise_titlebar = true;
            ctx.request_repaint();
        } else if std::mem::take(&mut self.raise_titlebar) {
            crate::titlebar::raise(ctx);
        }
        ctx.set_sublayer(backdrop, panel);
        // Panneau ouvert : le clavier et la souris n'atteignent plus la page dessous.
        if self.is_open() {
            ctx.memory_mut(|m| m.set_modal_layer(backdrop));
        }
    }
}

/// Fenêtre au milieu, pour une question ou quelques champs. Vrai s'il faut la fermer : Échap ou un clic à côté.
pub fn dialog(ctx: &egui::Context, name: &str, width: f32, body: impl FnOnce(&mut egui::Ui)) -> bool {
    let width = width.min(ctx.content_rect().width() - 2.0 * crate::theme::EDGE);
    let modal = egui::Modal::new(Id::unique(name)).frame(overlay_frame()).show(ctx, |ui| {
        ui.set_width(width - 2.0 * PADDING);
        ui.spacing_mut().item_spacing.y = crate::theme::GAP_INSET;
        body(ui);
    });
    modal.should_close()
}

/// Place d'un grand panneau.
pub fn large_area(screen: Rect) -> Rect {
    let (side, edge) = if screen.width() < crate::theme::NARROW_W { (0.05, 0.06) } else { (0.16, 0.16) };
    // Jamais sous la barre de titre ; même écart en bas.
    let edge = (screen.height() * edge).max(crate::titlebar::HEIGHT + 4.0);
    screen.shrink2(egui::vec2(screen.width() * side, edge))
}

/// Zone défilante d'un panneau, jusqu'à `bottom` ; remise en haut à l'ouverture.
pub fn panel_scroll(ui: &mut egui::Ui, bottom: f32, opening: bool, body: impl FnOnce(&mut egui::Ui)) {
    let height = (bottom - ui.cursor().top()).max(120.0);
    let mut scroll = egui::ScrollArea::vertical().min_scrolled_height(height).max_height(height).auto_shrink(false);
    if opening {
        scroll = scroll.vertical_scroll_offset(0.0);
    }
    crate::widgets::with_scroll_bar(ui, |ui| {
        scroll.show(ui, |ui| {
            // Place de la barre de défilement et de l'anneau de focus.
            egui::Frame::new().inner_margin(egui::Margin { right: crate::theme::SCROLL_BAR as i8, top: 4, bottom: 4, left: 0 }).show(ui, body);
            crate::widgets::scroll_to_focus(ui);
        });
    });
}

/// Cadre de la boîte d'un panneau superposé.
pub fn overlay_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(crate::theme::SURFACE())
        .stroke(Stroke::new(1.0, crate::theme::overlay(28)))
        .corner_radius(CornerRadius::same(21))
        .shadow(egui::Shadow { offset: [0, 18], blur: 48, spread: 0, color: Color32::from_black_alpha(170) })
        .inner_margin(egui::Margin::same(PADDING as i8))
}

/// Flou approchant un flou gaussien : réduction d'un facteur `down`, puis `passes` flous boîte.
pub fn blur(img: &ColorImage, down: usize, passes: usize) -> ColorImage {
    let (w, h) = (img.size[0], img.size[1]);
    let (sw, sh) = ((w / down).max(1), (h / down).max(1));
    let mut px: Vec<[f32; 4]> = vec![[0.0; 4]; sw * sh];
    for y in 0..sh {
        for x in 0..sw {
            let mut acc = [0.0f32; 4];
            let mut n = 0.0;
            for dy in 0..down {
                for dx in 0..down {
                    let (ix, iy) = (x * down + dx, y * down + dy);
                    if ix < w && iy < h {
                        let c = img.pixels[iy * w + ix];
                        acc[0] += c.r() as f32;
                        acc[1] += c.g() as f32;
                        acc[2] += c.b() as f32;
                        acc[3] += c.a() as f32;
                        n += 1.0;
                    }
                }
            }
            px[y * sw + x] = [acc[0] / n, acc[1] / n, acc[2] / n, acc[3] / n];
        }
    }
    let r = 3i64;
    for _ in 0..passes {
        let mut tmp = px.clone();
        for y in 0..sh {
            for x in 0..sw {
                let mut acc = [0.0f32; 4];
                let mut n = 0.0;
                for k in -r..=r {
                    let xx = (x as i64 + k).clamp(0, sw as i64 - 1) as usize;
                    let c = px[y * sw + xx];
                    acc[0] += c[0];
                    acc[1] += c[1];
                    acc[2] += c[2];
                    acc[3] += c[3];
                    n += 1.0;
                }
                tmp[y * sw + x] = [acc[0] / n, acc[1] / n, acc[2] / n, acc[3] / n];
            }
        }
        for y in 0..sh {
            for x in 0..sw {
                let mut acc = [0.0f32; 4];
                let mut n = 0.0;
                for k in -r..=r {
                    let yy = (y as i64 + k).clamp(0, sh as i64 - 1) as usize;
                    let c = tmp[yy * sw + x];
                    acc[0] += c[0];
                    acc[1] += c[1];
                    acc[2] += c[2];
                    acc[3] += c[3];
                    n += 1.0;
                }
                px[y * sw + x] = [acc[0] / n, acc[1] / n, acc[2] / n, acc[3] / n];
            }
        }
    }
    let rgba: Vec<u8> = px.iter().flat_map(|c| [c[0] as u8, c[1] as u8, c[2] as u8, c[3] as u8]).collect();
    ColorImage::from_rgba_premultiplied([sw, sh], &rgba)
}
