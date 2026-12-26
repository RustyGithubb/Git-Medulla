//! « Mon serveur » dans le panneau Compte : adresse et jeton d'un serveur Forgejo.

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, vec2};
use hub_core::forgejo::{self, Forgejo, Server};
use hub_core::github::{Failure, Kind};

use super::{AVATAR, Picture, busy, initials};
use crate::jobs::{self, Job, Poll};
use crate::library::Library;
use crate::{icons, theme, widgets};

type Signed = Result<(Server, Picture), Failure>;

pub(super) struct MyServer {
    pub forgejo: Option<Arc<Forgejo>>,
    pub server: Option<Server>,
    avatar: Option<egui::TextureHandle>,
    /// Connexion ; relecture du profil à l'ouverture du panneau.
    connecting: Option<Job<Signed>>,
    refresh: Option<Job<Signed>>,
    leaving: Option<Job<Result<(), Failure>>>,
    problem: Option<Failure>,
    /// Formulaire ouvert.
    form: bool,
    address: String,
    token: String,
    /// Déconnexion à confirmer ; vrai une seule image : focus à donner à « Annuler ».
    confirm: Option<bool>,
    /// Serveur quitté pendant cette session : le jeton y existe encore.
    left: Option<String>,
}

fn picture(forgejo: &Forgejo) -> Picture {
    jobs::thumbnail(&forgejo.avatar_file(), AVATAR)
}

impl MyServer {
    pub fn new(ctx: &egui::Context) -> MyServer {
        let mut s = MyServer::with(Forgejo::new().ok().map(Arc::new));
        if let Some(f) = s.forgejo.clone() {
            s.server = f.server();
            if s.server.is_some() {
                s.set_picture(ctx, picture(&f));
            }
        }
        s
    }

    pub fn with(forgejo: Option<Arc<Forgejo>>) -> MyServer {
        MyServer {
            forgejo,
            server: None,
            avatar: None,
            connecting: None,
            refresh: None,
            leaving: None,
            problem: None,
            form: false,
            address: String::new(),
            token: String::new(),
            confirm: None,
            left: None,
        }
    }

    fn set_picture(&mut self, ctx: &egui::Context, image: Picture) {
        self.avatar = image.map(|i| ctx.load_texture("avatar_serveur", i, egui::TextureOptions::LINEAR));
    }

    /// Le panneau s'ouvre ou se ferme : une saisie abandonnée ne garde pas le jeton.
    pub fn toggled(&mut self, ctx: &egui::Context, open: bool) {
        (self.confirm, self.left) = (None, None);
        if self.connecting.is_none() {
            self.form = false;
            self.token.clear();
        }
        if open
            && self.server.is_some()
            && self.refresh.is_none()
            && self.leaving.is_none()
            && let Some(f) = self.forgejo.clone()
        {
            self.refresh = Some(Job::start(ctx, move || f.refresh().map(|s| (s, picture(&f)))));
        }
    }

    /// Relève les travaux terminés, à chaque image.
    pub fn update(&mut self, ctx: &egui::Context, library: &mut Library) {
        let stopped = || Failure { kind: Kind::Other, error: hub_core::Error::new(t!("La connexion s'est arrêtée. Recommence.", "Sign-in stopped. Try again."), "fil arrêté") };
        if let Some(job) = &self.refresh {
            match job.poll() {
                Poll::Waiting => {}
                Poll::Done(Ok((server, image))) => {
                    self.server = Some(server);
                    self.set_picture(ctx, image);
                    (self.refresh, self.problem) = (None, None);
                }
                Poll::Done(Err(e)) => (self.refresh, self.problem) = (None, Some(e)),
                Poll::Lost => self.refresh = None,
            }
        }
        let done = match self.connecting.as_ref().map(Job::poll) {
            None | Some(Poll::Waiting) => None,
            Some(Poll::Done(done)) => Some(done),
            Some(Poll::Lost) => Some(Err(stopped())),
        };
        if let Some(done) = done {
            self.connecting = None;
            match done {
                Ok((server, image)) => {
                    self.set_picture(ctx, image);
                    (self.server, self.problem, self.form, self.left) = (Some(server), None, false, None);
                    self.token.clear();
                }
                Err(e) => {
                    self.problem = Some(e);
                    // Un essai raté peut avoir effacé l'ancien compte.
                    self.server = self.forgejo.as_ref().and_then(|f| f.server());
                }
            }
            library.account_changed();
        }
        let gone = match self.leaving.as_ref().map(Job::poll) {
            None | Some(Poll::Waiting) => return,
            Some(Poll::Done(gone)) => gone,
            Some(Poll::Lost) => Err(stopped()),
        };
        self.leaving = None;
        match gone {
            Ok(()) => {
                self.left = self.server.take().map(|s| s.origin);
                (self.avatar, self.problem) = (None, None);
                library.account_changed();
            }
            Err(e) => self.problem = Some(e),
        }
    }

    fn connect(&mut self, ctx: &egui::Context) {
        let (Some(origin), Some(f)) = (forgejo::address(&self.address), self.forgejo.clone()) else { return };
        let token = self.token.clone();
        // Une relecture de l'ancien compte ne doit pas arriver après.
        (self.refresh, self.problem) = (None, None);
        self.connecting = Some(Job::start(ctx, move || f.connect(&origin, &token).map(|s| (s, picture(&f)))));
    }

    /// `main` : aucun autre bouton principal n'est à l'écran.
    pub fn show(&mut self, ui: &mut egui::Ui, main: bool) {
        crate::settings::group(ui, t!("Mon serveur", "My server"), |ui| {
            ui.spacing_mut().item_spacing.y = theme::GAP_INSET;
            if let Some(origin) = &self.left {
                let text = t!("Il existe encore sur ton serveur : tu peux l'y supprimer.", "It still exists on your server: you can delete it there.");
                widgets::banner(ui, &icons::CHECK, theme::CONTROL_BORDER(), t!("Jeton effacé de cette machine", "Token erased from this computer"), text, |ui| {
                    ui.add_space(theme::GAP_INSET - theme::GAP_ICON);
                    if widgets::plain(ui, t!("Ouvrir cette page", "Open this page")).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(forgejo::tokens_page(origin)));
                    }
                });
            }
            if let Some(p) = &self.problem {
                let title = match p.kind {
                    Kind::Offline => t!("Serveur injoignable", "Server unreachable"),
                    Kind::SignedOut => t!("Jeton refusé", "Token refused"),
                    Kind::Scope => t!("Droits insuffisants", "Not enough rights"),
                    Kind::Certificate => t!("Certificat non reconnu", "Certificate not recognised"),
                    Kind::Address => t!("Adresse à vérifier", "Check the address"),
                    Kind::Vault => t!("Coffre du système indisponible", "System vault unavailable"),
                    _ => t!("Connexion impossible", "Could not sign in"),
                };
                let color = if p.kind == Kind::Offline { theme::CONTROL_BORDER() } else { theme::DANGER() };
                widgets::banner(ui, &icons::WARNING, color, title, &p.error.message, |ui| {
                    if matches!(p.kind, Kind::Other | Kind::Vault | Kind::Certificate) {
                        widgets::error_detail(ui, &p.error);
                    }
                });
            }
            if self.server.is_some() && !self.form {
                self.signed(ui);
            } else if self.form {
                self.form(ui, main);
            } else if widgets::plain(ui, t!("Connecter un serveur Forgejo", "Connect a Forgejo server")).clicked() {
                self.form = true;
                self.left = None;
            }
        });
    }

    fn signed(&mut self, ui: &mut egui::Ui) {
        let Some(server) = &self.server else { return };
        let lost = self.problem.as_ref().is_some_and(|p| matches!(p.kind, Kind::SignedOut | Kind::Scope));
        let (mut again, mut leave) = (false, false);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(theme::ROW), Sense::hover());
            let radius = theme::ROW / 2.0;
            if let Some(t) = &self.avatar {
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                ui.painter().add(egui::epaint::RectShape::filled(rect, CornerRadius::same(radius as u8), Color32::WHITE).with_texture(t.id(), uv));
            } else {
                ui.painter().circle(rect.center(), radius, theme::SURFACE_HI(), Stroke::new(1.0, theme::CONTROL_BORDER()));
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, initials(&server.account), theme::title_font(theme::DETAIL), theme::TEXT());
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(server.account.display_name()).font(theme::title_font(theme::BODY)));
                ui.add(egui::Label::new(RichText::new(server.host()).size(theme::DETAIL).color(theme::TEXT_MUTED())).truncate());
            });
        });
        if self.leaving.is_some() {
            busy(ui, t!("Déconnexion…", "Signing out…"));
        } else if let Some(first) = self.confirm {
            ui.label(t!("Le jeton sera effacé de cette machine ; tes fichiers restent.", "The token will be erased from this computer; your files stay."));
            let mut keep = None;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = theme::GAP_INSET;
                if widgets::plain(ui, t!("Déconnecter", "Disconnect")).clicked() {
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
                && let Some(f) = self.forgejo.clone()
            {
                // Une relecture en cours ferait revenir le compte.
                self.refresh = None;
                self.leaving = Some(Job::start(ui.ctx(), move || f.disconnect()));
            }
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = theme::GAP_INSET;
                again = lost && widgets::plain(ui, t!("Nouveau jeton", "New token")).clicked();
                leave = widgets::plain(ui, t!("Déconnecter", "Disconnect")).clicked();
            });
        }
        if again {
            self.address = server.origin.clone();
            self.form = true;
        } else if leave {
            self.confirm = Some(true);
        }
    }

    fn form(&mut self, ui: &mut egui::Ui, main: bool) {
        let origin = forgejo::address(&self.address);
        let free = self.connecting.is_none();
        ui.add_enabled_ui(free, |ui| {
            let resp = widgets::field(ui, &mut self.address, t!("Adresse du serveur", "Server address"), "https://nas.exemple");
            if ui.memory(|m| m.focused().is_none()) && self.address.is_empty() {
                resp.request_focus();
            }
            if origin.is_none() && !self.address.trim().is_empty() && !resp.has_focus() {
                let text = t!("L'adresse doit commencer par https://.", "The address must start with https://.");
                ui.label(RichText::new(text).size(theme::DETAIL).color(theme::DANGER()));
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = theme::GAP_INSET;
                let label = t!("Créer un jeton", "Create a token");
                let button = egui::Button::new(label).min_size(vec2(0.0, theme::ROW));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(origin.is_some(), button).on_hover_text(t!("Ouvre ton serveur dans le navigateur", "Opens your server in the browser")).clicked()
                        && let Some(origin) = &origin
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(forgejo::tokens_page(origin)));
                    }
                    let name = t!("Jeton", "Token");
                    let edit = egui::TextEdit::singleline(&mut self.token)
                        .password(true)
                        .hint_text(name)
                        .desired_width(f32::INFINITY)
                        .margin(egui::Margin::symmetric(theme::GAP_INSET as i8, theme::GAP as i8));
                    let resp = ui.add_sized([ui.available_width(), theme::ROW], edit.align(egui::Align2::LEFT_CENTER));
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::PasswordInput, true, name));
                    theme::focus_ring(ui.painter(), &resp, resp.rect, theme::RADIUS);
                });
            });
            // Le bandeau le dit déjà.
            if self.problem.as_ref().is_some_and(|p| p.kind == Kind::Scope) {
                return;
            }
            let rights = t!("Droits à donner au jeton : repository et user, en lecture et écriture.", "Rights to give the token: repository and user, read and write.");
            ui.label(RichText::new(rights).size(theme::DETAIL).color(theme::TEXT_MUTED()));
        });
        if !free {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(theme::ICON));
                ui.label(t!("Connexion au serveur…", "Connecting to the server…"));
            });
            return;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::GAP_INSET;
            let ready = origin.is_some() && !self.token.trim().is_empty();
            let label = t!("Connecter", "Connect");
            let button = if main { widgets::primary(ui, label, ready) } else { ui.add_enabled(ready, egui::Button::new(label).min_size(vec2(0.0, theme::ROW))) };
            if button.clicked() {
                self.connect(ui.ctx());
            }
            if widgets::plain(ui, t!("Annuler", "Cancel")).clicked() {
                (self.form, self.problem) = (false, None);
                self.token.clear();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn someone() -> Server {
        Server { origin: "https://nas.exemple:8443".into(), account: hub_core::github::Account { id: 3, login: "zoe".into(), name: Some("Zoé Lune".into()) } }
    }

    fn read(shape: &egui::Shape, all: &mut String) {
        match shape {
            egui::Shape::Text(t) => *all += &format!("{}\n", t.galley.text()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| read(s, all)),
            _ => {}
        }
    }

    #[test]
    fn chaque_etat_s_affiche_sans_montrer_le_jeton() {
        type State = fn(&mut MyServer);
        let failure = |kind| Some(Failure { kind, error: hub_core::Error::new("message", "détail") });
        let states: [(State, Option<Kind>, &str); 6] = [
            (|_| {}, None, "Connecter un serveur Forgejo"),
            (|s| (s.form, s.address, s.token) = (true, "nas.exemple".into(), "S3CR0T".into()), None, "repository et user"),
            (|s| (s.form, s.address) = (true, "http://nas.exemple".into()), None, "commencer par https://"),
            (|s| s.server = Some(someone()), None, "nas.exemple:8443"),
            (|s| s.server = Some(someone()), Some(Kind::SignedOut), "Nouveau jeton"),
            (|s| s.left = Some("https://nas.exemple".into()), None, "Jeton effacé"),
        ];
        for (state, kind, expected) in states {
            let ctx = egui::Context::default();
            theme::apply(&ctx);
            let mut s = MyServer::with(None);
            state(&mut s);
            s.problem = kind.and_then(failure);
            let mut text = String::new();
            for _ in 0..3 {
                let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640.0, 800.0))), ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| s.show(ui, true));
                out.textures_delta.clear();
                text.clear();
                out.shapes.iter().for_each(|s| read(&s.shape, &mut text));
            }
            assert!(text.contains(expected), "« {expected} » absent de :\n{text}");
            assert!(!text.contains("S3CR0T"));
        }
    }
}
