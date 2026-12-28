//! Panneau « Mettre sous Git », et « Configuration » pour un projet qui y est déjà. Un seul projet à la fois.

use std::path::{Path, PathBuf};
use std::time::Instant;

use eframe::egui::{self, RichText, Sense, StrokeKind, Vec2, pos2, vec2};
use hub_core::github::{self, Repository};
use hub_core::projects::Kind as Engine;
use hub_core::vcs::{self, Addition, Address, Check, Failure, Kind, Operation, SetUp, Setup, Step};

use super::cloning::{detail, gauge, hint};
use super::receiving::{FOOT, Line, big, centre, check_box, foot_line, head, rows};
use super::{Library, size};
use crate::jobs::{Job, Poll};
use crate::overlay::{Panel, large_area, panel_scroll};
use crate::{icons, theme, widgets};

pub(super) struct Configuring {
    pub panel: Panel,
    file: PathBuf,
    stage: Stage,
    /// L'utilisateur accepte les lignes ajoutées à ses fichiers.
    accepted: bool,
    team: bool,
    host: Host,
    address: String,
    /// Nom du dépôt à créer.
    name: String,
    /// Comptes connectés : GitHub, puis le serveur de l'utilisateur.
    signed: (bool, bool),
    /// Dépôt déjà créé par un essai qui a échoué ensuite : il ressert.
    pub(super) created: Option<(Host, Address)>,
    /// Le dépôt n'a pas pu être créé.
    refused: Option<github::Failure>,
}

/// Où ira le projet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Host {
    #[default]
    Later,
    Github,
    Server,
    Paste,
}

enum Stage {
    /// Attend la fin d'une autre opération du Hub sur ce projet.
    Waiting,
    Looking(Job<Result<Check, Failure>>),
    Form(Check),
    /// Création du dépôt sur le serveur.
    Creating(Check, Job<Result<Repository, github::Failure>>),
    Running {
        operation: Operation<SetUp>,
        new: bool,
        since: Instant,
        cancelling: bool,
    },
    /// Échec, et vrai si le projet n'était pas encore sous Git.
    Failed(Failure, bool),
    Done(SetUp, bool),
}

enum Do {
    Look,
    Start,
    Cancel,
    Account,
    Send,
    Close,
}

impl Default for Configuring {
    fn default() -> Self {
        Configuring {
            panel: Panel::new("configurer"),
            file: PathBuf::new(),
            stage: Stage::Waiting,
            accepted: false,
            team: false,
            host: Host::Later,
            address: String::new(),
            name: String::new(),
            signed: (false, false),
            created: None,
            refused: None,
        }
    }
}

impl Configuring {
    pub fn is_open(&self) -> bool {
        self.panel.is_open()
    }

    pub fn busy(&self, file: &Path) -> bool {
        matches!(self.stage, Stage::Running { .. } | Stage::Creating(..)) && self.file == file
    }

    /// Projet en cours de mise sous Git : l'arrêter net laisserait un dépôt à moitié fait.
    pub fn working(&self) -> Option<&PathBuf> {
        matches!(self.stage, Stage::Running { .. } | Stage::Creating(..)).then_some(&self.file)
    }

    /// Le panneau montre un échec.
    pub fn failed(&self) -> bool {
        self.is_open() && matches!(self.stage, Stage::Failed(..))
    }

    pub fn cancel(&self) {
        if let Stage::Running { operation, .. } = &self.stage {
            operation.cancel();
        }
    }

    /// Lignes à ajouter, selon le mode choisi.
    fn additions(&self, check: &Check) -> Vec<Addition> {
        if self.team { vcs::for_team(&self.file, &check.additions) } else { check.additions.clone() }
    }

    fn address(&self) -> Option<hub_core::Result<Address>> {
        match self.host {
            Host::Later => None,
            Host::Paste => (!self.address.trim().is_empty()).then(|| Address::parse(&self.address)),
            host => self.created.as_ref().filter(|(h, _)| *h == host).map(|(_, a)| Ok(a.clone())),
        }
    }

    /// Un dépôt est à créer avant le reste.
    fn creates(&self) -> bool {
        matches!(self.host, Host::Github | Host::Server) && self.address().is_none()
    }

    /// Ce qui empêche de continuer, ou `None`.
    fn missing(&self, c: &Check, signed: bool) -> Option<&'static str> {
        if !c.lfs {
            Some(t!("Installe Git LFS.", "Install Git LFS."))
        } else if !c.repo && !signed {
            Some(t!("Renseigne ton nom et ton e-mail.", "Fill in your name and email."))
        } else if !c.repo && !c.heavy.is_empty() {
            Some(t!("Déplace d'abord les fichiers trop lourds.", "Move the files that are too large first."))
        } else if touches(c) && !self.accepted {
            Some(t!("Accepte les ajouts pour continuer.", "Accept the additions to continue."))
        } else if self.address().is_some_and(|a| a.is_err()) {
            Some(t!("Corrige l'adresse ou efface-la.", "Fix the address or clear it."))
        } else if c.remote.is_none() && self.creates() && !github::is_repository_name(&self.name) {
            Some(t!("Corrige le nom du dépôt.", "Fix the repository name."))
        } else if c.repo && c.additions.is_empty() && (c.remote.is_some() || (self.address().is_none() && !self.creates())) {
            Some("")
        } else {
            None
        }
    }
}

/// Des lignes seraient ajoutées à un fichier de l'utilisateur, ou à un projet déjà sous Git.
fn touches(c: &Check) -> bool {
    !c.additions.is_empty() && (c.repo || c.additions.iter().any(|a| a.exists))
}

impl Library {
    pub fn configuring_open(&self) -> bool {
        self.configuring.is_open()
    }

    pub(super) fn open_setup(&mut self, ctx: &egui::Context, file: &Path) {
        let signed = self.signed_in();
        let c = &mut self.configuring;
        // Une mise sous Git en route se termine d'abord : le panneau la montre.
        if c.working().is_none() {
            if c.file != file {
                (c.accepted, c.team, c.address, c.host, c.created) = (false, false, String::new(), Host::Later, None);
                c.name = github::repository_name(&hub_core::projects::name(file));
            }
            (c.signed, c.refused) = (signed, None);
            if (c.host == Host::Github && !signed.0) || (c.host == Host::Server && !signed.1) {
                c.host = Host::Later;
            }
            (c.file, c.stage) = (file.to_path_buf(), Stage::Waiting);
        }
        if !c.is_open() {
            c.panel.toggle(ctx);
        }
        ctx.request_repaint();
    }

    pub(super) fn update_configuring(&mut self, ctx: &egui::Context) {
        let file = self.configuring.file.clone();
        let open = self.configuring.is_open();
        let taken = self.servers.get(&file).is_some_and(|s| s.checking()) || self.receiving.busy(&file) || self.sending.busy(&file);
        let stage = std::mem::replace(&mut self.configuring.stage, Stage::Waiting);
        self.configuring.stage = match stage {
            Stage::Waiting if open && !taken => match self.receive_place(&file) {
                Ok(place) => Stage::Looking(Job::start(ctx, move || vcs::inspect(&place, false))),
                Err(e) => Stage::Failed(e.into(), true),
            },
            Stage::Looking(job) => match job.poll() {
                Poll::Waiting => Stage::Looking(job),
                Poll::Done(Ok(check)) => Stage::Form(check),
                Poll::Done(Err(f)) => Stage::Failed(f, true),
                Poll::Lost => {
                    Stage::Failed(hub_core::Error::new(t!("La lecture s'est arrêtée. Réessaie.", "Reading stopped. Try again."), "fil de lecture interrompu").into(), true)
                }
            },
            Stage::Creating(check, job) => {
                let done = match job.poll() {
                    Poll::Waiting => None,
                    Poll::Done(done) => Some(done.and_then(|r| Address::parse(&r.address).map_err(|error| github::Failure { kind: github::Kind::Other, error }))),
                    Poll::Lost => {
                        let error = hub_core::Error::new(t!("La création s'est arrêtée. Réessaie.", "Creation stopped. Try again."), "fil arrêté");
                        Some(Err(github::Failure { kind: github::Kind::Other, error }))
                    }
                };
                match done {
                    None => Stage::Creating(check, job),
                    Some(Ok(address)) => {
                        let c = &mut self.configuring;
                        (c.created, c.stage) = (Some((c.host, address)), Stage::Form(check));
                        return self.start_setup(ctx);
                    }
                    Some(Err(e)) => {
                        self.configuring.refused = Some(e);
                        Stage::Form(check)
                    }
                }
            }
            Stage::Running { mut operation, new, since, cancelling } => match operation.poll() {
                None => Stage::Running { operation, new, since, cancelling },
                Some(done) => {
                    self.enter_server(ctx, &file);
                    self.refresh_notes(ctx, &file);
                    self.refresh_tasks(ctx, &file);
                    match done {
                        Ok(done) => {
                            self.configuring.address.clear();
                            if let Some((Host::Github, address)) = &self.configuring.created {
                                let name = address.as_str().trim_start_matches("https://github.com/").trim_end_matches(".git");
                                self.infos.entry(file.clone()).or_default().github = Some(name.to_owned());
                            }
                            (self.configuring.host, self.configuring.created) = (Host::Later, None);
                            self.configuring.accepted = false;
                            Stage::Done(done, new)
                        }
                        Err(f) => Stage::Failed(f, new),
                    }
                }
            },
            stage => stage,
        };
    }

    fn start_setup(&mut self, ctx: &egui::Context) {
        let c = &mut self.configuring;
        if !matches!(c.stage, Stage::Form(_)) {
            return;
        }
        c.refused = None;
        if c.creates()
            && let Stage::Form(check) = &c.stage
            && check.remote.is_none()
        {
            let (accounts, name) = (self.accounts.clone(), c.name.clone());
            let work: Box<dyn FnOnce() -> Result<Repository, github::Failure> + Send> = match (c.host, accounts.github, accounts.forgejo) {
                (Host::Github, Some(github), _) => Box::new(move || github.create(&name)),
                (Host::Server, _, Some(server)) => Box::new(move || server.create(&name)),
                _ => return,
            };
            c.stage = Stage::Creating(check.clone(), Job::start(ctx, work));
            return;
        }
        let c = &self.configuring;
        let Stage::Form(check) = &c.stage else { return };
        let new = !check.repo;
        let order = Setup { team: c.team, address: c.address().and_then(Result::ok), additions: c.additions(check), message: t!("Première version", "First version").to_owned() };
        let notify = ctx.clone();
        let place = self.receive_place(&c.file).map_err(Failure::from);
        self.configuring.stage = match place.and_then(|p| vcs::setup(p, order, move || notify.request_repaint())) {
            Ok(operation) => Stage::Running { operation, new, since: Instant::now(), cancelling: false },
            Err(f) => Stage::Failed(f, new),
        };
    }

    pub fn show_configuring(&mut self, ctx: &egui::Context) {
        let file = self.configuring.file.clone();
        let mut panel = std::mem::replace(&mut self.configuring.panel, Panel::new("configurer"));
        let signed = self.config.signature.is_complete();
        let under_git = matches!(self.servers.get(&file).and_then(|s| s.state.as_ref()), Some(Ok(Some(_))));
        let name = hub_core::projects::name(&file);
        let mut action = None;
        let c = &mut self.configuring;
        panel.show(ctx, large_area, |ui, bottom, opening| {
            let new = match &c.stage {
                Stage::Form(check) | Stage::Creating(check, _) => !check.repo,
                Stage::Running { new, .. } | Stage::Failed(_, new) | Stage::Done(_, new) => *new,
                _ => !under_git,
            };
            if head(ui, &name, if new { t!("Mettre sous Git", "Put under Git") } else { t!("Configuration", "Setup") }) {
                action = Some(Do::Close);
            }
            let asked = body(ui, c, &name, signed, bottom - FOOT, opening);
            foot_line(ui);
            action = foot(ui, c, signed).or(asked).or(action.take());
        });
        self.configuring.panel = panel;
        match action {
            Some(Do::Look) => self.configuring.stage = Stage::Waiting,
            Some(Do::Start) => self.start_setup(ctx),
            Some(Do::Cancel) => {
                if let Stage::Running { operation, cancelling, .. } = &mut self.configuring.stage {
                    operation.cancel();
                    *cancelling = true;
                }
            }
            Some(Do::Account) => {
                self.configuring.panel.close(ctx);
                self.wants_account = true;
            }
            Some(Do::Send) => {
                self.configuring.panel.close(ctx);
                self.open_sending(ctx, &file);
            }
            Some(Do::Close) => self.configuring.panel.close(ctx),
            None => {}
        }
    }
}

fn body(ui: &mut egui::Ui, c: &mut Configuring, name: &str, signed: bool, bottom: f32, opening: bool) -> Option<Do> {
    let mut action = None;
    let stage = std::mem::replace(&mut c.stage, Stage::Waiting);
    match &stage {
        Stage::Waiting | Stage::Looking(_) => centre(ui, bottom, |ui| {
            ui.add(egui::Spinner::new().size(theme::ICON_BIG));
            ui.label(RichText::new(t!("Lecture du projet…", "Reading the project…")).font(theme::title_font(theme::SECTION)));
        }),
        Stage::Creating(..) => centre(ui, bottom, |ui| {
            ui.add(egui::Spinner::new().size(theme::ICON_BIG));
            ui.label(RichText::new(t!("Création du dépôt…", "Creating the repository…")).font(theme::title_font(theme::SECTION)));
        }),
        Stage::Form(check) => panel_scroll(ui, bottom, opening, |ui| {
            ui.spacing_mut().item_spacing.y = theme::GAP_INSET;
            action = form(ui, c, check, signed);
        }),
        Stage::Running { operation, new, since, cancelling } => centre(ui, bottom, |ui| {
            let p = operation.progress();
            let text = match p.step {
                _ if *cancelling => t!("Annulation, ton projet revient comme avant", "Cancelling, your project goes back as before"),
                Step::Files if *new => t!("Première version", "First version"),
                _ => t!("Préparation", "Preparing"),
            };
            ui.allocate_ui(vec2(ui.available_width().min(480.0), 0.0), |ui| {
                if gauge(ui, p, text, *since, !*cancelling) {
                    action = Some(Do::Cancel);
                }
            });
        }),
        Stage::Failed(f, new) => panel_scroll(ui, bottom, opening, |ui| {
            let (title, color) = match f.kind {
                Kind::Cancelled => (t!("Mise sous Git annulée", "Cancelled"), theme::ACCENT()),
                Kind::MissingLfs => (t!("Git LFS est absent de cette machine", "Git LFS is missing on this computer"), theme::DANGER()),
                Kind::DiskFull => (t!("Disque plein", "Disk full"), theme::DANGER()),
                Kind::Changed => (t!("Le projet a changé entre-temps", "The project changed meanwhile"), theme::ACCENT()),
                _ if *new => (t!("La mise sous Git a échoué", "Could not put the project under Git"), theme::DANGER()),
                _ => (t!("La configuration a échoué", "Setup failed"), theme::DANGER()),
            };
            widgets::banner(ui, &icons::WARNING, color, title, &f.error.message, |ui| {
                if ui.button(t!("Réessayer", "Try again")).clicked() {
                    action = Some(Do::Look);
                }
                if f.kind != Kind::Cancelled {
                    widgets::error_detail(ui, &f.error);
                }
            });
        }),
        Stage::Done(done, new) => centre(ui, bottom, |ui| {
            if *new {
                big(ui, &icons::CHECK, &t!(format!("{name} est sous Git"), format!("{name} is under Git")));
                hint(ui, &t!(format!("1 version · {} fichiers", done.files), format!("1 version · {} files", done.files)));
            } else {
                big(ui, &icons::CHECK, t!("Configuration complétée", "Setup completed"));
                hint(ui, t!("Les fichiers de réglage changés partiront avec ton prochain envoi.", "The changed settings files will go with your next sending."));
            }
            if let Some(dir) = &done.backup {
                detail(ui, &t!(format!("Tes anciens fichiers : {}", dir.display()), format!("Your previous files: {}", dir.display())));
            }
        }),
    }
    c.stage = stage;
    action
}

fn form(ui: &mut egui::Ui, c: &mut Configuring, check: &Check, signed: bool) -> Option<Do> {
    let mut action = None;
    if !check.lfs {
        let text = t!(
            "Sans lui, les gros fichiers ne seraient pas rangés à part. Installe Git LFS, puis réessaie. Rien n'a été créé.",
            "Without it, large files would not be stored apart. Install Git LFS, then try again. Nothing was created."
        );
        widgets::banner(ui, &icons::WARNING, theme::DANGER(), t!("Git LFS est absent de cette machine", "Git LFS is missing on this computer"), text, |ui| {
            if ui.button(t!("Réessayer", "Try again")).clicked() {
                action = Some(Do::Look);
            }
        });
    }
    if !signed {
        let text = "";
        widgets::banner(ui, &icons::WARNING, theme::ACCENT(), t!("Nom ou e-mail manquant", "Name or email missing"), text, |ui| {
            if ui.button(t!("Ouvrir le Compte", "Open Account")).clicked() {
                action = Some(Do::Account);
            }
        });
    }
    if check.repo && check.in_order() && signed {
        widgets::banner(ui, &icons::CHECK, theme::BORDER(), t!("Tout est en ordre", "Everything is in order"), "", |_| {});
    }
    findings(ui, check);

    section(ui, &icons::CLOUD, if check.remote.is_some() { t!("Serveur", "Server") } else { t!("Serveur (facultatif)", "Server (optional)") });
    if let Some(remote) = &check.remote {
        ui.add(egui::Label::new(RichText::new(remote).color(theme::TEXT_MUTED())).truncate()).on_hover_text(remote);
    } else {
        host(ui, c, &mut action);
    }
    if !check.repo && !touches(check) {
        section(ui, &icons::DOCUMENT, t!("Ce qui va être créé", "What will be created"));
        for a in &check.additions {
            let text = if a.name == ".gitignore" {
                t!("Laisse de côté ce que l'éditeur sait recalculer.", "Leaves out what the editor can rebuild.")
            } else {
                t!("Range les gros fichiers à part, avec Git LFS.", "Stores large files apart, with Git LFS.")
            };
            item(ui, a.name, text, "");
        }
    } else if !check.additions.is_empty() {
        let text = t!(
            "Rien n'est remplacé. Des lignes sont seulement ajoutées à la fin, après une copie de secours.",
            "Nothing is replaced. Lines are only added at the end, after a backup."
        );
        widgets::banner(ui, &icons::DOCUMENT, theme::ACCENT(), t!("Des réglages à compléter", "Settings to complete"), text, |_| {});
        section(ui, &icons::PLUS, t!("Lignes ajoutées", "Added lines"));
        for a in c.additions(check) {
            ui.label(RichText::new(a.name).font(theme::title_font(theme::BODY)));
            let lines: Vec<String> = a.lines.iter().map(|l| format!("+ {l}")).collect();
            // Toutes visibles : c'est ce que l'utilisateur accepte.
            egui::Frame::new().fill(theme::BG()).corner_radius(theme::RADIUS).inner_margin(theme::GAP).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(lines.join("\n")).small().monospace().color(theme::TEXT_MUTED())));
            });
        }
        accept(ui, t!("J'accepte ces ajouts", "I accept these additions"), &mut c.accepted);
    }
    if !check.repo {
        let amount = format!("{} · {}", super::sending::count(check.files), size(check.weight));
        item(ui, t!("Première version", "First version"), t!("Tous tes fichiers, sauf ceux à recalculer.", "All your files, except those the editor rebuilds."), &amount);
    }

    if check.additions.iter().any(|a| a.name == ".gitattributes") {
        section(ui, &icons::PERSON, t!("Tu travailles", "You work"));
        let count = if ui.ctx().content_rect().width() < theme::NARROW_W { 1 } else { 2 };
        ui.columns(count, |ui| {
            let alone = t!("Tous les fichiers restent modifiables.", "All files stay editable.");
            if choice(&mut ui[0], t!("Seul", "Alone"), alone, !c.team) {
                c.team = false;
            }
            let team = if Engine::of(&c.file) == Engine::Unity {
                t!("Les scènes et les prefabs sont réservables : une personne à la fois.", "Scenes and prefabs can be reserved: one person at a time.")
            } else {
                t!("Les assets Unreal sont réservables : une personne à la fois.", "Unreal assets can be reserved: one person at a time.")
            };
            if choice(&mut ui[count - 1], t!("En équipe", "In a team"), team, c.team) {
                c.team = true;
            }
        });
    }

    action
}

/// Choix du serveur, puis nom du dépôt à créer ou adresse d'un dépôt vide.
fn host(ui: &mut egui::Ui, c: &mut Configuring, action: &mut Option<Do>) {
    let all = [
        (true, Host::Later, t!("Plus tard", "Later")),
        (c.signed.0, Host::Github, "GitHub"),
        (c.signed.1, Host::Server, t!("Mon serveur", "My server")),
        (true, Host::Paste, t!("Une adresse", "An address")),
    ];
    let all: Vec<_> = all.into_iter().filter(|(shown, ..)| *shown).collect();
    let row = if ui.ctx().content_rect().width() < theme::NARROW_W { 2 } else { all.len() };
    let width = (ui.available_width() - (row - 1) as f32 * theme::GAP) / row as f32;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(theme::GAP);
        for line in all.chunks(row) {
            ui.horizontal(|ui| {
                for (_, host, label) in line {
                    if widgets::choice(ui, label, c.host == *host, width) {
                        (c.host, c.refused) = (*host, None);
                    }
                }
            });
        }
    });
    match c.host {
        Host::Later => return,
        Host::Paste => {
            widgets::field(ui, &mut c.address, t!("Adresse d'un dépôt vide", "Address of an empty repository"), "https://…");
            if let Some(Err(e)) = c.address() {
                ui.label(RichText::new(e.message).color(theme::DANGER()));
                return;
            }
        }
        // Déjà créé : son nom ne change plus.
        _ if !c.creates() => {}
        _ => {
            if widgets::field(ui, &mut c.name, t!("Nom du dépôt", "Repository name"), t!("Nom du dépôt", "Repository name")).changed() {
                c.refused = None;
            }
        }
    }
    if let Some(e) = &c.refused {
        let title = if e.kind == github::Kind::Exists { t!("Ce nom est déjà pris", "This name is already taken") } else { t!("Dépôt non créé", "Repository not created") };
        widgets::banner(ui, &icons::WARNING, theme::DANGER(), title, &e.error.message, |ui| {
            if matches!(e.kind, github::Kind::SignedOut | github::Kind::Scope) && ui.button(t!("Ouvrir le Compte", "Open Account")).clicked() {
                *action = Some(Do::Account);
            }
            if e.kind == github::Kind::Other {
                widgets::error_detail(ui, &e.error);
            }
        });
    }
    let text = if c.host == Host::Paste {
        t!("Rien n'est envoyé maintenant.", "Nothing is sent now.")
    } else {
        t!("Dépôt privé. Rien n'est envoyé maintenant.", "Private repository. Nothing is sent now.")
    };
    detail(ui, text);
}

/// Ce qui ne va pas dans le projet, que le Hub ne répare pas seul.
fn findings(ui: &mut egui::Ui, check: &Check) {
    let height = 4.0 * theme::ROW;
    if !check.heavy.is_empty() {
        let n = check.heavy.len();
        let title = if n == 1 {
            t!("1 fichier trop lourd sans Git LFS", "1 file too large without Git LFS").to_owned()
        } else {
            t!(format!("{n} fichiers trop lourds sans Git LFS"), format!("{n} files too large without Git LFS"))
        };
        widgets::banner(
            ui,
            &icons::WARNING,
            theme::ACCENT(),
            &title,
            t!("Un serveur les refuserait. Déplace-les hors du projet.", "A server would refuse them. Move them out of the project."),
            |_| {},
        );
        rows(ui, "trop_lourds", n, height, |i| Line::new(&icons::WARNING, &check.heavy[i].0, size(check.heavy[i].1)));
    }
    if !check.outside.is_empty() {
        let n = check.outside.len();
        let title = if n == 1 {
            t!("1 asset est enregistré sans Git LFS", "1 asset is stored without Git LFS").to_owned()
        } else {
            t!(format!("{n} assets sont enregistrés sans Git LFS"), format!("{n} assets are stored without Git LFS"))
        };
        let text = t!(
            "Ils alourdissent chaque copie. Git Medulla ne les répare pas seul : il faudrait réécrire les versions déjà faites.",
            "They make every copy heavier. Git Medulla does not repair them by itself: the existing versions would have to be rewritten."
        );
        widgets::banner(ui, &icons::WARNING, theme::ACCENT(), &title, text, |_| {});
        rows(ui, "hors_lfs", n, height, |i| Line::new(&icons::WARNING, &check.outside[i], String::new()));
    }
    if !check.nested.is_empty() {
        let n = check.nested.len();
        let title = if n == 1 {
            t!("1 dossier est un autre dépôt", "1 folder is another repository").to_owned()
        } else {
            t!(format!("{n} dossiers sont d'autres dépôts"), format!("{n} folders are other repositories"))
        };
        let text = t!(
            "Souvent un plugin récupéré à part. Son contenu ne sera pas enregistré avec le projet.",
            "Often a plugin fetched separately. Its content will not be stored with the project."
        );
        widgets::banner(ui, &icons::WARNING, theme::ACCENT(), &title, text, |_| {});
        rows(ui, "autres_depots", n, height, |i| Line::new(&icons::FOLDER, &check.nested[i], String::new()));
    }
}

fn section(ui: &mut egui::Ui, icon: &icons::Icon, title: &str) {
    // Même écart de chaque côté du filet que dans les réglages ; la première section n'a pas de filet.
    if ui.min_rect().height() > theme::GAP {
        ui.add_space(theme::GAP_BLOCK - ui.spacing().item_spacing.y);
        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), egui::Stroke::new(1.0, theme::BORDER()));
        ui.add_space(theme::GAP_BLOCK);
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP;
        icons::show(ui, icon, theme::ICON_BIG, theme::TEXT_MUTED());
        ui.label(RichText::new(title).font(theme::title_font(theme::SECTION)));
    });
}

/// Nom, explication, et une mesure à droite.
fn item(ui: &mut egui::Ui, name: &str, text: &str, amount: &str) {
    // Les lignes se suivent sans écart : leur hauteur le contient déjà.
    ui.add_space(-ui.spacing().item_spacing.y);
    ui.horizontal(|ui| {
        ui.set_min_height(theme::ROW_TALL);
        // La mesure d'abord : le texte prend la place qui reste.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.set_min_height(theme::ROW_TALL);
            ui.label(amount);
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                let lines = ui.fonts_mut(|f| f.row_height(&theme::title_font(theme::BODY)) + f.row_height(&egui::FontId::proportional(theme::DETAIL)));
                ui.add_space((theme::ROW_TALL - lines - theme::GAP_TIGHT) / 2.0);
                ui.spacing_mut().item_spacing.y = theme::GAP_TIGHT;
                ui.label(RichText::new(name).font(theme::title_font(theme::BODY)));
                detail(ui, text);
            });
        });
    });
}

/// Case à cocher et son texte, cliquables ensemble.
fn accept(ui: &mut egui::Ui, label: &str, on: &mut bool) {
    let text = ui.painter().layout_no_wrap(label.to_owned(), egui::FontId::proportional(theme::BODY), theme::TEXT());
    let (rect, resp) = ui.allocate_exact_size(vec2(theme::ICON_BIG + theme::GAP + text.size().x + theme::GAP, theme::ROW), Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    if resp.hovered() {
        ui.painter().rect_filled(rect, theme::RADIUS, theme::SURFACE_HI());
    }
    check_box(ui.painter(), rect.left_center() + vec2(theme::ICON_BIG / 2.0, 0.0), *on);
    ui.painter().galley(pos2(rect.left() + theme::ICON_BIG + theme::GAP, rect.center().y - text.size().y / 2.0), text, theme::TEXT());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, label));
    theme::focus_ring(ui.painter(), &resp, rect, theme::RADIUS);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
}

/// Carte à choisir. Vrai au clic.
fn choice(ui: &mut egui::Ui, title: &str, text: &str, on: bool) -> bool {
    let width = ui.available_width();
    let pad = theme::GAP_INSET;
    let left = pad + theme::ICON_BIG + theme::GAP;
    let body = ui.painter().layout(text.to_owned(), egui::FontId::proportional(theme::DETAIL), theme::TEXT_MUTED(), width - left - pad);
    let head = ui.painter().layout_no_wrap(title.to_owned(), theme::title_font(theme::BODY), theme::TEXT());
    // Même hauteur pour les deux cartes, dont une explication tient souvent sur deux lignes.
    let height = 2.0 * pad + head.size().y + theme::GAP_TIGHT + body.size().y.max(2.0 * ui.text_style_height(&egui::TextStyle::Small));
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, format!("{title}. {text}")));
    let border = if on { theme::TEXT() } else { theme::CONTROL_BORDER() };
    let p = ui.painter();
    p.rect(rect, theme::RADIUS_BLOCK, theme::SURFACE_HI(), egui::Stroke::new(if on { 2.0 } else { 1.0 }, border), StrokeKind::Inside);
    widgets::radio(p, rect.min + Vec2::splat(pad + theme::ICON_BIG / 2.0), on);
    let y = rect.top() + pad + head.size().y + theme::GAP_TIGHT;
    p.galley(pos2(rect.left() + left, rect.top() + pad), head, theme::TEXT());
    p.galley(pos2(rect.left() + left, y), body, theme::TEXT_MUTED());
    theme::focus_ring(p, &resp, rect, theme::RADIUS_BLOCK);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn foot(ui: &mut egui::Ui, c: &Configuring, signed: bool) -> Option<Do> {
    let mut action = None;
    widgets::foot(ui, |ui| {
        let mut text = "";
        let close = |ui: &mut egui::Ui, label: &str| ui.button(label).clicked().then_some(Do::Close);
        match &c.stage {
            Stage::Form(check) => {
                let missing = c.missing(check, signed);
                // Rien à compléter : aucun bouton inutile.
                if missing != Some("") {
                    let label = if check.repo { t!("Compléter", "Complete") } else { t!("Mettre sous Git", "Put under Git") };
                    if widgets::primary(ui, label, missing.is_none()).clicked() {
                        action = Some(Do::Start);
                    }
                }
                action = action.take().or(close(ui, if check.repo { t!("Fermer", "Close") } else { t!("Annuler", "Cancel") }));
                text = missing.unwrap_or("");
            }
            Stage::Running { new, .. } => {
                action = close(ui, t!("Fermer", "Close"));
                if *new {
                    text = "";
                }
            }
            Stage::Done(done, _) => {
                if done.state.as_ref().is_some_and(|s| s.remote) && widgets::primary(ui, t!("Envoyer", "Send"), true).clicked() {
                    action = Some(Do::Send);
                }
                action = action.take().or(close(ui, t!("Voir le projet", "See the project")));
            }
            _ => action = close(ui, t!("Fermer", "Close")),
        }
        text
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::config::{Config, Signature};
    use hub_core::vcs::Overview;

    #[test]
    fn rien_sans_accord_ni_signature() {
        let add = |exists| Addition { name: ".gitignore", exists, lines: vec!["Saved/".into()] };
        let mut c = Configuring::default();
        let new = Check { lfs: true, additions: vec![add(false)], ..Default::default() };
        assert!(c.missing(&new, true).is_none() && c.missing(&new, false).is_some());
        assert!(c.missing(&Check { lfs: false, ..new.clone() }, true).is_some());
        assert!(c.missing(&Check { heavy: vec![("f".into(), 1)], ..new.clone() }, true).is_some());
        // Un fichier déjà là : l'ajout demande un accord.
        let present = Check { additions: vec![add(true)], ..new.clone() };
        assert!(c.missing(&present, true).is_some());
        c.accepted = true;
        assert!(c.missing(&present, true).is_none());
        (c.host, c.address) = (Host::Paste, "ftp://x/y".into());
        assert!(c.missing(&new, true).is_some());
        // Dépôt à créer : il lui faut un nom accepté partout.
        c.host = Host::Server;
        for (name, good) in [("", false), ("Forêt", false), ("Foret-d-hiver", true)] {
            c.name = name.into();
            assert_eq!(c.missing(&new, true).is_none(), good, "{name}");
        }
        assert!(c.creates());
        c.created = Some((Host::Server, Address::parse("https://nas.exemple/a/b.git").unwrap()));
        assert!(!c.creates() && c.address().is_some());
        c.host = Host::Later;
        assert_eq!(c.missing(&Check { repo: true, lfs: true, ..Default::default() }, true), Some(""));
    }

    fn cases() -> Vec<(&'static str, Library, Vec<&'static str>)> {
        let lines = |name, exists| Addition {
            name,
            exists,
            lines: if name == ".gitignore" { vec!["Saved/".into(), "Intermediate/".into()] } else { vec!["*.[uU][mM][aA][pP] filter=lfs".into()] },
        };
        let new = Check { lfs: true, files: 428, weight: 3_400_000_000, additions: vec![lines(".gitignore", false), lines(".gitattributes", false)], ..Default::default() };
        let present = Check { additions: vec![lines(".gitignore", true), lines(".gitattributes", false)], ..new.clone() };
        let order = Check { repo: true, lfs: true, remote: Some("https://example.invalid/a/b.git".into()), ..Default::default() };
        let outside = Check { outside: vec!["Content/A.uasset".into(), "Content/B.umap".into()], ..order.clone() };
        let done = SetUp { state: Some(Overview { remote: true, ..Default::default() }), files: 428, backup: None };
        let failure = Failure { kind: Kind::Other, error: hub_core::Error::new("Git a échoué. Le projet est comme avant.", "détail") };
        let list: Vec<(&str, Stage, bool, bool, Vec<&str>)> = vec![
            ("lecture", Stage::Waiting, true, false, vec!["Lecture du projet…"]),
            ("neuf", Stage::Form(new.clone()), true, false, vec!["Ce qui va être créé", ".gitignore", "428 fichiers · 3,4 Go", "Seul", "En équipe", "Serveur (facultatif)"]),
            ("equipe", Stage::Form(new.clone()), true, true, vec!["une personne à la fois"]),
            ("present", Stage::Form(present), true, false, vec!["Des réglages à compléter", "+ Saved/", "J'accepte ces ajouts", "Accepte les ajouts pour continuer."]),
            ("sans-lfs", Stage::Form(Check { lfs: false, ..new.clone() }), true, false, vec!["Git LFS est absent de cette machine", "Installe Git LFS."]),
            ("signature", Stage::Form(new), false, false, vec!["Nom ou e-mail manquant", "Renseigne ton nom et ton e-mail."]),
            ("ordre", Stage::Form(order), true, false, vec!["Tout est en ordre", "https://example.invalid/a/b.git", "Fermer"]),
            ("hors-lfs", Stage::Form(outside), true, false, vec!["2 assets sont enregistrés sans Git LFS", "A.uasset"]),
            ("fini", Stage::Done(done, true), true, false, vec!["Lanterne Creuse est sous Git", "1 version · 428 fichiers", "Voir le projet", "Envoyer"]),
            ("echec", Stage::Failed(failure, true), true, false, vec!["La mise sous Git a échoué", "comme avant", "Réessayer"]),
        ];
        list.into_iter()
            .map(|(name, stage, signed, team, words)| {
                let signature = if signed { Signature { name: "Zoé".into(), email: "zoe@example.invalid".into() } } else { Signature::default() };
                let mut l = Library::with(Config { signature, ..Default::default() }, None, None);
                let c = &mut l.configuring;
                (c.file, c.stage, c.team) = (PathBuf::from("/jeux/Lanterne Creuse.uproject"), stage, team);
                (name, l, words)
            })
            .collect()
    }

    fn read(shape: &egui::Shape, all: &mut String) {
        match shape {
            egui::Shape::Text(t) => *all += &format!("{}\n", t.galley.text()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| read(s, all)),
            _ => {}
        }
    }

    #[test]
    fn chaque_etat_s_affiche() {
        for size in [vec2(1280.0, 1600.0), vec2(683.0, 1600.0)] {
            for (name, mut l, words) in cases() {
                let ctx = egui::Context::default();
                theme::apply(&ctx);
                l.configuring.panel.toggle(&ctx);
                let mut text = String::new();
                for _ in 0..4 {
                    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), ..Default::default() };
                    let mut out = ctx.run_ui(input, |ui| l.show_configuring(ui.ctx()));
                    out.textures_delta.clear();
                    text.clear();
                    out.shapes.iter().for_each(|s| read(&s.shape, &mut text));
                }
                for w in words {
                    assert!(text.contains(w), "{name} {size:?} : « {w} » absent de :\n{text}");
                }
            }
        }
    }

    #[test]
    fn depot_cree_oublie_avec_son_compte() {
        let mut l = Library::with(Default::default(), None, None);
        l.configuring.created = Some((Host::Server, Address::parse("https://nas.exemple/a/b.git").unwrap()));
        l.account_changed();
        assert!(l.configuring.created.is_none());
    }
}
