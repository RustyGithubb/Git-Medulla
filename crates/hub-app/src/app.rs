//! Fenêtre principale : fond, page affichée, navigation, réglages.

use std::path::PathBuf;

use eframe::egui::{self, Margin};

use crate::library::Library;
use crate::matiere::Matiere;
use crate::prefs::Prefs;
use crate::settings::SettingsPanel;
use crate::transition::Transition;
use crate::{sidebar, theme, titlebar};

#[derive(Clone, PartialEq, Debug)]
pub enum Page {
    Library,
    /// Chemin du `.uproject`.
    Project(PathBuf),
    /// Lecteur : `.uproject` et document.
    Document {
        project: PathBuf,
        file: PathBuf,
    },
}

impl Page {
    /// Pages de la barre de navigation.
    pub const ALL: [Page; 1] = [Page::Library];

    pub fn label(&self) -> &'static str {
        match self {
            Page::Library => t!("Bibliothèque", "Library"),
            Page::Project(_) => t!("Projet", "Project"),
            Page::Document { .. } => t!("Document", "Document"),
        }
    }
}

pub struct App {
    page: Page,
    transition: Option<Transition>,
    prefs: Prefs,
    /// Dernières préférences enregistrées, ou dont l'enregistrement a échoué (`save_error`).
    saved: Prefs,
    /// Affiché dans les réglages.
    save_error: Option<String>,
    /// `None` : dossier personnel introuvable, rien n'est enregistré.
    prefs_file: Option<PathBuf>,
    matiere: Matiere,
    settings: SettingsPanel,
    library: Library,
}

impl App {
    pub fn new(ctx: &egui::Context) -> App {
        let prefs_file = hub_core::paths::config_file().ok().map(|f| f.with_file_name("apparence.toml"));
        let prefs = prefs_file.as_deref().map(Prefs::load).unwrap_or_default();
        App {
            page: Page::Library,
            transition: None,
            saved: prefs.clone(),
            prefs,
            save_error: None,
            prefs_file,
            matiere: Matiere::default(),
            settings: SettingsPanel::default(),
            library: Library::new(ctx),
        }
    }

    /// Seul endroit où un changement de page se demande.
    fn go(&mut self, ctx: &egui::Context, page: Page) {
        if page == self.page {
            return;
        }
        if let Page::Project(file) = &page {
            self.library.enter(ctx, file);
        }
        let full = [&self.page, &page].iter().any(|p| matches!(p, Page::Document { .. }));
        self.transition = Some(Transition::start(ctx, page, full));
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

        self.library.update(&ctx, frame);
        // Un menu ouvert se ferme avec Échap, sans quitter la page.
        let popup = egui::Popup::is_any_open(&ctx);
        if let Some(t) = &mut self.transition {
            if let Some(page) = t.step(&ctx) {
                self.page = page;
            }
            if t.done() {
                self.transition = None;
            }
        }

        let corner = titlebar::window_corner(&ctx);
        self.matiere.update(&ctx, frame, &self.prefs.matiere);
        self.matiere.peindre(&ctx, ui.painter(), window, corner, &self.prefs.matiere);

        let (left, right) = if window.width() < theme::NARROW_W { (theme::CONTENT_LEFT_NARROW, 16) } else { (theme::CONTENT_LEFT_INSET, 32) };
        let reading = matches!(self.page, Page::Document { .. });
        let margin =
            if reading { Margin { left: 16, right: 16, top: if self.prefs.system_frame { 8 } else { 36 }, bottom: 16 } } else { Margin { left, right, top: 36, bottom: 32 } };
        let bg = egui::Frame::new().corner_radius(corner).stroke(titlebar::window_stroke(&ctx)).inner_margin(margin);
        egui::CentralPanel::no_frame().frame(bg).show(ui, |ui| {
            if let Some(t) = &self.transition {
                ui.multiply_opacity(t.page_opacity());
            }
            let next = match &self.page {
                Page::Library => self.library.page(ui),
                Page::Project(file) => self.library.project_page(ui, file),
                Page::Document { project, file } => self.library.document_page(ui, project, file),
            };
            // Page en train de partir : elle ne relance rien.
            if let Some(page) = next.filter(|_| self.transition.as_ref().is_none_or(Transition::arrived)) {
                self.go(&ctx, page);
            }
        });
        if let Some(t) = &self.transition {
            let area = egui::Rect::from_min_max(window.min + egui::vec2(if t.full { 1.0 } else { f32::from(left) - 8.0 }, titlebar::HEIGHT), window.max);
            t.paint(ui.painter(), window, area.shrink2(egui::vec2(0.0, 1.0)));
        }

        // Le lecteur laisse toute la place au document.
        if !reading {
            if let Some(page) = sidebar::pages(&ctx, window, &self.page) {
                self.go(&ctx, page);
            }
            if sidebar::gear(&ctx, window, self.settings.is_open()) {
                self.settings.toggle(&ctx);
            }
        }
        self.settings.show(&ctx, &mut self.prefs, &self.matiere, &mut self.library, self.save_error.as_deref());
        titlebar::show(&ctx, window);
        // Après les réglages, qui se ferment aussi avec Échap.
        if self.page != Page::Library
            && !popup
            && !self.settings.is_open()
            && self.transition.as_ref().is_none_or(Transition::arrived)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            let page = match &self.page {
                Page::Document { project, file } => self.library.leave_document(project, file, true),
                Page::Project(file) => self.library.leave(file, true),
                Page::Library => Page::Library,
            };
            self.go(&ctx, page);
        }

        // Curseur en cours de glissement : une seule écriture, au relâchement.
        if !ctx.input(|i| i.pointer.any_down()) {
            self.save_prefs();
        }
    }
}
