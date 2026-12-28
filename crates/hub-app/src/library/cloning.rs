//! Panneau « Cloner » : choisir un dépôt du compte ou coller une adresse, choisir le dossier, suivre, annuler.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use eframe::egui::{self, Rect, RichText, Sense, Stroke, StrokeKind, pos2, vec2};
use hub_core::accounts::Accounts;
use hub_core::github::{self, Repository};
use hub_core::projects::Kind as ProjectKind;
use hub_core::vcs::{self, Address, Failure, Operation, Progress, Step};

use super::project::since;
use super::{Library, Pick, ago, size};
use crate::app::Page;
use crate::jobs::{Job, Poll};
use crate::overlay::{Panel, large_area, panel_scroll};
use crate::{icons, theme, widgets};

type Repositories = Result<(Vec<Repository>, bool), github::Failure>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Github,
    /// Serveur Forgejo de l'utilisateur.
    Server,
    Paste,
}

pub(super) struct Cloning {
    panel: Panel,
    source: Source,
    /// Gros fichiers déjà reçus par un clonage coupé.
    resume: vcs::Resume,
    repositories: Option<Repositories>,
    loading: Option<(Job<Repositories>, Arc<AtomicBool>)>,
    query: String,
    /// Adresse du dépôt choisi dans la liste.
    chosen: Option<String>,
    address: String,
    pub parent: String,
    name: String,
    /// Nom saisi par l'utilisateur : le choix d'un dépôt ne le remplace plus.
    named: bool,
    /// Le nom vient de la page d'un projet en ligne.
    online: bool,
    /// Dossier et nom déjà vérifiés, pour ne pas lire le disque à chaque image.
    target: Option<((String, String), hub_core::Result<PathBuf>)>,
    stage: Stage,
}

enum Stage {
    Form,
    Running {
        operation: Operation<PathBuf>,
        what: What,
        step: Step,
        since: Instant,
        cancelling: bool,
    },
    /// Annulé par l'utilisateur, ou raté.
    Stopped(What, Failure),
    Done {
        dir: PathBuf,
        address: String,
    },
}

#[derive(Clone)]
struct What {
    name: String,
    address: String,
    target: PathBuf,
}

pub(super) enum Do {
    Load,
    StopLoading,
    Connect,
    Choose,
    Start,
    Cancel,
    Again,
    Close,
    Show,
    Open,
}

impl Default for Cloning {
    fn default() -> Self {
        Cloning {
            panel: Panel::new("cloner"),
            source: Source::Github,
            resume: Default::default(),
            repositories: None,
            loading: None,
            query: String::new(),
            chosen: None,
            address: String::new(),
            parent: String::new(),
            name: String::new(),
            named: false,
            online: false,
            target: None,
            stage: Stage::Form,
        }
    }
}

impl Cloning {
    pub fn is_open(&self) -> bool {
        self.panel.is_open()
    }

    fn load(&mut self, ctx: &egui::Context, accounts: Accounts) {
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        self.repositories = None;
        let work: Box<dyn FnOnce() -> Repositories + Send> = match (self.source, accounts.github, accounts.forgejo) {
            (Source::Github, Some(github), _) => Box::new(move || github.repositories(&stop)),
            (Source::Server, _, Some(server)) => Box::new(move || server.repositories(&stop)),
            _ => return,
        };
        self.loading = Some((Job::start(ctx, work), cancel));
    }

    fn stop_loading(&mut self) {
        if let Some((_, cancel)) = self.loading.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    fn address(&self) -> hub_core::Result<Address> {
        Address::parse(if self.source == Source::Paste { &self.address } else { self.chosen.as_deref().unwrap_or_default() })
    }

    /// Dossier d'arrivée ; relu seulement si la saisie change.
    fn target(&mut self) -> &hub_core::Result<PathBuf> {
        let key = (self.parent.trim().to_owned(), self.name.trim().to_owned());
        if self.target.as_ref().is_none_or(|(k, _)| *k != key) {
            let result = vcs::destination(Path::new(&key.0), &key.1);
            self.target = Some((key, result));
        }
        &self.target.as_ref().expect("rempli juste au-dessus").1
    }

    fn propose(&mut self, name: &str) {
        if !self.named {
            self.name = name.to_owned();
        }
    }

    /// Texte du bouton de la bibliothèque : le clonage continue panneau fermé.
    pub fn label(&self) -> String {
        match &self.stage {
            Stage::Running { operation, .. } => match operation.progress().percent {
                Some(p) => t!(format!("Clonage… {p} %"), format!("Cloning… {p}%")),
                None => t!("Clonage…", "Cloning…").to_owned(),
            },
            Stage::Stopped(..) => t!("Clonage arrêté", "Cloning stopped").to_owned(),
            Stage::Done { .. } => t!("Clonage terminé", "Cloning done").to_owned(),
            Stage::Form => t!("Cloner", "Clone").to_owned(),
        }
    }

    /// Rien en cours, rien à montrer.
    pub fn at_rest(&self) -> bool {
        matches!(self.stage, Stage::Form)
    }

    pub fn running(&self) -> bool {
        matches!(self.stage, Stage::Running { .. })
    }

    /// Remplit le dossier et le nom pour un projet en ligne.
    pub(super) fn prepare(&mut self, name: &str, parent: String) {
        if self.parent.is_empty() {
            self.parent = parent;
        }
        (self.name, self.named, self.online) = (name.to_owned(), false, true);
        self.target = None;
    }

    /// Dossier du dépôt `address`, s'il vient d'arriver.
    pub(super) fn done(&self, address: &str) -> Option<&Path> {
        match &self.stage {
            Stage::Done { dir, address: a } if a == address => Some(dir),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(super) fn arrive(&mut self, dir: PathBuf, address: &str) {
        self.stage = Stage::Done { dir, address: address.into() };
    }

    pub(super) fn reset(&mut self) {
        self.stage = Stage::Form;
    }

    /// Sa page est ouverte : rien d'autre à montrer.
    pub(super) fn seen(&mut self, file: &Path) {
        if matches!(&self.stage, Stage::Done { dir, .. } if file.starts_with(dir)) {
            self.stage = Stage::Form;
        }
    }

    /// Raison de ne pas pouvoir télécharger ce dépôt.
    pub(super) fn not_ready(&mut self, address: &str) -> Option<String> {
        if self.running() {
            return Some(t!("Téléchargement en cours : attends la fin", "Download in progress: wait for the end").to_owned());
        }
        if self.done(address).is_some() {
            return Some(t!("Déjà téléchargé", "Already downloaded").to_owned());
        }
        if self.parent.trim().is_empty() || self.name.trim().is_empty() {
            return Some(t!("Choisis un dossier et un nom", "Choose a folder and a name").to_owned());
        }
        self.target().as_ref().err().map(|e| e.message.clone())
    }

    /// Ce que montre la page d'un projet en ligne : le dossier d'arrivée, puis l'avancement.
    pub(super) fn show_online(&mut self, ui: &mut egui::Ui, address: &str, name: &str, scanning: bool) -> Option<Do> {
        let mut action = None;
        match &self.stage {
            Stage::Running { operation, what, since, cancelling, .. } if what.address == address => {
                detail(ui, &format!("→ {}", what.target.display()));
                return running(ui, operation.progress(), *since, *cancelling);
            }
            Stage::Running { what, .. } => {
                hint(ui, &t!(format!("{} se télécharge : attends la fin.", what.name), format!("{} is downloading: wait for the end.", what.name)));
                // Sa fin vide le formulaire.
                (self.name, self.named) = (name.to_owned(), false);
                return None;
            }
            Stage::Done { dir, address: a } if a == address => {
                finished(ui, dir, false, scanning);
                return None;
            }
            Stage::Stopped(what, failure) if what.address == address && failure.kind != vcs::Kind::Cancelled => action = stopped(ui, failure),
            _ => {}
        }
        destination(ui, self, &mut action, false);
        trust(ui);
        action
    }

    pub fn cancel(&self) {
        if let Stage::Running { operation, .. } = &self.stage {
            operation.cancel();
        }
    }
}

impl Library {
    /// Comptes connectés : GitHub, puis le serveur de l'utilisateur.
    pub(super) fn signed_in(&self) -> (bool, bool) {
        let a = &self.accounts;
        (a.github.as_ref().is_some_and(|g| g.account().is_some()), a.forgejo.as_ref().is_some_and(|f| f.server().is_some()))
    }

    pub(super) fn toggle_cloning(&mut self, ctx: &egui::Context) {
        if self.cloning.parent.is_empty()
            && let Some(dir) = self.config.scan_dirs.first()
        {
            self.cloning.parent = dir.display().to_string();
        }
        self.cloning.target = None;
        // Le nom a pu servir à la page d'un projet en ligne.
        let name = self.cloning.address().map(|a| a.name().to_owned()).unwrap_or_default();
        if std::mem::take(&mut self.cloning.online) {
            self.cloning.named = false;
        }
        self.cloning.propose(&name);
        self.cloning.panel.toggle(ctx);
        let empty = !matches!(self.cloning.repositories, Some(Ok(_))) && self.cloning.loading.is_none();
        if self.cloning.is_open() && empty {
            // Un seul compte : sa liste d'abord.
            match (self.signed_in(), self.cloning.source) {
                ((false, true), Source::Github) => self.cloning.source = Source::Server,
                ((_, false), Source::Server) => self.cloning.source = Source::Github,
                _ => {}
            }
            self.load_repositories(ctx);
        }
    }

    fn load_repositories(&mut self, ctx: &egui::Context) {
        let (github, server) = self.signed_in();
        if (self.cloning.source == Source::Github && github) || (self.cloning.source == Source::Server && server) {
            self.cloning.load(ctx, self.accounts.clone());
        }
    }

    /// Compte changé : la liste était celle de l'ancien.
    pub fn account_changed(&mut self) {
        self.cloning.stop_loading();
        (self.cloning.repositories, self.cloning.chosen) = (None, None);
        // Créé sur l'ancien compte : un nouvel essai ne doit pas y relier le projet.
        self.configuring.created = None;
        self.online.clear();
    }

    pub(super) fn update_cloning(&mut self, ctx: &egui::Context) {
        let c = &mut self.cloning;
        if let Some((job, _)) = &c.loading {
            match job.poll() {
                Poll::Waiting => {}
                Poll::Done(list) => (c.repositories, c.loading) = (Some(list), None),
                Poll::Lost => c.loading = None,
            }
        }
        let Stage::Running { operation, what, step, since, .. } = &mut c.stage else { return };
        let done = operation.poll();
        if operation.progress().step != *step {
            (*step, *since) = (operation.progress().step, Instant::now());
        }
        match done {
            None => {}
            Some(Err(failure)) => c.stage = Stage::Stopped(what.clone(), failure),
            Some(Ok(dir)) => {
                let address = what.address.clone();
                self.online.arrived.insert(address.clone());
                c.stage = Stage::Done { dir: dir.clone(), address: address.clone() };
                // Le prochain clonage repart d'un formulaire vide.
                (c.named, c.chosen) = (false, None);
                c.name = self.online.name_to_offer(&address);
                c.address.clear();
                if !self.config.scan_dirs.iter().any(|d| dir.starts_with(d)) {
                    self.change(|c| c.scan_dirs.push(dir));
                }
                self.scan(ctx);
            }
        }
    }

    fn start_cloning(&mut self, ctx: &egui::Context) {
        // Relu au dernier moment : le dossier a pu être pris.
        self.cloning.target = None;
        let (Ok(address), Ok(target)) = (self.cloning.address(), self.cloning.target().clone()) else { return };
        self.begin(ctx, &address, &target);
    }

    /// Télécharge un projet en ligne, avec le dossier et le nom de sa page.
    pub(super) fn start_online(&mut self, ctx: &egui::Context, address: &str) {
        self.cloning.target = None;
        let (Ok(address), Ok(target)) = (Address::parse(address), self.cloning.target().clone()) else { return };
        self.begin(ctx, &address, &target);
    }

    pub(super) fn cancel_cloning(&mut self) {
        self.cloning.cancel();
        if let Stage::Running { cancelling, .. } = &mut self.cloning.stage {
            *cancelling = true;
        }
    }

    fn begin(&mut self, ctx: &egui::Context, address: &Address, target: &Path) {
        let what = What { name: address.name().to_owned(), address: address.as_str().to_owned(), target: target.to_path_buf() };
        let notify = ctx.clone();
        self.cloning.stage = match vcs::clone(address, target, self.token(true), &self.cloning.resume, move || notify.request_repaint()) {
            Ok(operation) => Stage::Running { operation, what, step: Step::Connecting, since: Instant::now(), cancelling: false },
            Err(failure) => Stage::Stopped(what, failure),
        };
    }

    /// Renvoie la page à ouvrir.
    pub fn show_cloning(&mut self, ctx: &egui::Context) -> Option<Page> {
        let mut panel = std::mem::replace(&mut self.cloning.panel, Panel::new("cloner"));
        let mut action = None;
        let signed_in = if panel.is_open() { self.signed_in() } else { (false, false) };
        // Projet arrivé dans la bibliothèque.
        let row = match &self.cloning.stage {
            Stage::Done { dir, .. } => self.rows.iter().position(|r| r.project.file.starts_with(dir)),
            _ => None,
        };
        let arrived = row.map(|i| (self.rows[i].project.kind(), self.unopenable(i).is_none()));
        let scanning = self.scanning.is_some();
        panel.show(ctx, large_area, |ui, bottom, opening| {
            if widgets::panel_head(ui, "", t!("Cloner", "Clone"), &icons::CLOSE, t!("Fermer (Échap)", "Close (Esc)")) {
                action = Some(Do::Close);
            }
            const FOOT: f32 = theme::ROW + theme::GAP + theme::GAP_INSET;
            let c = &mut self.cloning;
            panel_scroll(ui, bottom - FOOT, opening, |ui| {
                ui.spacing_mut().item_spacing.y = theme::GAP_INSET;
                let asked = match &c.stage {
                    Stage::Form => form(ui, c, signed_in),
                    Stage::Running { operation, what, since, cancelling, .. } => {
                        head(ui, what);
                        running(ui, operation.progress(), *since, *cancelling)
                    }
                    Stage::Stopped(what, failure) => {
                        if failure.kind != vcs::Kind::Cancelled {
                            head(ui, what);
                        }
                        stopped(ui, failure)
                    }
                    Stage::Done { dir, .. } => {
                        finished(ui, dir, row.is_some(), scanning);
                        None
                    }
                };
                action = asked.or(action.take());
            });
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.separator();
            ui.add_space(theme::GAP_INSET);
            ui.spacing_mut().item_spacing.y = theme::GAP;
            if let Some(a) = foot(ui, c, arrived) {
                action = Some(a);
            }
        });
        self.cloning.panel = panel;
        let action = action?;
        let open = matches!(action, Do::Open);
        match action {
            Do::Load => self.load_repositories(ctx),
            Do::StopLoading => self.cloning.stop_loading(),
            Do::Connect => {
                self.cloning.panel.close(ctx);
                self.wants_account = true;
            }
            Do::Choose => {
                self.want = Some((Pick::CloneDir, t!("Dossier où cloner le projet", "Folder to clone the project into").to_owned()));
                ctx.request_repaint();
            }
            Do::Start => self.start_cloning(ctx),
            Do::Cancel => self.cancel_cloning(),
            Do::Again => {
                (self.cloning.stage, self.cloning.target) = (Stage::Form, None);
            }
            Do::Close => {
                self.cloning.panel.close(ctx);
                if matches!(self.cloning.stage, Stage::Done { .. }) {
                    self.cloning.stage = Stage::Form;
                }
            }
            Do::Show | Do::Open => {
                let i = row?;
                self.cloning.panel.close(ctx);
                self.cloning.stage = Stage::Form;
                if open {
                    self.open(ctx, i);
                }
                return Some(Page::Project(self.rows[i].project.file.clone()));
            }
        }
        None
    }
}

fn form(ui: &mut egui::Ui, c: &mut Cloning, (github, server): (bool, bool)) -> Option<Do> {
    let mut action = None;
    let before = c.source;
    ui.horizontal(|ui| {
        ui.selectable_value(&mut c.source, Source::Github, "GitHub");
        if server {
            ui.selectable_value(&mut c.source, Source::Server, t!("Mon serveur", "My server"));
        }
        ui.selectable_value(&mut c.source, Source::Paste, t!("Coller une adresse", "Paste an address"));
    });
    if c.source == Source::Server && !server {
        c.source = Source::Github;
    }
    let paste = c.source == Source::Paste;
    if before != c.source && !paste {
        // La liste était celle de l'autre compte.
        c.stop_loading();
        (c.repositories, c.chosen) = (None, None);
        action = Some(Do::Load);
    }
    let mut ready = false;
    if paste {
        let label = ui.label(t!("Adresse du dépôt", "Repository address"));
        if field(ui, &mut c.address, ui.available_width(), before != c.source).labelled_by(label.id).changed()
            && let Ok(address) = Address::parse(&c.address)
        {
            c.propose(address.name());
        }
        match Address::parse(&c.address) {
            Err(e) if !c.address.trim().is_empty() => {
                ui.label(RichText::new(e.message).color(theme::DANGER()));
            }
            _ => hint(ui, t!("HTTPS ou SSH. Un compte n'est pas nécessaire pour une adresse publique.", "HTTPS or SSH. A public address needs no account.")),
        }
        ready = true;
    } else if c.source == Source::Github && !github {
        action = nothing(ui, t!("Aucun compte connecté", "No account signed in"), "", Some((t!("Connecter GitHub", "Sign in to GitHub"), Do::Connect)));
    } else if c.loading.is_some() {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(theme::ICON));
            ui.label(RichText::new(t!("Lecture de tes dépôts…", "Reading your repositories…")).font(theme::title_font(theme::BODY)));
            if ui.button(t!("Annuler", "Cancel")).clicked() {
                action = Some(Do::StopLoading);
            }
        });
    } else {
        match &c.repositories {
            None => action = nothing(ui, t!("Liste non lue", "List not read"), "", Some((t!("Lire la liste", "Read the list"), Do::Load))),
            Some(Err(e)) => {
                let title = if e.kind == github::Kind::Offline { t!("Hors ligne", "Offline") } else { t!("Dépôts indisponibles", "Repositories unavailable") };
                widgets::banner(ui, &icons::WARNING, theme::DANGER(), title, &e.error.message, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button(t!("Réessayer", "Try again")).clicked() {
                            action = Some(Do::Load);
                        }
                        if e.kind == github::Kind::SignedOut && ui.button(t!("Ouvrir le Compte", "Open Account")).clicked() {
                            action = Some(Do::Connect);
                        }
                    });
                    widgets::error_detail(ui, &e.error);
                });
            }
            Some(Ok((list, _))) if list.is_empty() => {
                action = nothing(ui, t!("Aucun dépôt sur ce compte", "No repository on this account"), "", None);
            }
            Some(Ok(_)) => {
                repositories(ui, c);
                ready = true;
            }
        }
    }
    if ready {
        destination(ui, c, &mut action, true);
        trust(ui);
    }
    action
}

fn repositories(ui: &mut egui::Ui, c: &mut Cloning) {
    const ROW: f32 = theme::ROW_TALL;
    let Some(Ok((list, cut))) = &c.repositories else { return };
    let label = t!("Filtrer les dépôts", "Filter repositories");
    let resp = ui.add(egui::TextEdit::singleline(&mut c.query).hint_text(label).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(13, 8)));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
    theme::focus_ring(ui.painter(), &resp, resp.rect, theme::RADIUS);
    let found: Vec<&Repository> = list.iter().filter(|r| hub_core::documents::matches(&format!("{}/{}", r.owner, r.name), &c.query)).collect();
    if found.is_empty() {
        hint(ui, t!("Aucun dépôt ne porte ce nom.", "No repository has this name."));
    }
    let mut chosen = None;
    egui::Frame::new().stroke(Stroke::new(1.0, theme::BORDER())).corner_radius(theme::RADIUS_BLOCK).inner_margin(theme::GAP_ICON - 1.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let area = egui::ScrollArea::vertical().id_salt("depots").max_height(4.5 * ROW).auto_shrink([false, true]);
        area.show_rows(ui, ROW, found.len(), |ui, rows| {
            for r in &found[rows] {
                if repository(ui, r, c.chosen.as_deref() == Some(&r.address), ROW) {
                    chosen = Some((r.address.clone(), r.name.clone()));
                }
            }
        });
    });
    if *cut {
        hint(ui, t!("Liste coupée aux 2 000 plus récents : colle l'adresse des autres.", "List cut to the 2,000 most recent: paste the address of the others."));
    }
    if let Some((address, name)) = chosen {
        c.chosen = Some(address);
        c.propose(&name);
    }
}

/// Une ligne ; vrai au clic.
fn repository(ui: &mut egui::Ui, r: &Repository, on: bool, height: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let who = if r.private { t!("Privé", "Private") } else { t!("Public", "Public") };
    let state = r.updated.map_or_else(|| who.to_owned(), |d| format!("{who} · {}", ago(since(d))));
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, format!("{}, {}, {state}", r.name, r.owner)));
    let p = ui.painter();
    let inner = rect.shrink(1.0);
    if on || resp.hovered() {
        p.rect_filled(inner, theme::RADIUS, theme::SURFACE_HI());
    }
    if on {
        p.rect_stroke(inner, theme::RADIUS, Stroke::new(2.0, theme::TEXT()), StrokeKind::Inside);
    }
    let center = pos2(rect.left() + theme::GAP + theme::ICON_BIG / 2.0, rect.center().y);
    let initial: String = r.owner.chars().next().into_iter().flat_map(char::to_uppercase).collect();
    p.circle(center, theme::ICON_BIG / 2.0, theme::SURFACE_HI(), Stroke::new(1.0, theme::CONTROL_BORDER()));
    p.text(center, egui::Align2::CENTER_CENTER, initial, theme::title_font(theme::DETAIL), theme::TEXT());
    let right = p.text(pos2(rect.right() - theme::GAP, rect.center().y), egui::Align2::RIGHT_CENTER, state, egui::FontId::proportional(theme::DETAIL), theme::TEXT_MUTED()).left();
    let left = rect.left() + 2.0 * theme::GAP + theme::ICON_BIG;
    for (text, font, color, y) in
        [(&r.name, theme::title_font(theme::BODY), theme::TEXT(), -theme::GAP), (&r.owner, egui::FontId::proportional(theme::DETAIL), theme::TEXT_MUTED(), theme::GAP + 1.0)]
    {
        let mut job = egui::text::LayoutJob::simple_singleline(text.clone(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - theme::GAP - left).max(0.0));
        let galley = p.layout_job(job);
        p.galley(pos2(left, rect.center().y + y - galley.size().y / 2.0), galley, color);
    }
    theme::focus_ring(p, &resp, inner, theme::RADIUS);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn destination(ui: &mut egui::Ui, c: &mut Cloning, action: &mut Option<Do>, summary: bool) {
    // Chaque nom reste près de son champ.
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = theme::GAP;
        let label = ui.label(t!("Dans le dossier", "In the folder"));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::GAP_INSET;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::plain(ui, t!("Choisir…", "Choose…")).clicked() {
                    *action = Some(Do::Choose);
                }
                field(ui, &mut c.parent, ui.available_width(), false).labelled_by(label.id);
            });
        });
    });
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = theme::GAP;
        let label = ui.label(t!("Nom du dossier", "Folder name"));
        if field(ui, &mut c.name, ui.available_width(), false).labelled_by(label.id).changed() {
            c.named = !c.name.is_empty();
        }
    });
    if c.name.trim().is_empty() || c.parent.trim().is_empty() {
        return;
    }
    match c.target() {
        Ok(_) if !summary => {}
        Ok(dir) => {
            let text = t!(format!("Le projet sera dans {}", dir.display()), format!("The project will be in {}", dir.display()));
            hint(ui, &text);
        }
        Err(e) => {
            ui.label(RichText::new(&e.message).color(theme::DANGER()));
        }
    }
}

fn field(ui: &mut egui::Ui, value: &mut String, width: f32, focus: bool) -> egui::Response {
    let edit = egui::TextEdit::singleline(value).align(egui::Align2::LEFT_CENTER).margin(egui::Margin::symmetric(13, 8));
    let resp = ui.add_sized([width, theme::ROW], edit);
    if focus {
        resp.request_focus();
    }
    theme::focus_ring(ui.painter(), &resp, resp.rect, theme::RADIUS);
    resp
}

/// Phrase d'explication.
pub(super) fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).color(theme::TEXT_MUTED()));
}

/// Date, chemin, auteur.
pub(super) fn detail(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(theme::DETAIL).color(theme::TEXT_MUTED()));
}

fn trust(ui: &mut egui::Ui) {
    widgets::banner(
        ui,
        &icons::WARNING,
        theme::ACCENT(),
        t!("Un projet peut contenir du code qui s'exécute à l'ouverture", "A project can contain code that runs when it opens"),
        t!("Ne télécharge et n'ouvre que des projets de personnes en qui tu as confiance.", "Only download and open projects from people you trust."),
        |_| {},
    );
}

fn nothing(ui: &mut egui::Ui, title: &str, text: &str, button: Option<(&str, Do)>) -> Option<Do> {
    let mut action = None;
    ui.vertical_centered(|ui| {
        ui.add_space(theme::GAP_BLOCK);
        ui.label(RichText::new(title).font(theme::title_font(theme::SECTION)));
        if !text.is_empty() {
            hint(ui, text);
        }
        if let Some((label, a)) = button
            && ui.button(label).clicked()
        {
            action = Some(a);
        }
    });
    action
}

fn head(ui: &mut egui::Ui, what: &What) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = theme::GAP_TIGHT;
        ui.label(RichText::new(&what.name).font(theme::title_font(theme::SECTION)));
        detail(ui, &format!("→ {}", what.target.display()));
    });
}

fn running(ui: &mut egui::Ui, p: Progress, since: Instant, cancelling: bool) -> Option<Do> {
    let mut action = None;
    if cancelling {
        ui.horizontal(|ui| spin(ui, t!("Annulation et nettoyage du dossier provisoire…", "Cancelling and cleaning up the temporary folder…")));
        return None;
    }
    let (n, label) = step(p.step);
    if gauge(ui, p, label, since, true) {
        action = Some(Do::Cancel);
    }
    hint(ui, &t!(format!("Étape {n} sur 3"), format!("Step {n} of 3")));
    trust(ui);
    action
}

fn spin(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Spinner::new().size(theme::ICON));
    ui.add(egui::Label::new(RichText::new(text).font(theme::title_font(theme::BODY))).wrap());
}

/// Étape en cours : octets, temps restant, barre. Vrai si l'utilisateur annule.
pub(super) fn gauge(ui: &mut egui::Ui, p: Progress, label: &str, since: Instant, can_cancel: bool) -> bool {
    let mut cancel = false;
    let text = match (p.bytes, p.percent) {
        // Git donne les octets reçus et la part faite, pas le total.
        (Some(b), Some(percent)) if percent > 0 => {
            let total = size(b * 100 / u64::from(percent));
            t!(format!("{label} : {} sur environ {total}", size(b)), format!("{label}: {} of about {total}", size(b)))
        }
        _ => format!("{label}…"),
    };
    ui.horizontal_wrapped(|ui| {
        spin(ui, &text);
        if let Some(left) = remaining(since.elapsed().as_secs(), p.percent) {
            detail(ui, &left);
        }
    });
    ui.horizontal(|ui| {
        let width = (ui.available_width() - if can_cancel { 150.0 } else { 60.0 }).max(80.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
        let percent = p.percent.unwrap_or(0);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, format!("{text} {percent} %")));
        ui.painter().rect_filled(rect, 3, theme::SURFACE_HI());
        let done = Rect::from_min_size(rect.min, vec2(width * f32::from(percent) / 100.0, 6.0));
        ui.painter().rect_filled(done, 3, theme::TEXT());
        let shown = p.percent.map_or("–".to_owned(), |n| t!(format!("{n} %"), format!("{n}%")));
        ui.add_sized([44.0, 18.0], egui::Label::new(shown));
        cancel = can_cancel && ui.button(t!("Annuler", "Cancel")).clicked();
    });
    // Le temps restant avance même sans nouvelle de Git.
    ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
    cancel
}

fn step(step: Step) -> (u8, &'static str) {
    match step {
        Step::Connecting => (1, t!("Connexion au serveur", "Connecting to the server")),
        Step::Preparing => (1, t!("Préparation par le serveur", "The server is preparing")),
        Step::Receiving | Step::Sending => (1, t!("Versions", "Versions")),
        Step::Assembling => (1, t!("Assemblage des versions", "Assembling versions")),
        Step::ReceivingAssets | Step::SendingAssets => (2, t!("Gros fichiers", "Large files")),
        Step::Files => (3, t!("Mise en place des fichiers", "Setting up files")),
    }
}

/// Estimation de l'étape en cours, une fois qu'elle est assez avancée.
fn remaining(elapsed: u64, percent: Option<u8>) -> Option<String> {
    let percent = percent.filter(|p| (5..100).contains(p) && elapsed >= 5).map(u64::from)?;
    let left = elapsed * (100 - percent) / percent;
    Some(match left / 60 {
        0 => t!("Moins d'une minute restante", "Less than a minute left").to_owned(),
        1 => t!("Environ 1 min restante", "About 1 min left").to_owned(),
        n => t!(format!("Environ {n} min restantes"), format!("About {n} min left")),
    })
}

fn stopped(ui: &mut egui::Ui, f: &Failure) -> Option<Do> {
    if f.kind == vcs::Kind::Cancelled {
        return nothing(ui, t!("Clonage annulé", "Cloning cancelled"), &f.error.message, None);
    }
    let title = match f.kind {
        vcs::Kind::Denied => t!("Accès refusé à ce dépôt", "Access denied to this repository"),
        vcs::Kind::Account => t!("Compte à vérifier", "Check your account"),
        vcs::Kind::DiskFull => t!("Disque plein", "Disk full"),
        vcs::Kind::MissingLfs => t!("Git LFS est absent de cette machine", "Git LFS is missing on this computer"),
        vcs::Kind::Offline => t!("Hors ligne", "Offline"),
        _ => t!("Téléchargement impossible", "Could not download"),
    };
    let mut action = None;
    widgets::banner(ui, &icons::WARNING, theme::DANGER(), title, &f.error.message, |ui| {
        if matches!(f.kind, vcs::Kind::Denied | vcs::Kind::Account) && ui.button(t!("Voir le compte", "See the account")).clicked() {
            action = Some(Do::Connect);
        }
        widgets::error_detail(ui, &f.error);
    });
    action
}

fn finished(ui: &mut egui::Ui, dir: &Path, found: bool, scanning: bool) {
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    ui.horizontal(|ui| {
        icons::show(ui, &icons::CHECK, theme::ICON_BIG, theme::TEXT());
        ui.label(RichText::new(t!(format!("{name} est téléchargé"), format!("{name} is downloaded"))).font(theme::title_font(theme::SECTION)));
    });
    detail(ui, &dir.display().to_string());
    if !found {
        if scanning {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(theme::ICON));
                ui.label(t!("Ajout à la bibliothèque…", "Adding to the library…"));
            });
        } else {
            ui.label(t!("Aucun projet trouvé dans ce dépôt.", "No project found in this repository."));
        }
    }
    trust(ui);
}

/// `arrived` : le projet est dans la bibliothèque ; sa sorte, et s'il peut s'ouvrir.
fn foot(ui: &mut egui::Ui, c: &mut Cloning, arrived: Option<(ProjectKind, bool)>) -> Option<Do> {
    let source = c.address().is_ok();
    let target = c.target().is_ok();
    let mut action = None;
    widgets::foot(ui, |ui| {
        let close = t!("Fermer", "Close");
        match &c.stage {
            Stage::Form => {
                if widgets::primary(ui, t!("Cloner", "Clone"), source && target).clicked() {
                    action = Some(Do::Start);
                }
                if ui.button(t!("Annuler", "Cancel")).clicked() {
                    action = Some(Do::Close);
                }
                match (source, target) {
                    (true, true) => "",
                    (true, false) => t!("Choisis un dossier libre.", "Choose a free folder."),
                    (false, _) if c.source == Source::Paste => t!("Colle l'adresse du dépôt.", "Paste the repository address."),
                    (false, _) => t!("Choisis d'abord un dépôt.", "Choose a repository first."),
                }
            }
            Stage::Running { .. } => {
                if ui.button(close).clicked() {
                    action = Some(Do::Close);
                }
                ""
            }
            Stage::Stopped(..) => {
                if widgets::primary(ui, t!("Recommencer", "Start again"), true).clicked() {
                    action = Some(Do::Again);
                }
                if ui.button(close).clicked() {
                    action = Some(Do::Close);
                }
                ""
            }
            Stage::Done { .. } => {
                if widgets::primary(ui, t!("Voir le projet", "See the project"), arrived.is_some()).clicked() {
                    action = Some(Do::Show);
                }
                let label = match arrived {
                    Some((ProjectKind::Plain, _)) => t!("Ouvrir le dossier", "Open the folder").to_owned(),
                    Some((kind, _)) => t!(format!("Ouvrir dans {}", kind.editor()), format!("Open in {}", kind.editor())),
                    None => t!("Ouvrir", "Open").to_owned(),
                };
                if ui.add_enabled(arrived.is_some_and(|a| a.1), egui::Button::new(label)).clicked() {
                    action = Some(Do::Open);
                }
                ""
            }
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Pos2, Shape, Vec2};
    use std::time::Duration;

    fn repository(name: &str, private: bool) -> Repository {
        let updated = Some(std::time::SystemTime::now() - Duration::from_secs(90_000));
        Repository { name: name.into(), owner: "sacha-exemple".into(), private, updated, address: format!("https://github.com/sacha-exemple/{name}.git") }
    }

    fn cloning(dir: &Path) -> Cloning {
        let list = vec![repository("lanterne-creuse", true), repository("signal-9", false), repository("col-du-givre", true)];
        Cloning { repositories: Some(Ok((list, false))), parent: dir.display().to_string(), ..Default::default() }
    }

    fn texts(size: Vec2, mut body: impl FnMut(&mut egui::Ui)) -> String {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut all = String::new();
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default() };
            let mut out = ctx.run_ui(input, &mut body);
            out.textures_delta.clear();
            all.clear();
            out.shapes.iter().for_each(|s| read(&s.shape, &mut all));
        }
        all
    }

    fn read(shape: &Shape, all: &mut String) {
        match shape {
            Shape::Text(t) => *all += &format!("{}\n", t.galley.text()),
            Shape::Vec(v) => v.iter().for_each(|s| read(s, all)),
            _ => {}
        }
    }

    fn failure(kind: vcs::Kind) -> Failure {
        Failure { kind, error: hub_core::Error::new("message", "détail") }
    }

    #[test]
    fn chaque_etat_s_affiche() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("signal-9/x")).unwrap();
        let half = Progress { step: Step::ReceivingAssets, percent: Some(40), bytes: Some(768_000_000), ..Default::default() };
        let old = Instant::now().checked_sub(Duration::from_secs(120)).unwrap();
        for size in [vec2(900.0, 900.0), vec2(600.0, 900.0)] {
            let show = |c: &mut Cloning, signed_in| {
                texts(size, |ui| {
                    form(ui, c, signed_in);
                    foot(ui, c, Some((ProjectKind::Unreal, true)));
                })
            };
            let has = |text: String, words: &[&str]| words.iter().for_each(|w| assert!(text.contains(w), "« {w} » absent de :\n{text}"));
            has(show(&mut cloning(dir.path()), (true, true)), &["lanterne-creuse", "Privé · il y a 1 jour", "Mon serveur", "Choisis d'abord un dépôt."]);
            has(show(&mut cloning(dir.path()), (false, false)), &["Aucun compte connecté"]);
            let mut taken = cloning(dir.path());
            (taken.chosen, taken.name) = (Some("https://github.com/sacha-exemple/signal-9.git".into()), "signal-9".into());
            has(show(&mut taken, (true, false)), &["Ce dossier existe déjà", "Choisis un dossier libre."]);
            let mut free = Cloning { source: Source::Paste, address: "https://exemple.fr/a/b.git".into(), name: "b".into(), ..cloning(dir.path()) };
            has(show(&mut free, (false, false)), &["Le projet sera dans", "s'exécute à l'ouverture"]);
            free.address = "file:///tmp/x".into();
            has(show(&mut free, (false, false)), &["Seules les adresses HTTPS et SSH"]);
            has(texts(size, |ui| _ = running(ui, half, old, false)), &["Gros fichiers : 768 Mo sur environ 1,9 Go", "40 %", "Environ 3 min restantes", "Étape 2 sur 3"]);
            has(texts(size, |ui| _ = running(ui, half, old, true)), &["Annulation et nettoyage"]);
            has(texts(size, |ui| _ = stopped(ui, &failure(vcs::Kind::Cancelled))), &["Clonage annulé"]);
            has(texts(size, |ui| _ = stopped(ui, &failure(vcs::Kind::MissingLfs))), &["Git LFS est absent"]);
            has(texts(size, |ui| finished(ui, dir.path(), false, false)), &["Aucun projet trouvé"]);
        }
    }

    #[test]
    fn nom_propose_sauf_si_deja_saisi() {
        let mut c = Cloning::default();
        c.propose("a");
        c.propose("b");
        assert_eq!(c.name, "b");
        (c.name, c.named) = ("Le mien".into(), true);
        c.propose("c");
        assert_eq!(c.name, "Le mien");
    }

    #[test]
    fn temps_restant() {
        for (elapsed, percent, text) in
            [(3, 50, None), (60, 2, None), (30, 50, Some("Moins d'une minute restante")), (60, 40, Some("Environ 1 min restante")), (60, 10, Some("Environ 9 min restantes"))]
        {
            assert_eq!(remaining(elapsed, Some(percent)).as_deref(), text);
        }
        assert_eq!(remaining(60, None), None);
    }
}
