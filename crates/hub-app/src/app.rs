//! Fenêtre principale : fond, page affichée, navigation, réglages.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Margin};
use hub_core::handoff::{Listener, Request};
use hub_core::projects::Kind;

use crate::account::Account;
use crate::library::Library;
use crate::matiere::Matiere;
use crate::prefs::Prefs;
use crate::settings::SettingsPanel;
use crate::transition::Transition;
use crate::update::{self, Updater};
use crate::{sidebar, theme, titlebar};

#[derive(Clone, PartialEq, Debug)]
pub enum Page {
    /// Écran de connexion, sans pilules.
    Login,
    /// Un onglet par sorte de projets.
    Library(Kind),
    /// Fichier qui désigne le projet.
    Project(PathBuf),
    /// Projet du compte GitHub, absent de cette machine : adresse du dépôt.
    Online(String),
    /// Lecteur : projet et document.
    Document { project: PathBuf, file: PathBuf },
}

impl Page {
    /// Pages de la barre de navigation. `unity` : cet onglet est montré.
    pub fn tabs(unity: bool) -> impl Iterator<Item = Page> {
        [Kind::Unreal, Kind::Unity, Kind::Plain].into_iter().filter(move |k| unity || *k != Kind::Unity).map(Page::Library)
    }

    pub fn label(&self) -> &'static str {
        match self {
            Page::Login => t!("Connexion", "Sign in"),
            Page::Library(Kind::Unreal) => t!("Projets Unreal Engine", "Unreal Engine Projects"),
            Page::Library(Kind::Unity) => t!("Projets Unity", "Unity Projects"),
            Page::Library(Kind::Plain) => t!("Projets", "Projects"),
            Page::Project(_) | Page::Online(_) => t!("Projet", "Project"),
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
    account: Account,
    /// Demandes du plugin Unreal ; `None` : dossier des réglages introuvable.
    listener: Option<Listener>,
    /// Demande en attente que l'app soit libre.
    request: Option<Request>,
    updater: Updater,
    /// Fermeture demandée pour redémarrer, et dernière fois où elle était encore en route.
    restart: Option<Instant>,
}

impl App {
    pub fn new(ctx: &egui::Context) -> App {
        let prefs_file = hub_core::paths::config_file().ok().map(|f| f.with_file_name("apparence.toml"));
        let prefs = prefs_file.as_deref().map(Prefs::load).unwrap_or_default();
        let mut library = Library::new(ctx);
        let account = Account::new(ctx);
        library.accounts = account.accounts();
        let settings = hub_core::paths::config_file().ok().and_then(|f| Some(f.parent()?.to_path_buf()));
        if let Some(dir) = &settings {
            show_cli(dir);
        }
        let notify = ctx.clone();
        let listener = settings.map(|dir| Listener::start(dir, move || notify.request_repaint()));
        App {
            page: if account.signed_in() || library.config().without_account { Page::Library(Kind::Unreal) } else { Page::Login },
            transition: None,
            saved: prefs.clone(),
            prefs,
            save_error: None,
            prefs_file,
            matiere: Matiere::default(),
            settings: SettingsPanel::default(),
            library,
            account,
            listener,
            request: None,
            updater: Updater::start(ctx),
            restart: None,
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
        if let Page::Online(address) = &page {
            self.library.enter_online(address);
        }
        let full = [&self.page, &page].iter().any(|p| matches!(p, Page::Document { .. } | Page::Login));
        self.transition = Some(Transition::start(ctx, page, full));
    }

    /// Demande du plugin Unreal, reçue par `logic` : va sur la page du projet.
    fn answer(&mut self, ctx: &egui::Context) {
        // Un texte en cours d'écriture, un réglage ou la connexion passent avant.
        let taken =
            self.page == Page::Login || self.transition.is_some() || self.settings.is_open() || self.account.is_open() || self.library.cloning_open() || self.library.dialog_open();
        if taken || self.request.as_ref().is_none_or(|r| !self.library.can_show(&r.project)) {
            return;
        }
        let Some(request) = self.request.take() else { return };
        let page = match &request.document {
            Some(file) => self.library.open_document(&request.project, file),
            None => None,
        };
        // La page du projet se prépare d'abord : c'est là que ramène Échap.
        self.library.enter(ctx, &request.project);
        self.go(ctx, page.unwrap_or_else(|| Page::Project(request.project.clone())));
        self.library.show_request(ctx, &request);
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

/// Dit au plugin Unreal où est `hub-cli`, à côté de l'app. Sans lui, le plugin l'explique.
fn show_cli(settings: &Path) {
    let name = if cfg!(windows) { "hub-cli.exe" } else { "hub-cli" };
    let Some(cli) = std::env::current_exe().ok().map(|f| f.with_file_name(name)).filter(|f| f.is_file()) else { return };
    let (file, text) = (settings.join("hub-cli.txt"), cli.to_string_lossy());
    if std::fs::read(&file).ok().as_deref() != Some(text.as_bytes()) {
        let _ = hub_core::paths::write_atomic(&file, text.as_bytes());
    }
}

impl eframe::App for App {
    /// Appelé même quand la fenêtre est réduite, au contraire de `ui`.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(request) = self.listener.as_ref().and_then(Listener::next) {
            self.request = Some(request);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    /// Transparent : la matière et les coins arrondis sont peints par l'app.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.restart.is_some() {
            update::reopen();
        }
        self.library.stop();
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

        // Lu avant : la fin d'un enregistrement ferme l'app dans la même image.
        let leaving = self.library.leaving();
        self.library.update(&ctx, frame);
        self.updater.update();
        if std::mem::take(&mut self.updater.restart) {
            self.restart = Some(Instant::now());
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if leaving || self.library.leaving() {
            self.restart = self.restart.map(|_| Instant::now());
        } else if self.restart.is_some_and(|t| t.elapsed() > Duration::from_secs(2)) {
            // Fermeture annulée par l'utilisateur : la prochaine sera une vraie.
            self.restart = None;
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.library.hold_quit(&ctx) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        } else if self.library.may_quit() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.account.update(&ctx, &mut self.library);
        // Un menu ouvert, ou une fenêtre de question, se ferme avec Échap, sans quitter la page.
        let dialog = self.library.dialog_open();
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

        let scene = match &self.page {
            Page::Project(file) => Some(file.as_path()),
            Page::Online(address) => Some(Path::new(address)),
            _ => None,
        };
        if let Some(file) = scene {
            self.library.paint_scene(ui.painter(), window, corner, file, self.transition.as_ref().map_or(1.0, Transition::page_opacity));
        } else if matches!(self.page, Page::Library(_)) {
            self.library.paint_hover(ui.painter(), window, corner, self.transition.as_ref().map_or(1.0, Transition::page_opacity));
        }

        let left = theme::CONTENT_LEFT as i8;
        let reading = matches!(self.page, Page::Document { .. });
        let login = self.page == Page::Login;
        let margin = if login {
            Margin { left: 16, right: 16, top: 36, bottom: 16 }
        } else if reading {
            Margin { left: 16, right: 16, top: if self.prefs.system_frame { 8 } else { 36 }, bottom: 16 }
        } else {
            // La zone défilante garde 4 px en haut et en bas pour l'anneau de focus.
            Margin { left, right: theme::EDGE as i8, top: theme::CONTENT_TOP as i8 - 4, bottom: theme::EDGE as i8 - 4 }
        };
        let bg = egui::Frame::new().corner_radius(corner).stroke(titlebar::window_stroke(&ctx)).inner_margin(margin);
        egui::CentralPanel::no_frame().frame(bg).show(ui, |ui| {
            if let Some(t) = &self.transition {
                ui.multiply_opacity(t.page_opacity());
            }
            let next = match &self.page {
                Page::Login => self.account.login_page(ui, &mut self.library).then_some(Page::Library(Kind::Unreal)),
                Page::Library(kind) => self.library.page(ui, *kind),
                Page::Project(file) => self.library.project_page(ui, file),
                Page::Online(address) => self.library.online_page(ui, address),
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
        if !reading && !login {
            if self.account.pill(&ctx, window) || std::mem::take(&mut self.library.wants_account) {
                self.account.toggle(&ctx);
            }
            if let Some(page) = sidebar::pages(&ctx, window, &self.page, self.library.tab(), self.library.config().unity) {
                self.go(&ctx, page);
            }
            if sidebar::gear(&ctx, window, self.settings.is_open(), self.updater.waiting()) {
                self.settings.toggle(&ctx);
            }
        }
        self.settings.show(&ctx, &mut self.prefs, &self.matiere, &mut self.library, &mut self.updater, self.save_error.as_deref());
        // L'onglet affiché vient d'être retiré dans les réglages.
        if self.page == Page::Library(Kind::Unity) && !self.library.config().unity && self.transition.is_none() {
            self.go(&ctx, Page::Library(Kind::Unreal));
        }
        self.answer(&ctx);
        if let Some(page) = self.library.show_cloning(&ctx) {
            self.go(&ctx, page);
        }
        if let Some(page) = self.library.going.take() {
            self.go(&ctx, page);
        }
        self.library.show_writing(&ctx);
        self.library.show_filing(&ctx);
        self.library.show_history(&ctx);
        self.library.show_board(&ctx);
        self.library.show_receiving(&ctx);
        self.library.show_sending(&ctx);
        self.library.show_configuring(&ctx);
        self.library.show_reserving(&ctx);
        self.library.show_plugging(&ctx);
        self.library.show_choosing(&ctx);
        if let Some(page) = self.library.show_more(&ctx) {
            self.go(&ctx, page);
        }
        if self.account.show(&ctx, &mut self.library) {
            self.go(&ctx, Page::Login);
        }
        titlebar::show(&ctx, window);
        // Après les réglages, qui se ferment aussi avec Échap.
        if !matches!(self.page, Page::Library(_) | Page::Login)
            && !popup
            && !self.settings.is_open()
            && !self.account.is_open()
            && !self.library.cloning_open()
            && !self.library.history_open()
            && !self.library.tasks_open()
            && !self.library.receiving_open()
            && !self.library.sending_open()
            && !self.library.configuring_open()
            && !self.library.reserving_open()
            && !self.library.plugging_open()
            && !dialog
            && self.transition.as_ref().is_none_or(Transition::arrived)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            let page = match &self.page {
                Page::Document { project, file } => self.library.leave_document(project, file, true),
                Page::Project(file) => self.library.leave(file, true),
                Page::Online(address) => self.library.leave(Path::new(address), true),
                Page::Library(_) | Page::Login => return,
            };
            self.go(&ctx, page);
        }

        // Curseur en cours de glissement : une seule écriture, au relâchement.
        if !ctx.input(|i| i.pointer.any_down()) {
            self.save_prefs();
        }
    }
}
