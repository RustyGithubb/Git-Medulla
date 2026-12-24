//! Panneau Réglages, ouvert et fermé par la pilule ⚙️ ; Échap ou un clic à côté le ferment aussi.

use eframe::egui::{self, Id, LayerId, Order, RichText, Stroke};

use crate::matiere::{self, Matiere};
use crate::overlay::{Backdrop, overlay_frame};
use crate::prefs::{Prefs, WindowStyle};
use crate::theme;

const BACKDROP: &str = "reglages_fond";
const PANEL: &str = "reglages_panneau";
/// Marge intérieure de `overlay_frame`.
const PADDING: f32 = 14.0;

#[derive(Default)]
pub struct SettingsPanel {
    /// Encore dessiné, disparition comprise.
    visible: bool,
    bg: Backdrop,
    /// Ouverture : fond devant les pilules, défilement en haut.
    opening: bool,
    /// Image d'après : la barre de titre repasse devant (dans la même image, egui garderait l'ancien ordre).
    raise_titlebar: bool,
    /// Élément qui avait le focus clavier à l'ouverture : il le retrouve à la fermeture.
    focus_before: Option<Id>,
    /// Dernier élément focalisé, pour faire défiler le panneau jusqu'au suivant.
    focus: Option<Id>,
}

impl SettingsPanel {
    pub fn is_open(&self) -> bool {
        self.visible && !self.bg.is_closing()
    }

    fn close(&mut self, ctx: &egui::Context) {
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

    pub fn show(&mut self, ctx: &egui::Context, prefs: &mut Prefs, matiere: &Matiere, error: Option<&str>) {
        if !self.visible {
            return;
        }
        if self.bg.is_closed() {
            self.visible = false;
            self.bg.clear();
            return;
        }
        let backdrop = LayerId::new(Order::Foreground, Id::unique(BACKDROP));
        let panel = LayerId::new(Order::Foreground, Id::unique(PANEL));
        let opening = std::mem::take(&mut self.opening);
        let (k, clicked) = self.bg.show_in(ctx, BACKDROP, Order::Foreground);
        // Sélecteur de couleur ouvert : Échap et le clic à côté sont pour lui.
        if self.is_open() && !egui::Popup::is_any_open(ctx) && (clicked || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))) {
            self.close(ctx);
        }

        let screen = ctx.content_rect();
        let (side, edge) = if screen.width() < theme::NARROW_W { (0.05, 0.06) } else { (0.16, 0.16) };
        // Jamais sous la barre de titre.
        let edge = (screen.height() * edge).max(crate::titlebar::HEIGHT + 4.0);
        let width = screen.width() * (1.0 - 2.0 * side);
        let pos = egui::pos2(screen.center().x - width / 2.0, screen.top() + edge - (1.0 - k) * 12.0);
        egui::Area::new(Id::unique(PANEL)).order(Order::Foreground).fixed_pos(pos).interactable(self.is_open()).show(ctx, |ui| {
            ui.multiply_opacity(k);
            overlay_frame().show(ui, |ui| {
                ui.set_width(width - 2.0 * PADDING);
                // Aligné sur le contenu, décalé pour l'anneau de focus.
                egui::Frame::new().inner_margin(egui::Margin { left: 4, ..Default::default() }).show(ui, |ui| {
                    ui.label(RichText::new(t!("Application", "Application")).small().color(theme::TEXT_FAINT()));
                    ui.label(RichText::new(t!("Réglages", "Settings")).font(theme::title_font(18.0)));
                    if let Some(e) = error {
                        ui.label(RichText::new(e).color(theme::DANGER()));
                    }
                });
                // Même écart sous le panneau qu'au-dessus.
                let height = (screen.bottom() - edge - PADDING - ui.cursor().top()).max(120.0);
                let mut scroll = egui::ScrollArea::vertical().min_scrolled_height(height).max_height(height).auto_shrink(false);
                if opening {
                    scroll = scroll.vertical_scroll_offset(0.0);
                }
                scroll.show(ui, |ui| {
                    // Place de la barre de défilement et de l'anneau de focus.
                    egui::Frame::new().inner_margin(egui::Margin { left: 4, right: 10, top: 0, bottom: 4 }).show(ui, |ui| appearance(ui, prefs, matiere));
                    // Tab : l'élément focalisé reste visible.
                    let focus = ctx.memory(|m| m.focused());
                    if focus != self.focus {
                        self.focus = focus;
                        if let Some(r) = focus.and_then(|id| ctx.read_response(id)).filter(|r| r.layer_id == panel) {
                            ui.scroll_to_rect(r.rect.expand(4.0), None);
                        }
                    }
                });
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

/// Section : filet, titre en gras, contenu.
fn group(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(8.0);
    ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0, theme::BORDER()));
    ui.add_space(8.0);
    ui.label(RichText::new(title).font(theme::title_font(15.0)));
    ui.add_space(4.0);
    body(ui);
}

fn appearance(ui: &mut egui::Ui, prefs: &mut Prefs, state: &Matiere) {
    let accent = theme::ACCENT();
    group(ui, t!("Apparence", "Appearance"), |ui| {
        matiere::interrupteur(
            ui,
            &mut prefs.system_frame,
            t!("Fusionner avec le système", "Blend in with the system"),
            t!("Cadre, coins arrondis et boutons de fenêtre du système", "System window frame, rounded corners and buttons"),
            accent,
            true,
        );
        ui.add_space(8.0);
        ui.label(t!("Style de fenêtre", "Window style"));
        ui.add_space(4.0);
        matiere::tuiles(
            ui,
            &[(WindowStyle::Windows, "Windows"), (WindowStyle::MacCustom, "macOS Custom")],
            &mut prefs.window_style,
            accent,
            !prefs.system_frame,
            t!("Cadre du système : désactive « Fusionner avec le système » pour choisir.", "System frame: turn off “Blend in with the system” to choose."),
            &|p, r, s| matiere::apercu_fenetre(p, r, s == WindowStyle::MacCustom),
        );
    });
    group(ui, t!("Matière", "Material"), |ui| matiere::reglages(ui, &mut prefs.matiere, state, accent));
}
