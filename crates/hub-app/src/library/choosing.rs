//! Choix des projets de la rangée des dernières versions.

use eframe::egui::{self, FontId, Rect, RichText, Sense, Stroke, StrokeKind, pos2, vec2};

use super::Library;
use super::home::picture;
use crate::overlay::{Panel, large_area, panel_scroll};
use crate::{icons, matiere, theme, widgets};

pub(super) struct Choosing {
    pub panel: Panel,
    query: String,
}

impl Default for Choosing {
    fn default() -> Self {
        Choosing { panel: Panel::new("rangee_versions"), query: String::new() }
    }
}

impl Library {
    pub(super) fn open_choosing(&mut self, ctx: &egui::Context) {
        self.choosing.query.clear();
        if !self.choosing.panel.is_open() {
            self.choosing.panel.toggle(ctx);
        }
    }

    /// Projets que la recherche garde, par nom.
    fn choices(&self) -> Vec<usize> {
        let name = |i: usize| &self.rows[i].project.name;
        let mut list = self.with_versions();
        list.retain(|&i| hub_core::documents::matches(name(i), &self.choosing.query));
        list.sort_by_cached_key(|&i| name(i).to_lowercase());
        list
    }

    /// Montre ou retire ces projets de la rangée.
    fn choose(&mut self, projects: &[usize], shown: bool) {
        let before = self.config.clone();
        for &i in projects {
            let file = &self.rows[i].project.file;
            if shown {
                self.config.latest_hidden.remove(file);
            } else {
                self.config.latest_hidden.insert(file.clone());
            }
        }
        self.save(before);
    }

    pub fn show_choosing(&mut self, ctx: &egui::Context) {
        let mut panel = std::mem::replace(&mut self.choosing.panel, Panel::new("rangee_versions"));
        let mut close = false;
        // Échap vide la recherche avant de fermer le panneau.
        if !self.choosing.query.is_empty() && panel.is_open() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.choosing.query.clear();
        }
        panel.show(ctx, large_area, |ui, bottom, opening| {
            close = widgets::panel_head(ui, "", t!("Dernières versions", "Latest versions"), &icons::CLOSE, t!("Fermer (Échap)", "Close (Esc)"));
            self.choice(ui, bottom, opening);
        });
        if close {
            panel.close(ctx);
        }
        self.choosing.panel = panel;
    }

    fn choice(&mut self, ui: &mut egui::Ui, bottom: f32, opening: bool) {
        const FIELD: f32 = 233.0;
        let mut asked: Option<(Vec<usize>, bool)> = None;
        let on = |l: &Library, i: usize| !l.config.latest_hidden.contains(&l.rows[i].project.file);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::GAP;
            let field = widgets::search_field(ui, &mut self.choosing.query, FIELD, t!("Rechercher un projet (Ctrl+F)", "Search a project (Ctrl+F)"));
            if ui.is_enabled() && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
                field.request_focus();
            }
            let list = self.choices();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (label, shown) in [(t!("Tout retirer", "Remove all"), false), (t!("Tout afficher", "Show all"), true)] {
                    let useful = list.iter().any(|&i| on(self, i) != shown);
                    if useful {
                        if widgets::plain(ui, label).clicked() {
                            asked = Some((list.clone(), shown));
                        }
                        continue;
                    }
                    let why = match (list.is_empty(), shown) {
                        (true, _) => t!("Aucun projet dans la liste", "No project in the list"),
                        (_, true) => t!("Déjà tous affichés", "Already all shown"),
                        (_, false) => t!("Déjà tous retirés", "Already all removed"),
                    };
                    unavailable(ui, label, why);
                }
            });
        });
        // Le choix n'a pas pu être retenu : il revient en arrière.
        if let Some(e) = &self.config_error {
            widgets::error(ui, e);
        }
        ui.add_space(theme::GAP_INSET);
        let list = self.choices();
        panel_scroll(ui, bottom, opening, |ui| {
            ui.spacing_mut().item_spacing.y = theme::GAP;
            if list.is_empty() {
                ui.label(RichText::new(t!("Aucun projet ne porte ce nom", "No project has this name")).color(theme::TEXT_MUTED()));
            }
            for i in list {
                let project = &self.rows[i].project;
                let image = self.infos.get(&project.file).and_then(|i| i.thumbnail.as_ref());
                let shown = on(self, i);
                if ui.push_id(&project.file, |ui| switch(ui, &project.name, image, project.kind(), shown)).inner {
                    asked = Some((vec![i], !shown));
                }
            }
        });
        if let Some((projects, shown)) = asked {
            self.choose(&projects, shown);
        }
    }
}

/// Bouton sans effet pour l'instant ; la bulle dit pourquoi.
fn unavailable(ui: &mut egui::Ui, label: &str, why: &str) {
    let resp = ui
        .scope(|ui| {
            // La couleur du texte le dit déjà : pas de voile en plus.
            ui.visuals_mut().disabled_alpha = 1.0;
            let text = RichText::new(label).color(theme::TEXT_DISABLED());
            let button = egui::Button::new(text).fill(egui::Color32::TRANSPARENT).stroke(Stroke::NONE).min_size(vec2(0.0, theme::ROW));
            ui.add_enabled(false, button)
        })
        .inner;
    widgets::disabled_border(ui.painter(), resp.rect);
    resp.on_disabled_hover_text(why);
}

/// Un projet et son interrupteur ; vrai au clic, n'importe où sur la ligne.
fn switch(ui: &mut egui::Ui, name: &str, image: Option<&egui::TextureHandle>, kind: hub_core::projects::Kind, on: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW_TALL), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, on, name));
    let t = ui.ctx().animate_bool_responsive(resp.id, on);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let border = if resp.hovered() { theme::TEXT_MUTED() } else { theme::BORDER() };
        p.rect(rect, theme::RADIUS, theme::SURFACE_HI(), Stroke::new(1.0, border), StrokeKind::Inside);
        let height = rect.height() - 2.0 * theme::GAP;
        let cover = Rect::from_min_size(rect.min + vec2(theme::GAP, theme::GAP), vec2(height / theme::GOLDEN, height));
        picture(p, cover, theme::RADIUS.into(), image, kind);
        let x = cover.right() + theme::GAP_INSET;
        // Place de l'interrupteur, à droite.
        let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), FontId::proportional(theme::BODY), theme::TEXT());
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.right() - 2.0 * theme::GAP_INSET - theme::ROW - x);
        let text = p.layout_job(job);
        p.galley(pos2(x, rect.center().y - text.size().y / 2.0), text, theme::TEXT());
        matiere::bascule(p, pos2(rect.right() - theme::GAP_INSET, rect.center().y), t, theme::ACCENT(), true);
        theme::focus_ring(p, &resp, rect, theme::RADIUS);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

#[cfg(test)]
mod tests {
    use super::super::{Info, Row};
    use super::*;
    use hub_core::projects::Project;
    use hub_core::vcs::{Place, Version};

    #[test]
    fn projets_choisis_retenus_et_recherche_par_nom() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.toml");
        let mut l = Library::with(Default::default(), Some(file.clone()), None);
        for name in ["Verger", "atelier", "Sans version", "Masqué"] {
            let file = std::path::PathBuf::from(format!("/p/{name}.uproject"));
            let version = Version { id: "1".into(), author: "A".into(), email: String::new(), message: "m".into(), date: std::time::SystemTime::now(), place: Place::Both };
            let versions = if name == "Sans version" { vec![] } else { vec![version] };
            l.infos.insert(file.clone(), Info { versions, ..Default::default() });
            l.rows.push(Row { project: Project { name: name.into(), file, engine_association: None, problem: None }, engine: Err(hub_core::Error::new("", "")) });
        }
        l.config.hidden.insert(l.rows[3].project.file.clone());
        assert_eq!(l.choices(), [1, 0], "par nom, sans les masqués ni ceux sans version");
        l.choosing.query = "verg".into();
        assert_eq!(l.choices(), [0]);
        l.choose(&[0, 1], false);
        l.choose(&[1], true);
        assert!(l.with_versions().contains(&0), "retiré, il reste dans le panneau");
        let saved = hub_core::config::Config::load(&file).unwrap().config;
        assert_eq!(saved.latest_hidden.into_iter().collect::<Vec<_>>(), [l.rows[0].project.file.clone()]);
        assert_eq!(l.latest(&l.with_versions()).iter().map(|(i, _)| *i).collect::<Vec<_>>(), [1]);
    }
}
