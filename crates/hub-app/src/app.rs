//! Fenêtre principale : fond, page affichée, navigation, réglages.

use std::path::PathBuf;

use eframe::egui::{self, Margin};

use crate::matiere::Matiere;
use crate::prefs::Prefs;
use crate::settings::SettingsPanel;
use crate::{sidebar, theme, titlebar, widgets};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Library,
}

impl Page {
    pub const ALL: [Page; 1] = [Page::Library];

    pub fn label(self) -> &'static str {
        match self {
            Page::Library => t!("Bibliothèque", "Library"),
        }
    }
}

pub struct App {
    page: Page,
    prefs: Prefs,
    /// Dernières préférences enregistrées, ou dont l'enregistrement a échoué (`save_error`).
    saved: Prefs,
    /// Affiché dans les réglages.
    save_error: Option<String>,
    /// `None` : dossier personnel introuvable, rien n'est enregistré.
    prefs_file: Option<PathBuf>,
    matiere: Matiere,
    settings: SettingsPanel,
}

impl App {
    pub fn new() -> App {
        let prefs_file = hub_core::paths::config_file().ok().map(|f| f.with_file_name("apparence.toml"));
        let prefs = prefs_file.as_deref().map(Prefs::load).unwrap_or_default();
        App { page: Page::Library, saved: prefs.clone(), prefs, save_error: None, prefs_file, matiere: Matiere::default(), settings: SettingsPanel::default() }
    }

    /// Seul endroit où la page change : la transition (flou, 300 ms) s'y branchera.
    fn go(&mut self, page: Page) {
        self.page = page;
    }

    fn write_prefs(&mut self) {
        self.save_error = self.prefs_file.as_deref().and_then(|f| self.prefs.save(f).err()).map(|e| format!("{e} ({})", e.detail));
    }

    fn save_prefs(&mut self) {
        if self.prefs == self.saved {
            return;
        }
        // Un échec n'est pas retenté à chaque image.
        self.saved = self.prefs.clone();
        self.write_prefs();
    }
}

impl eframe::App for App {
    /// Transparent : la matière et les coins arrondis sont peints par l'app.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.save_error.is_some() {
            self.write_prefs();
        } else {
            self.save_prefs();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let window = ui.max_rect();
        let ctx = ui.ctx().clone();
        titlebar::apply_system_frame(&ctx, self.prefs.system_frame);
        titlebar::set_mac_style(self.prefs.window_style == crate::prefs::WindowStyle::MacCustom);

        let corner = titlebar::window_corner(&ctx);
        self.matiere.update(&ctx, frame, &self.prefs.matiere);
        self.matiere.peindre(&ctx, ui.painter(), window, corner, &self.prefs.matiere);

        let margin = Margin { left: theme::CONTENT_LEFT_INSET, right: 32, top: 36, bottom: 32 };
        let bg = egui::Frame::new().corner_radius(corner).stroke(titlebar::window_stroke(&ctx)).inner_margin(margin);
        egui::CentralPanel::no_frame().frame(bg).show(ui, |ui| match self.page {
            Page::Library => {
                widgets::page_header(ui, crate::NAME, Page::Library.label());
                widgets::empty_state(ui, t!("Aucun projet", "No project"), t!("La recherche de projets arrive à la prochaine étape.", "Project search comes with the next step."));
            }
        });

        if let Some(page) = sidebar::pages(&ctx, window, self.page) {
            self.go(page);
        }
        if sidebar::gear(&ctx, window, self.settings.is_open()) {
            self.settings.toggle(&ctx);
        }
        self.settings.show(&ctx, &mut self.prefs, &self.matiere, self.save_error.as_deref());
        titlebar::show(&ctx, window);

        // Curseur en cours de glissement : une seule écriture, au relâchement.
        if !ctx.input(|i| i.pointer.any_down()) {
            self.save_prefs();
        }
    }
}
