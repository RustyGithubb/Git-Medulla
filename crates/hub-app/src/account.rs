//! Compte GitHub, comme dans WorkTable : pilule avec l'avatar, écran de connexion, panneau Compte.

mod server;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, FontId, Key, Modifiers, Painter, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, vec2};
use hub_core::accounts::Accounts;
use hub_core::github::{self, Code, Failure, Github, Kind};

use crate::jobs::{self, Job, Poll};
use crate::library::Library;
use crate::overlay::{Panel, overlay_frame, panel_scroll};
use crate::{icons, sidebar, theme, widgets};

/// Largeur du bloc de connexion.
const LOGIN_W: f32 = 377.0;
/// Rayon de l'avatar du panneau, comme dans WorkTable.
const AVATAR_R: f32 = 48.0;
/// Apparition du bloc de connexion.
const APPEAR_S: f32 = 0.25;
/// « Connecté », avec l'avatar, avant de passer à la bibliothèque.
const WELCOME: Duration = Duration::from_millis(1200);
/// Deux fois la taille à l'écran, pour les écrans denses.
const AVATAR: (u32, u32) = (208, 208);

type Picture = Option<egui::ColorImage>;
type Signed = Result<(github::Account, Picture), Failure>;

enum Login {
    Welcome,
    /// `code` : reçu, à saisir sur GitHub.
    Waiting {
        events: Receiver<Event>,
        cancel: Arc<AtomicBool>,
        code: Option<Code>,
        copied: Option<Instant>,
    },
    Failed(Failure),
    Done(Instant),
}

enum Event {
    Code(Code),
    Done(Box<Signed>),
}

impl Drop for Login {
    fn drop(&mut self) {
        if let Login::Waiting { cancel, .. } = self {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

pub struct Account {
    /// `None` : dossier personnel introuvable.
    github: Option<Arc<Github>>,
    account: Option<github::Account>,
    avatar: Option<egui::TextureHandle>,
    /// Relecture du profil au lancement.
    refresh: Option<Job<Signed>>,
    /// Dernier échec : hors ligne, session à refaire, coffre fermé.
    problem: Option<Failure>,
    login: Login,
    shown: Option<Instant>,
    panel: Panel,
    /// « Se déconnecter » attend sa confirmation ; vrai une seule image : focus à donner à « Annuler ».
    confirm: Option<bool>,
    leaving: Option<Job<Result<(), Failure>>>,
    /// Jeton effacé pendant cette session.
    erased: bool,
    /// Nom et e-mail en cours de saisie, enregistrés en quittant le champ.
    signature: hub_core::config::Signature,
    server: server::MyServer,
}

fn picture(github: &Github) -> Picture {
    jobs::thumbnail(&github.avatar_file(), AVATAR)
}

impl Account {
    pub fn new(ctx: &egui::Context) -> Account {
        let mut a = Account::with(Github::new().ok().map(Arc::new));
        a.server = server::MyServer::new(ctx);
        if let Some(github) = a.github.clone()
            && let Some(account) = github.account()
        {
            // Petite image locale : prête dès la première image.
            a.set_picture(ctx, picture(&github));
            a.account = Some(account);
            a.refresh = Some(Job::start(ctx, move || github.refresh().map(|account| (account, picture(&github)))));
        }
        a
    }

    fn with(github: Option<Arc<Github>>) -> Account {
        Account {
            github,
            account: None,
            avatar: None,
            refresh: None,
            problem: None,
            login: Login::Welcome,
            shown: None,
            panel: Panel::new("compte"),
            confirm: None,
            leaving: None,
            erased: false,
            signature: Default::default(),
            server: server::MyServer::with(None),
        }
    }

    pub fn accounts(&self) -> Accounts {
        Accounts { github: self.github.clone(), forgejo: self.server.forgejo.clone() }
    }

    pub fn signed_in(&self) -> bool {
        self.account.is_some()
    }

    pub fn is_open(&self) -> bool {
        self.panel.is_open()
    }

    fn set_picture(&mut self, ctx: &egui::Context, image: Picture) {
        self.avatar = image.map(|i| ctx.load_texture("avatar", i, egui::TextureOptions::LINEAR));
    }

    /// Relève les travaux terminés, à chaque image.
    pub fn update(&mut self, ctx: &egui::Context, library: &mut Library) {
        if let Some(job) = &self.refresh {
            match job.poll() {
                Poll::Waiting => {}
                Poll::Done(Ok((account, image))) => {
                    self.account = Some(account);
                    self.set_picture(ctx, image);
                    (self.problem, self.refresh) = (None, None);
                }
                Poll::Done(Err(e)) => (self.problem, self.refresh) = (Some(e), None),
                Poll::Lost => self.refresh = None,
            }
        }
        if let Some(job) = &self.leaving {
            match job.poll() {
                Poll::Waiting => {}
                Poll::Done(Ok(())) => {
                    let old = self.account.take();
                    library.change(|c| forget_signature(c, old.as_ref()));
                    self.signature = library.config().signature.clone();
                    (self.account, self.avatar, self.problem, self.leaving) = (None, None, None, None);
                    self.erased = true;
                    // Déconnexion voulue : l'écran de connexion ne s'impose pas au prochain lancement.
                    library.change(|c| c.without_account = true);
                    library.account_changed();
                }
                Poll::Done(Err(e)) => (self.problem, self.leaving) = (Some(e), None),
                Poll::Lost => self.leaving = None,
            }
        }
        self.poll_login(ctx, library);
        self.server.update(ctx, library);
    }

    fn poll_login(&mut self, ctx: &egui::Context, library: &mut Library) {
        let Login::Waiting { events, code, .. } = &mut self.login else { return };
        let done = match events.try_recv() {
            Ok(Event::Code(c)) => {
                *code = Some(c);
                return;
            }
            Ok(Event::Done(done)) => *done,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                let error = hub_core::Error::new(t!("La connexion s'est arrêtée. Recommence.", "Sign-in stopped. Try again."), "fil arrêté");
                Err(Failure { kind: Kind::Other, error })
            }
        };
        match done {
            Ok((account, image)) => {
                library.account_changed();
                let old = self.account.take();
                library.change(|c| {
                    c.without_account = false;
                    forget_signature(c, old.as_ref());
                    // Ce que l'utilisateur a déjà saisi reste.
                    if c.signature.name.trim().is_empty() {
                        c.signature.name = account.display_name().to_owned();
                    }
                    if c.signature.email.trim().is_empty() {
                        c.signature.email = account.private_email();
                    }
                });
                self.set_picture(ctx, image);
                self.account = Some(account);
                (self.problem, self.refresh, self.erased) = (None, None, false);
                self.login = Login::Done(Instant::now());
            }
            Err(e) => self.login = Login::Failed(e),
        }
    }

    fn connect(&mut self, ctx: &egui::Context) {
        let Some(github) = self.github.clone() else {
            let error = hub_core::Error::new(t!("Dossier personnel introuvable. Vérifie ta session.", "Home folder not found. Check your session."), "ProjectDirs::from");
            self.login = Login::Failed(Failure { kind: Kind::Other, error });
            return;
        };
        let (tx, events) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (stop, ctx) = (cancel.clone(), ctx.clone());
        std::thread::spawn(move || {
            let done = github.connect(&stop, |code| {
                let _ = tx.send(Event::Code(code));
                ctx.request_repaint();
            });
            let _ = tx.send(Event::Done(Box::new(done.map(|account| (account, picture(&github))))));
            ctx.request_repaint();
        });
        self.login = Login::Waiting { events, cancel, code: None, copied: None };
    }

    // --- Pilule

    /// Vrai au clic.
    pub fn pill(&self, ctx: &egui::Context, window: Rect) -> bool {
        sidebar::account(ctx, window, self.is_open(), self.account.as_ref().map(github::Account::display_name), |p, c, r| self.paint(p, c, r))
    }

    /// Avatar rond ; sinon les initiales ; sans compte, une silhouette.
    fn paint(&self, p: &Painter, center: Pos2, radius: f32) {
        let rect = Rect::from_center_size(center, vec2(2.0 * radius, 2.0 * radius));
        match (&self.account, &self.avatar) {
            (Some(_), Some(t)) => {
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                p.add(egui::epaint::RectShape::filled(rect, CornerRadius::same(radius as u8), Color32::WHITE).with_texture(t.id(), uv));
            }
            (Some(a), None) => {
                p.circle(center, radius, theme::SURFACE_HI(), Stroke::new(1.0, theme::CONTROL_BORDER()));
                p.text(center, egui::Align2::CENTER_CENTER, initials(a), theme::title_font(radius * 0.66), theme::TEXT());
            }
            (None, _) => icons::paint(p, Rect::from_center_size(center, vec2(radius, radius) * 0.86), &icons::PERSON, theme::TEXT_MUTED()),
        }
    }

    fn picture(&self, ui: &mut egui::Ui, radius: f32) {
        let (rect, resp) = ui.allocate_exact_size(vec2(2.0 * radius, 2.0 * radius), Sense::hover());
        if let Some(a) = &self.account {
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, t!(format!("Avatar de {}", a.display_name()), format!("{}'s avatar", a.display_name()))));
        } else {
            ui.painter().circle(rect.center(), radius, theme::SURFACE_HI(), Stroke::new(1.0, theme::CONTROL_BORDER()));
        }
        self.paint(ui.painter(), rect.center(), radius);
    }

    // --- Écran de connexion

    /// Vrai quand l'écran a fini : connecté, ou « Continuer sans compte ».
    pub fn login_page(&mut self, ui: &mut egui::Ui, library: &mut Library) -> bool {
        let ctx = ui.ctx().clone();
        let narrow = ui.available_width() < theme::NARROW_W;
        let margin = if narrow { theme::GAP_INSET } else { theme::GAP_PART };
        let shown = *self.shown.get_or_insert_with(Instant::now);
        let k = (shown.elapsed().as_secs_f32() / APPEAR_S).min(1.0);
        let k = k * k * (3.0 - 2.0 * k);
        if k < 1.0 {
            ctx.request_repaint();
        }
        let mut leave = false;
        // Centré d'après la hauteur de l'image précédente ; défile si la fenêtre est basse.
        let key = egui::Id::unique("connexion_hauteur");
        let height = ctx.data(|d| d.get_temp::<f32>(key)).unwrap_or(360.0);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.multiply_opacity(k);
            ui.add_space(((ui.available_height() - height) / 2.0).max(0.0) + theme::GAP_INSET * (1.0 - k));
            ui.vertical_centered(|ui| {
                let width = LOGIN_W.min(ui.available_width() - 2.0 * margin - 8.0);
                ui.set_max_width(width + 2.0 * margin + 2.0);
                let frame = overlay_frame().inner_margin(margin).show(ui, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = if narrow { theme::GAP } else { theme::GAP_INSET };
                    ui.vertical_centered(|ui| leave = self.login_box(ui, width, library));
                });
                let h = frame.response.rect.height();
                if (h - height).abs() > 0.5 {
                    ctx.data_mut(|d| d.insert_temp(key, h));
                    ctx.request_repaint();
                }
            });
            widgets::scroll_to_focus(ui);
        });
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            match self.login {
                Login::Waiting { .. } | Login::Failed(_) => self.login = Login::Welcome,
                // Ouvert depuis le panneau Compte : retour.
                Login::Welcome => leave |= self.signed_in() || library.config().without_account,
                Login::Done(_) => {}
            }
        }
        leave |= matches!(self.login, Login::Done(at) if at.elapsed() >= WELCOME);
        leave
    }

    fn login_box(&mut self, ui: &mut egui::Ui, width: f32, library: &mut Library) -> bool {
        let ctx = ui.ctx().clone();
        let (big, small) = (vec2(width, theme::ROW_TALL), vec2(width, theme::ROW));
        let title = |ui: &mut egui::Ui, text: &str, size: f32| ui.label(RichText::new(text).font(theme::title_font(size)));
        let mut connect = false;
        let mut cancel = false;
        match &mut self.login {
            Login::Welcome => {
                title(ui, t!("Bienvenue", "Welcome"), theme::PAGE);
                connect = widgets::wide_button(ui, Some(&icons::PERSON), t!("Se connecter avec GitHub", "Sign in with GitHub"), true, big).clicked();
                access(ui);
            }
            Login::Waiting { code: None, .. } => {
                title(ui, t!("Connexion", "Sign in"), theme::PANEL);
                busy(ui, t!("Demande d'un code à GitHub…", "Asking GitHub for a code…"));
                cancel = true;
            }
            Login::Waiting { code: Some(code), copied, .. } => {
                title(ui, t!("Saisis ce code sur GitHub", "Enter this code on GitHub"), theme::PANEL);
                code_cells(ui, &code.text);
                let recent = copied.is_some_and(|t| t.elapsed() < Duration::from_secs(2));
                let (icon, label) = if recent { (&icons::CHECK, t!("Code copié", "Code copied")) } else { (&icons::COPY, t!("Copier le code", "Copy the code")) };
                if widgets::wide_button(ui, Some(icon), label, false, small).clicked() {
                    ctx.copy_text(code.text.clone());
                    *copied = Some(Instant::now());
                }
                if widgets::wide_button(ui, Some(&icons::ELSEWHERE), t!("Ouvrir le navigateur", "Open the browser"), true, big).clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(github::CODE_PAGE));
                }
                ui.label(RichText::new(github::CODE_PAGE.trim_start_matches("https://")).monospace());
                let left = code.expires.saturating_duration_since(Instant::now()).as_secs();
                let (m, s) = (left / 60, left % 60);
                busy(ui, &t!(format!("En attente… {m}:{s:02}"), format!("Waiting… {m}:{s:02}")));
                access(ui);
                ctx.request_repaint_after(Duration::from_millis(500));
                cancel = true;
            }
            Login::Failed(e) => {
                title(ui, t!("Connexion", "Sign in"), theme::PANEL);
                let (color, head, text, retry) = explain(e);
                left(ui, |ui| {
                    widgets::banner(ui, &icons::WARNING, color, head, text, |_| {});
                    if matches!(e.kind, Kind::Vault | Kind::Other) {
                        widgets::error_detail(ui, &e.error);
                    }
                });
                connect = e.kind != Kind::NotConfigured && widgets::wide_button(ui, Some(&icons::REFRESH), retry, true, big).clicked();
            }
            Login::Done(_) => {
                self.picture(ui, 52.0);
                let (name, login) = self.account.as_ref().map(|a| (a.display_name(), a.login.as_str())).unwrap_or_default();
                title(ui, name, theme::PAGE);
                ui.label(RichText::new(login).color(theme::TEXT_MUTED()));
                centered_row(ui, "connecte", |ui| {
                    icons::show(ui, &icons::CHECK, 16.0, theme::TEXT());
                    ui.label(RichText::new(t!("Connecté", "Signed in")).font(theme::title_font(theme::BODY)));
                });
                ctx.request_repaint();
                return false;
            }
        }
        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0, theme::BORDER()));
        ui.add_space(ui.spacing().item_spacing.y);
        if connect {
            self.connect(&ctx);
        } else if cancel {
            if widgets::wide_button(ui, None, t!("Annuler", "Cancel"), false, small).clicked() {
                self.login = Login::Welcome;
            }
        } else if self.signed_in() {
            // Session à refaire : le compte reste.
            return widgets::wide_button(ui, None, t!("Retour", "Back"), false, small).clicked();
        } else if widgets::wide_button(ui, None, t!("Continuer sans compte", "Continue without an account"), false, small).clicked() {
            library.change(|c| c.without_account = true);
            return true;
        }
        false
    }

    // --- Panneau Compte

    pub fn toggle(&mut self, ctx: &egui::Context) {
        (self.confirm, self.erased) = (None, false);
        self.panel.toggle(ctx);
        self.server.toggled(ctx, self.panel.is_open());
        // Une session perdue depuis le lancement se découvre ici, avec « Reconnecter ».
        if self.is_open()
            && self.signed_in()
            && self.refresh.is_none()
            && self.leaving.is_none()
            && let Some(github) = self.github.clone()
        {
            self.refresh = Some(Job::start(ctx, move || github.refresh().map(|account| (account, picture(&github)))));
        }
    }

    /// Vrai s'il faut passer à l'écran de connexion.
    pub fn show(&mut self, ctx: &egui::Context, library: &mut Library) -> bool {
        let area = |screen: Rect| {
            let width = 640.0_f32.min(screen.width() - 40.0);
            Rect::from_center_size(screen.center(), vec2(width, screen.height() * 0.68))
        };
        let mut login = false;
        let narrow = ctx.content_rect().width() < theme::NARROW_W;
        let mut panel = std::mem::replace(&mut self.panel, Panel::new("compte"));
        let was_open = panel.is_open();
        panel.show(ctx, area, |ui, bottom, opening| {
            if opening {
                self.signature = library.config().signature.clone();
            }
            if !narrow {
                login = self.panel_head(ui);
            }
            panel_scroll(ui, bottom, opening, |ui| {
                if narrow {
                    login = self.panel_head(ui);
                }
                self.panel_body(ui, library);
            });
        });
        // Fermé en pleine saisie : le champ n'annonce pas qu'il perd le focus.
        if was_open && !panel.is_open() {
            self.save_signature(library);
        }
        if login {
            panel.close(ctx);
            // Session à refaire : l'accord a déjà été expliqué.
            self.login = Login::Welcome;
            self.shown = None;
            if self.signed_in() {
                self.connect(ctx);
            }
        }
        self.panel = panel;
        login
    }

    fn panel_head(&mut self, ui: &mut egui::Ui) -> bool {
        let mut login = false;
        ui.vertical_centered(|ui| {
            // Liseré du rond, sinon coupé par la zone défilante.
            ui.add_space(1.0); // hors échelle : place du liseré
            self.picture(ui, AVATAR_R);
            ui.add_space(theme::GAP_ICON);
            let name = self.account.as_ref().map_or(t!("Non connecté", "Not signed in"), github::Account::display_name);
            ui.label(RichText::new(name).font(theme::title_font(theme::PANEL)));
            let Some(a) = &self.account else {
                login = widgets::primary(ui, t!("Se connecter avec GitHub", "Sign in with GitHub"), true).clicked();
                return;
            };
            ui.label(RichText::new(&a.login).color(theme::TEXT_MUTED()));
            ui.add_space(theme::GAP_ICON);
            let leave = t!("Se déconnecter", "Sign out");
            if self.leaving.is_some() {
                busy(ui, t!("Déconnexion…", "Signing out…"));
            } else if let Some(first) = self.confirm {
                ui.label(t!("Le jeton sera effacé de cette machine ; tes fichiers restent.", "The token will be erased from this computer; your files stay."));
                let mut keep = None;
                centered_row(ui, "deconnexion", |ui| {
                    if widgets::plain(ui, leave).clicked() {
                        keep = Some(false);
                    }
                    let cancel = widgets::plain(ui, t!("Annuler", "Cancel"));
                    if first {
                        cancel.request_focus();
                    }
                    if cancel.clicked() {
                        keep = Some(true);
                    }
                });
                self.confirm = if keep.is_some() { None } else { Some(false) };
                if keep == Some(false)
                    && let Some(github) = self.github.clone()
                {
                    // Une relecture en cours ferait revenir le compte.
                    self.refresh = None;
                    self.leaving = Some(Job::start(ui.ctx(), move || github.disconnect()));
                }
            } else {
                let lost = self.problem.as_ref().is_some_and(|p| p.kind == Kind::SignedOut);
                centered_row(ui, "compte_actions", |ui| {
                    login = lost && widgets::primary(ui, t!("Reconnecter", "Sign in again"), true).clicked();
                    if widgets::plain(ui, leave).clicked() {
                        self.confirm = Some(true);
                    }
                });
            }
        });
        login
    }

    fn panel_body(&mut self, ui: &mut egui::Ui, library: &mut Library) {
        let info = theme::CONTROL_BORDER();
        if let Some(p) = &self.problem {
            match p.kind {
                Kind::SignedOut => widgets::banner(ui, &icons::WARNING, theme::DANGER(), t!("Session à refaire", "Sign in again"), "", |_| {}),
                Kind::Offline => widgets::banner(ui, &icons::CLOUD, info, t!("Hors ligne", "Offline"), "", |_| {}),
                _ => widgets::error(ui, &p.error),
            }
        }
        if self.erased {
            let text = t!("Pour retirer aussi l'accès côté GitHub, ouvre la page de l'app, puis « Revoke ».", "To also remove access on GitHub, open the app page, then “Revoke”.");
            widgets::banner(ui, &icons::CHECK, info, t!("Jeton effacé de cette machine", "Token erased from this computer"), text, |ui| {
                ui.add_space(theme::GAP_INSET - theme::GAP_ICON);
                if let Some(github) = &self.github
                    && widgets::plain(ui, t!("Ouvrir cette page", "Open this page")).clicked()
                {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(github.revoke_page()));
                }
            });
        }

        let main = self.account.is_some() && self.problem.as_ref().is_none_or(|p| p.kind != Kind::SignedOut);
        self.server.show(ui, main);
        crate::settings::group(ui, t!("Signature des versions", "Version signature"), |ui| {
            let hint = t!("Visible par toute personne qui lit le dépôt", "Visible to anyone who can read the repository");
            ui.label(RichText::new(hint).size(theme::DETAIL).color(theme::TEXT_MUTED()));
            let mut save = false;
            for (label, value) in [(t!("Nom", "Name"), &mut self.signature.name), (t!("E-mail", "Email"), &mut self.signature.email)] {
                let resp = ui
                    .horizontal(|ui| {
                        // Noms dans une colonne, champs alignés à côté.
                        let name = ui
                            .allocate_ui_with_layout(vec2(theme::GAP_VOID, theme::ROW), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.set_min_width(theme::GAP_VOID);
                                ui.label(label)
                            })
                            .inner;
                        let edit = egui::TextEdit::singleline(value).align(egui::Align2::LEFT_CENTER).margin(egui::Margin::symmetric(13, 8));
                        ui.add_sized([ui.available_width(), theme::ROW], edit).labelled_by(name.id)
                    })
                    .inner;
                if self.account.is_some() && value.trim().is_empty() {
                    ui.painter().rect_stroke(resp.rect, theme::RADIUS, Stroke::new(1.0, theme::DANGER()), StrokeKind::Inside);
                }
                theme::focus_ring(ui.painter(), &resp, resp.rect, theme::RADIUS);
                save |= resp.lost_focus();
            }
            if save {
                self.save_signature(library);
            }
            let s = &self.signature;
            if self.account.is_some() && (s.name.trim().is_empty() || s.email.trim().is_empty()) {
                ui.label(RichText::new(t!("Nom ou e-mail manquant : impossible d'envoyer.", "Missing name or email: sending is impossible.")).color(theme::DANGER()));
            }
        });
    }

    fn save_signature(&mut self, library: &mut Library) {
        let clean = |s: &str| s.trim().to_owned();
        let signature = hub_core::config::Signature { name: clean(&self.signature.name), email: clean(&self.signature.email) };
        library.change(|c| c.signature = signature.clone());
        self.signature = signature;
    }
}

/// Retire la signature remplie d'après `old` : le compte suivant ne doit pas signer à sa place.
/// Ce que l'utilisateur a saisi lui-même reste.
fn forget_signature(c: &mut hub_core::config::Config, old: Option<&github::Account>) {
    let Some(old) = old else { return };
    if c.signature.name == old.display_name() {
        c.signature.name.clear();
    }
    if c.signature.email == old.private_email() {
        c.signature.email.clear();
    }
}

/// Première lettre des deux premiers mots du nom, sinon les deux premières de l'identifiant.
fn initials(a: &github::Account) -> String {
    let first = |w: &str| w.chars().next();
    let words: Vec<char> = a.display_name().split_whitespace().filter_map(first).take(2).collect();
    let letters = if words.len() == 2 { words } else { a.display_name().chars().take(2).collect() };
    letters.into_iter().flat_map(char::to_uppercase).collect()
}

/// Couleur, titre, explication et bouton d'un échec de connexion.
fn explain(e: &Failure) -> (Color32, &'static str, &str, &'static str) {
    let again = t!("Recommencer", "Start again");
    let info = theme::CONTROL_BORDER();
    match e.kind {
        Kind::CodeExpired => {
            let text = t!("Un code vaut 15 minutes. Rien n'a été autorisé.", "A code lasts 15 minutes. Nothing was allowed.");
            (info, t!("Ce code a expiré", "This code has expired"), text, t!("Obtenir un nouveau code", "Get a new code"))
        }
        Kind::Refused => {
            let text = t!("Tu as refusé sur GitHub : Git Medulla n'a accès à rien.", "You refused on GitHub: Git Medulla has no access.");
            (theme::DANGER(), t!("Autorisation refusée", "Access refused"), text, again)
        }
        Kind::Offline => {
            let text = t!(
                "La connexion demande le réseau. Sans compte, la bibliothèque et la lecture marchent.",
                "Signing in needs the network. The library and readers work without an account."
            );
            (info, t!("Hors ligne", "Offline"), text, t!("Réessayer", "Try again"))
        }
        Kind::Vault => {
            let text = t!(
                "Ouvre le gestionnaire d'identification (Windows, KDE ou GNOME), puis recommence. Le jeton n'a été gardé nulle part.",
                "Open the credential manager (Windows, KDE or GNOME), then start again. The token was not kept anywhere."
            );
            (theme::DANGER(), t!("Coffre du système indisponible", "System vault unavailable"), text, again)
        }
        _ => (theme::DANGER(), t!("Connexion impossible", "Could not sign in"), &e.error.message, again),
    }
}

fn busy(ui: &mut egui::Ui, text: &str) {
    centered_row(ui, text, |ui| {
        ui.add(egui::Spinner::new().size(theme::ICON));
        ui.label(RichText::new(text).font(theme::title_font(theme::BODY)));
    });
}

/// Portée de l'accord donné à GitHub, dite avant de l'accepter.
fn access(ui: &mut egui::Ui) {
    let text = t!("Accès à tous tes dépôts, lecture et écriture", "Access to all your repositories, read and write");
    let more =
        t!("Les tiens et ceux où tu es contributeur. Git Medulla ne voit jamais ton mot de passe.", "Yours and those you contribute to. Git Medulla never sees your password.");
    ui.label(RichText::new(text).size(theme::DETAIL).color(theme::ACCENT())).on_hover_text(more);
}

fn left(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui)) {
    ui.with_layout(egui::Layout::top_down(egui::Align::Min), body);
}

/// Ligne centrée, d'après sa largeur à l'image précédente.
fn centered_row(ui: &mut egui::Ui, id: &str, body: impl FnOnce(&mut egui::Ui)) {
    let key = ui.scope_id().with((id, "largeur"));
    let width = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.0);
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
        let w = ui.horizontal(body).response.rect.width();
        if (w - width).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(key, w));
            ui.ctx().request_repaint();
        }
    });
}

/// Une case par lettre, un tiret au milieu.
fn code_cells(ui: &mut egui::Ui, code: &str) {
    const CELL: egui::Vec2 = vec2(theme::ROW, theme::ROW_TALL);
    const GAP: f32 = theme::GAP_TIGHT;
    let width = |c: char| if c == '-' { theme::ICON } else { CELL.x };
    let total = code.chars().map(|c| width(c) + GAP).sum::<f32>() - GAP;
    let (rect, resp) = ui.allocate_exact_size(vec2(total.max(0.0), CELL.y), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Code {code}")));
    let mut x = rect.left();
    for c in code.chars() {
        let cell = Rect::from_min_size(egui::pos2(x, rect.top()), vec2(width(c), CELL.y));
        if c != '-' {
            ui.painter().rect(cell, theme::RADIUS, theme::BG(), Stroke::new(1.0, theme::CONTROL_BORDER()), StrokeKind::Inside);
        }
        ui.painter().text(cell.center(), egui::Align2::CENTER_CENTER, c, FontId::monospace(theme::PANEL), theme::TEXT());
        x += width(c) + GAP;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sans fichier : les réglages de la machine ne sont ni lus ni écrits.
    fn empty() -> Library {
        Library::with(Default::default(), None, None)
    }

    fn failure(kind: Kind) -> Failure {
        Failure { kind, error: hub_core::Error::new("message", "détail") }
    }

    fn someone(name: &str) -> github::Account {
        github::Account { id: 7, login: "sacha-exemple".into(), name: Some(name.into()) }
    }

    fn frame(ctx: &egui::Context, size: egui::Vec2, events: Vec<egui::Event>, body: impl FnMut(&mut egui::Ui)) -> egui::FullOutput {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), events, ..Default::default() };
        let mut out = ctx.run_ui(input, body);
        out.textures_delta.clear();
        out
    }

    fn texts(out: &egui::FullOutput) -> String {
        fn read(shape: &egui::Shape, all: &mut String) {
            match shape {
                egui::Shape::Text(t) => *all += &format!("{}\n", t.galley.text()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| read(s, all)),
                _ => {}
            }
        }
        let mut all = String::new();
        out.shapes.iter().for_each(|s| read(&s.shape, &mut all));
        all
    }

    fn waiting(code: bool) -> Login {
        let code = code.then(|| Code { text: "KQ7M-R4XT".into(), expires: Instant::now() + Duration::from_secs(872) });
        Login::Waiting { events: channel().1, cancel: Arc::default(), code, copied: None }
    }

    #[test]
    fn initiales() {
        for (name, expected) in [("Sacha Martin", "SM"), ("élodie de la forêt", "ÉD"), ("Zoé", "ZO"), ("  ", "SA"), ("ß", "SS")] {
            assert_eq!(initials(&someone(name)), expected, "{name}");
        }
    }

    #[test]
    fn chaque_etat_de_la_connexion_s_affiche() {
        type State = fn() -> Login;
        let states: [(State, &str); 6] = [
            (|| Login::Welcome, "tous tes dépôts"),
            (|| waiting(false), "Demande d'un code"),
            (|| waiting(true), "github.com/login/device"),
            (|| Login::Failed(failure(Kind::CodeExpired)), "expiré"),
            (|| Login::Failed(failure(Kind::Vault)), "Coffre"),
            (|| Login::Failed(failure(Kind::NotConfigured)), "message"),
        ];
        for size in [vec2(1280.0, 800.0), vec2(683.0, 427.0)] {
            for (state, expected) in &states {
                let ctx = egui::Context::default();
                theme::apply(&ctx);
                let mut a = Account::with(None);
                let mut library = empty();
                a.login = state();
                a.shown = Instant::now().checked_sub(Duration::from_secs(1));
                let mut out = None;
                (0..3).for_each(|_| out = Some(frame(&ctx, size, vec![], |ui| assert!(!a.login_page(ui, &mut library)))));
                assert!(texts(&out.unwrap()).contains(expected), "{expected}");
            }
        }
    }

    #[test]
    fn echap_annule_l_attente() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let (mut a, mut library) = (Account::with(None), empty());
        a.login = waiting(true);
        let Login::Waiting { cancel, .. } = &a.login else { unreachable!() };
        let cancel = cancel.clone();
        let escape = egui::Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        frame(&ctx, vec2(1024.0, 640.0), vec![escape], |ui| _ = a.login_page(ui, &mut library));
        assert!(matches!(a.login, Login::Welcome) && cancel.load(Ordering::Relaxed));
    }

    #[test]
    fn panneau_avec_et_sans_compte() {
        for (account, problem, expected) in [
            (None, None, "Non connecté"),
            (Some(someone("Sacha Martin")), None, "sacha-exemple"),
            (Some(someone("Sacha Martin")), Some(failure(Kind::SignedOut)), "Reconnecter"),
            (Some(someone("Sacha Martin")), Some(failure(Kind::Offline)), "Hors ligne"),
        ] {
            let ctx = egui::Context::default();
            theme::apply(&ctx);
            let (mut a, mut library) = (Account::with(None), empty());
            (a.account, a.problem) = (account, problem);
            a.toggle(&ctx);
            let mut out = None;
            (0..3).for_each(|_| out = Some(frame(&ctx, vec2(1024.0, 640.0), vec![], |ui| assert!(!a.show(ui.ctx(), &mut library)))));
            assert!(texts(&out.unwrap()).contains(expected), "{expected}");
        }
    }
}
