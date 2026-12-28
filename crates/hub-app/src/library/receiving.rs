//! Panneau « Récupérer » : ce qui va changer, choix entre deux versions, confirmation, progression, fin. Un état par projet.

use std::path::{Path, PathBuf};
use std::time::Instant;

use eframe::egui::{self, RichText, Sense, pos2, vec2};
use hub_core::projects::{launch, running};
use hub_core::vcs::{self, Accepted, Change, ChangeKind, Choice, Conflict, Failure, Kind, Operation, Overview, Plan, Prepared, ReceivePlace, Received, Side, Step, Version};

use super::cloning::{detail, gauge, hint};
use super::project::since;
use super::{Library, ago, size, versions};
use crate::overlay::{Panel, large_area, panel_scroll};
use crate::{icons, theme, widgets};

const ROW: f32 = theme::ROW_TALL;
/// Phrase au-dessus de la liste, et son écart.
pub(super) const LIST_HEAD: f32 = theme::GAP_BLOCK + theme::GAP;

pub(super) struct Receiving {
    pub panel: Panel,
    /// Projet montré par le panneau.
    file: PathBuf,
    /// Remplacement à confirmer ; vrai une seule image : focus à donner à « Annuler ».
    confirm: Option<bool>,
    pick: Pick,
    stages: Stages,
    /// Fermeture du Hub demandée : elle attend la fin.
    quitting: bool,
}

/// Choix faits dans le panneau, gardés après une erreur.
#[derive(Default)]
struct Pick {
    choices: std::collections::BTreeMap<PathBuf, Choice>,
    /// Fichier montré à droite.
    shown: usize,
}

impl Pick {
    fn missing(&self, plan: &Plan) -> usize {
        plan.conflicts.iter().filter(|c| !self.choices.contains_key(&c.path)).count()
    }

    /// Fichiers d'ici que le serveur remplacera ou retirera.
    fn replaced<'a>(&self, plan: &'a Plan) -> Vec<&'a Path> {
        let theirs = plan.conflicts.iter().filter(|c| self.choices.get(&c.path) == Some(&Choice::Theirs) && c.mine.size.is_some());
        plan.in_the_way.iter().map(PathBuf::as_path).chain(theirs.map(|c| c.path.as_path())).collect()
    }
}

type Stages = std::collections::HashMap<PathBuf, Stage>;

enum Stage {
    /// Attend la fin d'une autre opération du Hub sur ce projet.
    Waiting,
    Checking(Operation<Prepared>),
    Ready(Prepared),
    Running {
        operation: Operation<Received>,
        plan: Plan,
        step: Step,
        since: Instant,
        cancelling: bool,
    },
    Failed(Failure, Option<Plan>),
    Done(Received),
}

enum Do {
    Check,
    Ask,
    Keep,
    Start { replace: bool },
    Cancel,
    Account,
    Backups(PathBuf),
    Close,
}

impl Default for Receiving {
    fn default() -> Self {
        Receiving { panel: Panel::new("recuperer"), file: PathBuf::new(), confirm: None, pick: Pick::default(), stages: Stages::new(), quitting: false }
    }
}

impl Receiving {
    /// Oublie ce qui est fini ou seulement lu, jamais une récupération en cours.
    pub fn forget(&mut self) {
        self.confirm = None;
        self.stages.retain(|_, s| !matches!(s, Stage::Ready(_) | Stage::Failed(..) | Stage::Done(_)));
    }

    pub fn is_open(&self) -> bool {
        self.panel.is_open()
    }

    /// Les fichiers de ce projet sont, ou vont être, remplacés.
    pub fn running(&self, file: &Path) -> bool {
        matches!(self.stages.get(file), Some(Stage::Running { .. }))
    }

    /// Projet dont les fichiers sont en train d'être remplacés ou remis en ordre : à ne pas interrompre.
    fn replacing(&self) -> Option<&PathBuf> {
        let now = |s: &Stage| match s {
            Stage::Checking(op) => op.progress().step == Step::Files,
            Stage::Running { operation, .. } => operation.progress().step == Step::Files,
            _ => false,
        };
        self.stages.iter().find(|(_, s)| now(s)).map(|(f, _)| f)
    }

    /// Issue pas encore vue : vrai si les versions sont récupérées, faux si la récupération s'est arrêtée.
    pub fn outcome(&self, file: &Path) -> Option<bool> {
        match self.stages.get(file)? {
            Stage::Done(_) => Some(true),
            Stage::Failed(..) => Some(false),
            _ => None,
        }
    }

    /// Le panneau a quelque chose à montrer : en cours, fini ou raté.
    pub fn pending(&self, file: &Path) -> bool {
        self.stages.contains_key(file)
    }

    /// Une opération tient ce projet.
    pub fn busy(&self, file: &Path) -> bool {
        matches!(self.stages.get(file), Some(Stage::Checking(_) | Stage::Running { .. }))
    }

    pub fn cancel(&self) {
        for stage in self.stages.values() {
            match stage {
                Stage::Checking(op) => op.cancel(),
                Stage::Running { operation, .. } => operation.cancel(),
                _ => {}
            }
        }
    }
}

impl Library {
    /// Fermeture demandée pendant le remplacement des fichiers : vrai s'il faut la retenir.
    pub fn hold_quit(&mut self, ctx: &egui::Context) -> bool {
        let (receiving, sending, setup) = (self.receiving.replacing().cloned(), self.sending.replacing().cloned(), self.configuring.working().cloned());
        if let Some(file) = &receiving {
            self.open_receiving(ctx, file);
        } else if let Some(file) = &sending {
            self.open_sending(ctx, file);
        } else if let Some(file) = &setup {
            self.open_setup(ctx, file);
        } else if self.branching.replacing() {
            // Rien à montrer de plus : l'image du projet dit ce qui se passe.
        } else {
            return self.hold_edit() || self.hold_task();
        }
        self.receiving.quitting = true;
        true
    }

    /// Une fermeture retenue attend une opération ou une réponse.
    pub fn leaving(&self) -> bool {
        self.receiving.quitting || self.editing.as_ref().is_some_and(|e| e.quitting || (e.refused && e.failed)) || self.tasks_leaving()
    }

    /// Une opération change un projet, ou un clonage est en cours.
    pub fn working(&self) -> bool {
        let busy = |file: &PathBuf| {
            self.receiving.running(file)
                || self.sending.running(file)
                || self.configuring.busy(file)
                || self.branching.busy(file)
                || self.plugging.busy(file)
                || self.reserving.busy(file)
        };
        self.rows.iter().any(|r| busy(&r.project.file)) || self.cloning.running()
    }

    /// Vrai une fois, quand la fermeture retenue peut se faire. Un échec garde le Hub ouvert, pour le montrer.
    pub fn may_quit(&mut self) -> bool {
        if !self.receiving.quitting
            || self.receiving.replacing().is_some()
            || self.sending.replacing().is_some()
            || self.configuring.working().is_some()
            || self.branching.replacing()
        {
            return false;
        }
        self.receiving.quitting = false;
        !matches!(self.receiving.stages.get(&self.receiving.file), Some(Stage::Failed(..))) && !self.sending.failed() && !self.configuring.failed() && !self.branching.failed()
    }

    pub fn receiving_open(&self) -> bool {
        self.receiving.is_open()
    }

    pub(super) fn open_receiving(&mut self, ctx: &egui::Context, file: &Path) {
        let r = &mut self.receiving;
        if r.file != file {
            r.pick = Pick::default();
        }
        (r.file, r.confirm) = (file.to_path_buf(), None);
        // Déjà en route ou fini panneau fermé : on y revient.
        r.stages.entry(file.to_path_buf()).or_insert(Stage::Waiting);
        if !r.is_open() {
            r.panel.toggle(ctx);
        }
        ctx.request_repaint();
    }

    pub(super) fn receive_place(&self, file: &Path) -> hub_core::Result<ReceivePlace> {
        Ok(ReceivePlace { project: file.to_path_buf(), backups: hub_core::paths::backups_dir()?, signature: self.config.signature.clone(), in_use: running::is_open })
    }

    pub(super) fn update_receiving(&mut self, ctx: &egui::Context) {
        for file in self.receiving.stages.keys().cloned().collect::<Vec<_>>() {
            let open = self.receiving.is_open() && self.receiving.file == file;
            let Some(mut stage) = self.receiving.stages.remove(&file) else { continue };
            let next = match &mut stage {
                Stage::Waiting if !open => None,
                Stage::Waiting
                    if self.servers.get(&file).is_some_and(|s| s.checking())
                        || self.sending.busy(&file)
                        || self.branching.busy(&file)
                        || self.reserving.busy(&file)
                        || self.plugging.busy(&file) =>
                {
                    Some(stage)
                }
                Stage::Waiting => Some(self.prepare(ctx, &file)),
                Stage::Checking(op) => match op.poll() {
                    None => Some(stage),
                    Some(Ok(p)) => {
                        self.known(&file, p.state.clone());
                        // Une remise en ordre doit être dite, même au retour.
                        (open || p.repaired.is_some()).then_some(Stage::Ready(p))
                    }
                    // Panneau rouvert pendant l'annulation.
                    Some(Err(f)) if f.kind == Kind::Cancelled => open.then_some(Stage::Waiting),
                    // Même panneau fermé : le message peut donner le dossier des copies de secours.
                    Some(Err(f)) => Some(Stage::Failed(f, None)),
                },
                Stage::Running { operation, plan, step, since, .. } => {
                    let done = operation.poll();
                    if operation.progress().step != *step {
                        (*step, *since) = (operation.progress().step, Instant::now());
                    }
                    match done {
                        None => Some(stage),
                        Some(Ok(r)) => {
                            match r.state.clone() {
                                Some(state) => self.known(&file, state),
                                None => self.enter_server(ctx, &file),
                            }
                            if let Some(docs) = self.docs.as_mut().filter(|d| d.project == file) {
                                docs.refresh(ctx);
                            }
                            self.refresh_notes(ctx, &file);
                            self.refresh_tasks(ctx, &file);
                            self.want_reservations(&file, true);
                            Some(Stage::Done(r))
                        }
                        Some(Err(f)) => {
                            let plan = std::mem::take(plan);
                            self.enter_server(ctx, &file);
                            if f.kind == Kind::Cancelled { open.then_some(Stage::Waiting) } else { Some(Stage::Failed(f, Some(plan))) }
                        }
                    }
                }
                Stage::Ready(_) | Stage::Failed(..) | Stage::Done(_) => Some(stage),
            };
            if let Some(next) = next {
                self.receiving.stages.insert(file, next);
            }
        }
    }

    /// Le serveur vient de répondre : la page et la liste le savent aussi.
    pub(super) fn known(&mut self, file: &Path, state: Overview) {
        let info = self.infos.entry(file.to_path_buf()).or_default();
        (info.git, info.checked) = (Some(Ok(Some(state.status()))), true);
        self.servers.entry(file.to_path_buf()).or_default().answered(state);
    }

    fn prepare(&mut self, ctx: &egui::Context, file: &Path) -> Stage {
        let notify = ctx.clone();
        let place = self.receive_place(file).map_err(Failure::from);
        match place.and_then(|p| vcs::prepare(p, self.token(false), move || notify.request_repaint())) {
            Ok(op) => Stage::Checking(op),
            Err(f) => Stage::Failed(f, None),
        }
    }

    fn start_receiving(&mut self, ctx: &egui::Context, file: &Path, replace: bool) {
        let plan = match self.receiving.stages.remove(file) {
            Some(Stage::Ready(Prepared { plan: Some(plan), .. })) => plan,
            Some(other) => {
                self.receiving.stages.insert(file.to_path_buf(), other);
                return;
            }
            None => return,
        };
        let notify = ctx.clone();
        let accepted = Accepted { replace, choices: self.receiving.pick.choices.clone() };
        let place = self.receive_place(file).map_err(Failure::from);
        let stage = match place.and_then(|p| vcs::receive(p, plan.clone(), accepted, self.token(true), move || notify.request_repaint())) {
            Ok(operation) => Stage::Running { operation, plan, step: Step::Connecting, since: Instant::now(), cancelling: false },
            Err(f) => Stage::Failed(f, Some(plan)),
        };
        self.receiving.stages.insert(file.to_path_buf(), stage);
    }

    pub fn show_receiving(&mut self, ctx: &egui::Context) {
        let file = self.receiving.file.clone();
        let was_open = self.receiving.is_open();
        let mut panel = std::mem::replace(&mut self.receiving.panel, Panel::new("recuperer"));
        // Lancé depuis le Hub : son éditeur n'est pas encore forcément visible.
        let opened = self.opening.iter().any(|(f, _)| *f == file);
        let name = hub_core::projects::name(&file);
        let mut action = None;
        let r = &mut self.receiving;
        // Échap répond « Annuler » à la question, sans fermer le panneau.
        if r.confirm.is_some() && panel.is_open() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            r.confirm = None;
        }
        panel.show(ctx, large_area, |ui, bottom, opening| {
            let deciding = matches!(r.stages.get(&file), Some(Stage::Ready(Prepared { plan: Some(p), .. })) if !p.conflicts.is_empty() && p.blocked.is_empty());
            let title = if deciding { t!("Deux versions à départager", "Two versions to choose from") } else { t!("Récupérer", "Get") };
            if head(ui, &name, title) {
                action = Some(Do::Close);
            }
            let Some(stage) = r.stages.get(&file) else { return };
            let asked = body(ui, stage, opened, r.confirm.is_some(), &mut r.pick, bottom - FOOT, opening);
            foot_line(ui);
            action = foot(ui, stage, opened, r.quitting, &r.pick, &mut r.confirm).or(asked).or(action.take());
        });
        self.receiving.panel = panel;
        match action {
            Some(Do::Check) => {
                self.receiving.confirm = None;
                self.receiving.stages.insert(file.clone(), Stage::Waiting);
                ctx.request_repaint();
            }
            Some(Do::Ask) => self.receiving.confirm = Some(true),
            Some(Do::Keep) => self.receiving.confirm = None,
            Some(Do::Start { replace }) => {
                self.receiving.confirm = None;
                self.start_receiving(ctx, &file, replace);
            }
            Some(Do::Cancel) => {
                if let Some(Stage::Running { operation, cancelling, .. }) = self.receiving.stages.get_mut(&file) {
                    operation.cancel();
                    *cancelling = true;
                }
            }
            Some(Do::Account) => {
                self.receiving.panel.close(ctx);
                self.wants_account = true;
            }
            Some(Do::Backups(dir)) => {
                // Un échec est dit sur la page du projet, visible une fois le panneau fermé.
                self.launched(&file, launch::open_folder(&dir));
                if self.open_error.is_some() {
                    self.receiving.panel.close(ctx);
                }
            }
            Some(Do::Close) => self.receiving.panel.close(ctx),
            None => {}
        }
        // Fermé, quelle que soit la façon : seule une récupération lancée continue.
        if was_open && !self.receiving.is_open() {
            match self.receiving.stages.get(&file) {
                Some(Stage::Checking(op)) => op.cancel(),
                Some(Stage::Running { .. }) | None => {}
                Some(_) => {
                    self.receiving.stages.remove(&file);
                    self.receiving.pick = Pick::default();
                }
            }
        }
    }
}

/// Hauteur du pied d'un panneau, filet compris.
pub(super) const FOOT: f32 = theme::ROW + theme::GAP + theme::GAP_INSET;

/// Projet, titre et croix. Vrai si l'utilisateur ferme.
pub(super) fn head(ui: &mut egui::Ui, project: &str, title: &str) -> bool {
    widgets::panel_head(ui, project, title, &icons::CLOSE, t!("Fermer (Échap)", "Close (Esc)"))
}

/// Filet entre le contenu et le pied.
pub(super) fn foot_line(ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.separator();
    ui.add_space(theme::GAP_INSET);
    ui.spacing_mut().item_spacing.y = theme::GAP;
}

/// Contenu, jusqu'à `bottom`.
fn body(ui: &mut egui::Ui, stage: &Stage, opened: bool, confirm: bool, pick: &mut Pick, bottom: f32, opening: bool) -> Option<Do> {
    let mut action = None;
    match stage {
        Stage::Waiting | Stage::Checking(_) => {
            let text = match stage {
                Stage::Checking(op) if op.progress().step == Step::Files => t!("Remise en ordre d'une récupération interrompue…", "Repairing an interrupted update…"),
                _ => t!("Vérification du serveur…", "Checking the server…"),
            };
            centre(ui, bottom, |ui| {
                ui.add(egui::Spinner::new().size(theme::ICON_BIG));
                ui.label(RichText::new(text).font(theme::title_font(theme::SECTION)));
            });
        }
        Stage::Ready(p) => match &p.plan {
            None => centre(ui, bottom, |ui| {
                repaired(ui, p, &mut action);
                big(ui, &icons::CHECK, if p.state.compared { t!("À jour", "Up to date") } else { t!("Rien à récupérer", "Nothing to get") });
                hint(
                    ui,
                    if !p.state.remote {
                        t!("Aucun serveur n'est relié à ce projet.", "No server is linked to this project.")
                    } else if p.state.compared {
                        t!("Rien à récupérer.", "Nothing to get.")
                    } else {
                        t!("Cette copie de travail n'existe pas sur le serveur.", "This working copy does not exist on the server.")
                    },
                );
                if let Some(d) = p.state.fetched {
                    let d = ago(since(d));
                    hint(ui, &t!(format!("Vérifié {d}."), format!("Checked {d}.")));
                }
                ui.add_space(theme::GAP_ICON);
                if ui.button(t!("Vérifier à nouveau", "Check again")).clicked() {
                    action = Some(Do::Check);
                }
            }),
            Some(plan) if !plan.blocked.is_empty() => {
                panel_scroll(ui, bottom, opening, |ui| {
                    ui.spacing_mut().item_spacing.y = theme::GAP_INSET;
                    repaired(ui, p, &mut action);
                    let text = t!(
                        "Un dossier d'ici est à la place d'un fichier du serveur, ou un autre outil a dit à Git d'ignorer ces fichiers. Déplace-les, puis vérifie à nouveau. Rien n'est remplacé.",
                        "A folder here takes the place of a server file, or another tool told Git to ignore these files. Move them, then check again. Nothing is replaced."
                    );
                    widgets::banner(ui, &icons::WARNING, theme::ACCENT(), t!("À déplacer d'abord", "To move first"), text, |ui| {
                        if ui.button(t!("Vérifier à nouveau", "Check again")).clicked() {
                            action = Some(Do::Check);
                        }
                    });
                    rows(ui, "bloques", plan.blocked.len(), f32::INFINITY, |i| Line::new(&icons::WARNING, &plan.blocked[i], String::new()));
                });
            }
            Some(plan) if !plan.conflicts.is_empty() => {
                let in_use = opened || p.in_use;
                if confirm && !in_use {
                    replacing(ui, &pick.replaced(plan));
                    ui.add_space(theme::GAP_INSET);
                }
                if in_use {
                    in_editor(ui, &mut action);
                    ui.add_space(theme::GAP_INSET);
                }
                repaired(ui, p, &mut action);
                deciding(ui, plan, pick, bottom, opening);
            }
            Some(plan) => {
                let in_use = opened || p.in_use;
                // Hors de la zone défilante : la question reste toujours visible.
                if confirm && !in_use {
                    replacing(ui, &pick.replaced(plan));
                    ui.add_space(theme::GAP_INSET);
                }
                details(ui, plan, false, bottom, opening, |ui| {
                    repaired(ui, p, &mut action);
                    if in_use {
                        in_editor(ui, &mut action);
                    }
                });
            }
        },
        Stage::Running { operation, plan, since, cancelling, .. } => details(ui, plan, false, bottom, opening, |ui| {
            let p = operation.progress();
            let text = match p.step {
                _ if *cancelling && p.step != Step::Files => t!("Annulation", "Cancelling"),
                Step::ReceivingAssets => t!("Gros fichiers", "Large files"),
                Step::Files => t!("Mise à jour des fichiers", "Updating files"),
                _ => t!("Préparation", "Preparing"),
            };
            // Les fichiers du projet sont en train d'être remplacés : trop tard pour arrêter proprement.
            if gauge(ui, p, text, *since, !*cancelling && p.step != Step::Files) {
                action = Some(Do::Cancel);
            }
        }),
        Stage::Failed(f, plan) => match plan {
            Some(plan) => details(ui, plan, true, bottom, opening, |ui| failed(ui, f, &mut action)),
            None => panel_scroll(ui, bottom, opening, |ui| failed(ui, f, &mut action)),
        },
        Stage::Done(r) => centre(ui, bottom, |ui| {
            let title = if r.versions == 1 {
                t!("1 version récupérée", "1 version received").to_owned()
            } else {
                t!(format!("{} versions récupérées", r.versions), format!("{} versions received", r.versions))
            };
            big(ui, &icons::CHECK, &title);
            let files = if r.files == 1 {
                t!("1 fichier mis à jour.", "1 file updated.").to_owned()
            } else {
                t!(format!("{} fichiers mis à jour.", r.files), format!("{} files updated.", r.files))
            };
            let kept = if r.state.as_ref().is_some_and(|s| s.changed > 0) { t!(" Tes changements locaux sont toujours là.", " Your local changes are still there.") } else { "" };
            hint(ui, &format!("{files}{kept}"));
            if let Some(dir) = &r.backup {
                ui.add_space(theme::GAP_ICON);
                if ui.button(t!("Ouvrir les copies de secours", "Open the backups")).clicked() {
                    action = Some(Do::Backups(dir.clone()));
                }
            }
        }),
    }
    action
}

pub(super) fn centre(ui: &mut egui::Ui, bottom: f32, body: impl FnOnce(&mut egui::Ui)) {
    let height = (bottom - ui.cursor().top()).max(120.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), height), egui::Layout::top_down(egui::Align::Center), |ui| {
        ui.set_min_height(height);
        ui.add_space((height * (1.0 - theme::GOLDEN) - theme::GAP_VOID).max(theme::GAP));
        ui.spacing_mut().item_spacing.y = theme::GAP;
        body(ui);
    });
}

pub(super) fn big(ui: &mut egui::Ui, icon: &icons::Icon, title: &str) {
    icons::show(ui, icon, theme::ICON_BIG, theme::TEXT());
    ui.label(RichText::new(title).font(theme::title_font(theme::SECTION)));
}

/// Fichiers à gauche, `more` puis les versions à droite ; l'un sous l'autre en fenêtre étroite.
fn details(ui: &mut egui::Ui, plan: &Plan, stopped: bool, bottom: f32, opening: bool, more: impl FnOnce(&mut egui::Ui)) {
    let title = match plan.changes.len() {
        0 => t!("Aucun fichier ne change.", "No file changes.").to_owned(),
        1 if stopped => t!("1 fichier à mettre à jour.", "1 file to update.").to_owned(),
        n if stopped => t!(format!("{n} fichiers à mettre à jour."), format!("{n} files to update.")),
        1 => t!("1 fichier sera mis à jour.", "1 file will be updated.").to_owned(),
        n => t!(format!("{n} fichiers seront mis à jour."), format!("{n} files will be updated.")),
    };
    let files = |ui: &mut egui::Ui, height: f32| {
        hint(ui, &title);
        rows(ui, "fichiers", plan.changes.len(), height, |i| change(&plan.changes[i]));
    };
    let side = |ui: &mut egui::Ui| {
        ui.spacing_mut().item_spacing.y = theme::GAP;
        let top = ui.cursor().top();
        more(ui);
        if ui.cursor().top() > top {
            ui.add_space(theme::GAP_BLOCK - theme::GAP);
        }
        let title = if plan.count == 1 {
            t!("1 version sur le serveur", "1 version on the server").to_owned()
        } else {
            t!(format!("{} versions sur le serveur", plan.count), format!("{} versions on the server", plan.count))
        };
        ui.label(RichText::new(title).font(theme::title_font(theme::BODY)));
        plan.versions.iter().for_each(|v| version(ui, v));
        if plan.count > plan.versions.len() {
            let n = plan.count - plan.versions.len();
            hint(ui, &t!(format!("et {n} de plus"), format!("and {n} more")));
        }
    };
    columns(ui, bottom, opening, true, theme::GOLDEN, files, side);
}

/// `list` à gauche, sur 62 %, et `side` à droite. En fenêtre étroite, l'un sous l'autre : `side` d'abord si `side_first`.
/// `list` reçoit la hauteur de la liste.
pub(super) fn columns(ui: &mut egui::Ui, bottom: f32, opening: bool, side_first: bool, split: f32, mut list: impl FnMut(&mut egui::Ui, f32), side: impl FnOnce(&mut egui::Ui)) {
    if ui.ctx().content_rect().width() < theme::NARROW_W {
        panel_scroll(ui, bottom, opening, |ui| {
            if !side_first {
                list(ui, 3.5 * ROW);
                ui.add_space(theme::GAP_BLOCK - theme::GAP);
                return side(ui);
            }
            side(ui);
            ui.add_space(theme::GAP_BLOCK - theme::GAP);
            // Au moins quelques lignes ; sinon jusqu'en bas du panneau, sans couper le cadre.
            list(ui, (bottom - ui.cursor().top() - LIST_HEAD).clamp(2.5 * ROW, 4.5 * ROW));
        });
        return;
    }
    let height = (bottom - ui.cursor().top()).max(120.0);
    let room = ui.available_width() - theme::GAP_BLOCK;
    let (wide, slim) = (room * split, room * (1.0 - split));
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP_BLOCK;
        ui.allocate_ui_with_layout(vec2(wide, height), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(wide);
            list(ui, height - LIST_HEAD);
        });
        ui.allocate_ui_with_layout(vec2(slim, height), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(slim);
            panel_scroll(ui, bottom, opening, side);
        });
    });
}

/// Une ligne de fichier.
pub(super) struct Line<'a> {
    pub icon: &'static icons::Icon,
    pub path: &'a Path,
    /// À droite, en toutes lettres.
    pub state: String,
    /// Case à cocher.
    pub checked: Option<bool>,
    /// Ligne à choisir dans une liste.
    pub chosen: Option<bool>,
}

impl<'a> Line<'a> {
    pub fn new(icon: &'static icons::Icon, path: &'a Path, state: String) -> Line<'a> {
        Line { icon, path, state, checked: None, chosen: None }
    }
}

fn change(c: &Change) -> Line<'_> {
    let (icon, state) = kind(c.kind, c.size);
    Line::new(icon, &c.path, state)
}

/// Icône, et « Modifié · 48 Mo ».
pub(super) fn kind(kind: ChangeKind, bytes: Option<u64>) -> (&'static icons::Icon, String) {
    let (icon, word) = match kind {
        ChangeKind::Added => (&icons::PLUS, t!("Ajouté", "Added")),
        ChangeKind::Modified => (&icons::PENCIL, t!("Modifié", "Modified")),
        ChangeKind::Deleted => (&icons::MINUS, t!("Supprimé", "Deleted")),
    };
    (icon, bytes.map_or_else(|| word.to_owned(), |s| format!("{word} · {}", size(s))))
}

/// Liste encadrée : seules les lignes visibles sont dessinées. Rend celle qui est cliquée.
pub(super) fn rows<'a>(ui: &mut egui::Ui, id: &str, n: usize, height: f32, get: impl Fn(usize) -> Line<'a>) -> Option<usize> {
    if n == 0 {
        return None;
    }
    let mut clicked = None;
    let all = n as f32 * ROW;
    let height = (height - 2.0 * theme::GAP_ICON).min(all);
    // Au clavier : la liste prend le focus si elle déborde, et les flèches la font défiler.
    let focus = ui.scope_id().with((id, "clavier"));
    let frame = egui::Frame::new().stroke(egui::Stroke::new(1.0, theme::BORDER())).corner_radius(theme::RADIUS_BLOCK).inner_margin(theme::GAP_ICON - 1.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let area = egui::ScrollArea::vertical().id_salt(id).max_height(height).min_scrolled_height(height).auto_shrink([false, true]);
        area.show_rows(ui, ROW, n, |ui, shown| {
            if ui.memory(|m| m.has_focus(focus)) {
                let down = |k| ui.input(|i| i.num_presses(k)) as f32;
                let lines = down(egui::Key::ArrowDown) - down(egui::Key::ArrowUp);
                let pages = down(egui::Key::PageDown) - down(egui::Key::PageUp);
                let by = lines * ROW + pages * (height - ROW);
                if by != 0.0 {
                    ui.scroll_with_delta(vec2(0.0, -by));
                }
            }
            for i in shown {
                if row(ui, &get(i)) {
                    clicked = Some(i);
                }
            }
        });
    });
    if all > height {
        let rect = frame.response.rect;
        let resp = ui.interact(rect, focus, Sense::focusable_noninteractive());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::List, true, t!("Fichiers", "Files")));
        if resp.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(focus, egui::EventFilter { vertical_arrows: true, ..Default::default() }));
        }
        theme::focus_ring(ui.painter(), &resp, rect, theme::RADIUS_BLOCK);
    }
    clicked
}

/// Vrai si elle est cliquée.
fn row(ui: &mut egui::Ui, line: &Line) -> bool {
    let Line { icon, path, state, checked, chosen } = line;
    let on = checked.or(*chosen);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), if on.is_some() { Sense::click() } else { Sense::hover() });
    let full = path.display().to_string();
    resp.widget_info(|| {
        let text = format!("{full}, {state}");
        match (checked, chosen) {
            (Some(on), _) => egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, text),
            (_, Some(on)) => egui::WidgetInfo::selected(egui::Role::RadioButton, true, *on, text),
            _ => egui::WidgetInfo::labeled(egui::Role::Label, true, text),
        }
    });
    let p = ui.painter();
    let inner = rect.shrink(1.0);
    if on.is_some() && (resp.hovered() || *chosen == Some(true)) {
        p.rect_filled(inner, theme::RADIUS, theme::SURFACE_HI());
    }
    if *chosen == Some(true) {
        p.rect_stroke(inner, theme::RADIUS, egui::Stroke::new(1.0, theme::TEXT()), egui::StrokeKind::Inside);
    }
    let y = rect.center().y;
    let mut x = rect.left() + theme::GAP;
    if let Some(on) = checked {
        check_box(p, pos2(x + theme::ICON_BIG / 2.0, y), *on);
        x += theme::ICON_BIG + theme::GAP;
    }
    icons::paint(p, egui::Rect::from_center_size(pos2(x + theme::ICON / 2.0, y), egui::Vec2::splat(theme::ICON)), icon, theme::TEXT_MUTED());
    let right = p.text(pos2(rect.right() - theme::GAP, y), egui::Align2::RIGHT_CENTER, state, egui::FontId::proportional(theme::DETAIL), theme::TEXT_MUTED()).left();
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let dir = path.parent().unwrap_or(Path::new("")).display().to_string();
    let at_root = dir.is_empty();
    let left = x + theme::ICON + theme::GAP;
    for (text, font, color, dy) in
        [(name, theme::title_font(theme::BODY), theme::TEXT(), -theme::GAP), (dir, egui::FontId::proportional(theme::DETAIL), theme::TEXT_FAINT(), theme::GAP + 1.0)]
    {
        // À la racine du dépôt, pas de dossier à dire : le nom est centré.
        if text.is_empty() {
            continue;
        }
        let dy = if at_root { 0.0 } else { dy };
        let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - theme::GAP - left).max(0.0));
        let galley = p.layout_job(job);
        p.galley(pos2(left, y + dy - galley.size().y / 2.0), galley, color);
    }
    let clicked = resp.clicked();
    theme::focus_ring(p, &resp, inner, theme::RADIUS);
    let resp = resp.on_hover_text(full);
    if on.is_some() {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    clicked
}

pub(super) fn check_box(p: &egui::Painter, center: egui::Pos2, on: bool) {
    let rect = egui::Rect::from_center_size(center, egui::Vec2::splat(theme::ICON_BIG));
    let (fill, border) = if on { (theme::TEXT(), theme::TEXT()) } else { (theme::BG(), theme::CONTROL_BORDER()) };
    p.rect(rect, 5, fill, egui::Stroke::new(1.0, border), egui::StrokeKind::Inside);
    if on {
        icons::paint(p, egui::Rect::from_center_size(center, egui::Vec2::splat(theme::ICON)), &icons::CHECK, theme::BG());
    }
}

/// Un choix par fichier : la liste à gauche, les deux versions du fichier montré à droite.
fn deciding(ui: &mut egui::Ui, plan: &Plan, pick: &mut Pick, bottom: f32, opening: bool) {
    let all = plan.conflicts.len();
    pick.shown = pick.shown.min(all - 1);
    let done = all - pick.missing(plan);
    let mut clicked = None;
    let mut chosen = None;
    let list = |ui: &mut egui::Ui, height: f32| {
        hint(ui, &t!(format!("{done} choix sur {all}"), format!("{done} of {all} chosen")));
        clicked = rows(ui, "en_double", all, height, |i| {
            let path = &plan.conflicts[i].path;
            let (icon, word) = match pick.choices.get(path) {
                None => (&icons::WARNING, t!("À choisir", "To choose")),
                Some(Choice::Mine) => (&icons::CHECK, t!("La mienne", "Mine")),
                Some(Choice::Theirs) => (&icons::CHECK, t!("Serveur", "Server")),
            };
            Line { chosen: Some(i == pick.shown), ..Line::new(icon, path, word.to_owned()) }
        });
    };
    let conflict = &plan.conflicts[pick.shown];
    let current = pick.choices.get(&conflict.path).copied();
    // Les deux versions se comparent côte à côte : la grande colonne est pour elles.
    columns(ui, bottom, opening, false, 1.0 - theme::GOLDEN, list, |ui| chosen = sides(ui, conflict, current));
    if let Some(i) = clicked {
        pick.shown = i;
    }
    if let Some(c) = chosen {
        pick.choices.insert(conflict.path.clone(), c);
    }
}

/// Largeur en dessous de laquelle une carte ne tient plus à côté de l'autre.
const SIDE: f32 = 233.0;

fn sides(ui: &mut egui::Ui, c: &Conflict, current: Option<Choice>) -> Option<Choice> {
    let mut chosen = None;
    ui.spacing_mut().item_spacing.y = theme::GAP_INSET;
    let name = c.path.file_name().unwrap_or_default().to_string_lossy();
    ui.add(egui::Label::new(RichText::new(name).font(theme::title_font(theme::SECTION))).truncate());
    let mine = if c.mine.size.is_none() {
        t!("Le fichier reste supprimé. Celui du serveur est copié en secours.", "The file stays deleted. The server's is backed up.")
    } else {
        t!("Celui du serveur est copié en secours.", "The server's is backed up.")
    };
    let theirs = match (c.mine.size, c.theirs.size) {
        (Some(_), None) => t!("Retire ton fichier du projet, après copie en secours.", "Removes your file from the project, after a backup."),
        (None, _) => t!("Le fichier revient dans ton projet.", "The file returns to your project."),
        _ => t!("Remplace ton fichier, après copie en secours.", "Replaces your file, after a backup."),
    };
    let cards =
        [(Choice::Mine, t!("Garder ma version", "Keep my version"), &c.mine, mine), (Choice::Theirs, t!("Prendre celle du serveur", "Take the server's"), &c.theirs, theirs)];
    // Côte à côte si la colonne le permet, à la même hauteur ; sinon l'une sous l'autre.
    let beside = ui.available_width() >= 2.0 * SIDE;
    let id = ui.scope_id().with(("hauteur", &c.path));
    let known: f32 = if beside { ui.data(|d| d.get_temp(id)).unwrap_or_default() } else { 0.0 };
    let mut tallest = 0.0_f32;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP_INSET;
        ui.columns(if beside { 2 } else { 1 }, |ui| {
            let last = ui.len() - 1;
            for (i, (choice, title, side, effect)) in cards.into_iter().enumerate() {
                let (clicked, height) = side_card(&mut ui[i.min(last)], title, side, effect, choice == Choice::Mine, current == Some(choice), known);
                tallest = tallest.max(height);
                if clicked {
                    chosen = Some(choice);
                }
            }
        });
    });
    if beside && (tallest - known).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(id, tallest));
        ui.ctx().request_discard("cartes de même hauteur");
    }
    detail(ui, t!("La version écartée va toujours dans les copies de secours de Git Medulla.", "The version you leave always goes to Git Medulla's backups."));
    if let Ok(dir) = hub_core::paths::backups_dir() {
        ui.add(egui::Label::new(RichText::new(dir.display().to_string()).small().monospace().color(theme::TEXT_MUTED())).wrap());
    }
    chosen
}

/// Toute la carte est un bouton. Vrai au clic.
fn side_card(ui: &mut egui::Ui, title: &str, side: &Side, effect: &str, mine: bool, on: bool, height: f32) -> (bool, f32) {
    let frame = egui::Frame::new().fill(theme::SURFACE_HI()).corner_radius(theme::RADIUS_BLOCK).inner_margin(theme::GAP_INSET).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(theme::GAP, theme::GAP_ICON);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(theme::ICON_BIG), Sense::hover());
            widgets::radio(ui.painter(), rect.center(), on);
            ui.label(RichText::new(title).font(theme::title_font(theme::BODY)));
        });
        let when = side.date.filter(|_| side.size.is_some() || !mine).map(|d| ago(since(d)));
        let who = if mine { t!("Toi", "You") } else { side.author.trim() };
        let parts = [Some(who.to_owned()).filter(|w| !w.is_empty()), when, Some(side.size.map_or_else(|| t!("supprimé", "deleted").to_owned(), size))];
        let who = parts.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        detail(ui, &who);
        if !side.message.is_empty() {
            ui.add(egui::Label::new(RichText::new(format!("« {} »", side.message))).truncate());
        }
        if let Some((n, first)) = side.lines.as_ref().filter(|(n, _)| *n > 0) {
            let more = if *n == 1 { t!("1 ligne différente", "1 different line").to_owned() } else { t!(format!("{n} lignes différentes"), format!("{n} different lines")) };
            detail(ui, &more);
            ui.add(egui::Label::new(RichText::new(first).small().monospace().color(theme::TEXT_MUTED())).truncate());
        }
        // Sans cela, une colonne étire les mots jusqu'au bord.
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| hint(ui, effect));
        // Toujours réservée : choisir ne change pas la hauteur.
        ui.horizontal(|ui| {
            ui.set_min_height(theme::ICON_BIG);
            if on {
                icons::show(ui, &icons::CHECK, theme::ICON, theme::TEXT());
                detail(ui, t!("Choisie", "Chosen"));
            }
        });
        let natural = ui.min_rect().height();
        let missing = height - (ui.cursor().top() - ui.min_rect().top());
        if missing > 0.0 {
            ui.set_min_height(missing);
        }
        (who, natural)
    });
    let (who, natural) = frame.inner;
    let rect = frame.response.rect;
    let resp = ui.interact(rect, ui.scope_id().with(("choix", mine)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, format!("{title}, {who}. {effect}")));
    let stroke = match (on, resp.hovered()) {
        (true, _) => egui::Stroke::new(2.0, theme::TEXT()),
        (false, true) => egui::Stroke::new(1.0, theme::TEXT_MUTED()),
        (false, false) => egui::Stroke::new(1.0, theme::BORDER()),
    };
    ui.painter().rect_stroke(rect, theme::RADIUS_BLOCK, stroke, egui::StrokeKind::Inside);
    theme::focus_ring(ui.painter(), &resp, rect, theme::RADIUS_BLOCK);
    let clicked = resp.clicked();
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    (clicked, natural)
}

pub(super) fn version(ui: &mut egui::Ui, v: &Version) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP;
        let (rect, _) = ui.allocate_exact_size(vec2(theme::ICON_BIG, theme::ROW), Sense::hover());
        versions::author_badge(ui.painter(), rect.center(), theme::ICON_BIG / 2.0, v.author.trim(), &v.email);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = theme::GAP_TIGHT;
            ui.add(egui::Label::new(RichText::new(v.author.trim()).font(theme::title_font(theme::BODY))).truncate());
            detail(ui, &format!("{} · {}", v.message, ago(since(v.date))));
        });
    });
}

fn in_editor(ui: &mut egui::Ui, action: &mut Option<Do>) {
    widgets::banner(
        ui,
        &icons::WARNING,
        theme::ACCENT(),
        t!("Ce projet est ouvert dans son éditeur, ferme-le", "This project is open in its editor, close it"),
        t!(
            "Il garde des assets ouverts : les remplacer maintenant pourrait les abîmer. Git Medulla ne ferme rien à ta place.",
            "It keeps assets open: replacing them now could damage them. Git Medulla closes nothing for you."
        ),
        |ui| {
            if ui.button(t!("Vérifier à nouveau", "Check again")).clicked() {
                *action = Some(Do::Check);
            }
        },
    );
}

fn replacing(ui: &mut egui::Ui, list: &[&Path]) {
    const SHOWN: usize = 6;
    let title = match list {
        [one] => {
            let name = one.file_name().unwrap_or_default().to_string_lossy();
            t!(format!("Remplacer {name} ?"), format!("Replace {name}?"))
        }
        _ => t!(format!("Remplacer {} fichiers ?", list.len()), format!("Replace {} files?", list.len())),
    };
    let text = if list.len() == 1 {
        t!(
            "Ton fichier sera copié dans les copies de secours de Git Medulla, puis prendra la version du serveur.",
            "Your file will be copied to Git Medulla's backups, then take the server's version."
        )
    } else {
        t!(
            "Tes fichiers seront copiés dans les copies de secours de Git Medulla, puis prendront la version du serveur.",
            "Your files will be copied to Git Medulla's backups, then take the server's version."
        )
    };
    widgets::banner(ui, &icons::WARNING, theme::DANGER(), &title, text, |ui| {
        for f in list.iter().take(SHOWN) {
            ui.label(RichText::new(f.display().to_string()).small().monospace());
        }
        if list.len() > SHOWN {
            hint(ui, &t!(format!("et {} de plus", list.len() - SHOWN), format!("and {} more", list.len() - SHOWN)));
        }
    });
}

fn repaired(ui: &mut egui::Ui, p: &Prepared, action: &mut Option<Do>) {
    if let Some(dir) = p.repaired.as_ref().and_then(|r| repair_banner(ui, r)) {
        *action = Some(Do::Backups(dir));
    }
}

/// Rend le dossier à ouvrir, au clic.
pub(super) fn repair_banner(ui: &mut egui::Ui, repair: &vcs::Repair) -> Option<PathBuf> {
    let mut open = None;
    let text = if repair.copies.is_some() {
        t!(
            "Le projet est de nouveau entier. Au moins un de tes fichiers est aussi dans les copies de secours : regarde s'il t'en manque un.",
            "The project is whole again. At least one of your files is also in the backups: check that none is missing."
        )
    } else {
        t!("Ce qu'elle avait changé a été annulé. Tes propres fichiers n'ont pas été touchés.", "What it had changed was undone. Your own files were not touched.")
    };
    widgets::banner(ui, &icons::CHECK, theme::CONTROL_BORDER(), t!("Récupération interrompue remise en ordre", "Interrupted update repaired"), text, |ui| {
        if let Some(dir) = &repair.copies
            && ui.button(t!("Ouvrir les copies de secours", "Open the backups")).clicked()
        {
            open = Some(dir.clone());
        }
    });
    open
}

fn failed(ui: &mut egui::Ui, f: &Failure, action: &mut Option<Do>) {
    if f.kind == Kind::InUse {
        return in_editor(ui, action);
    }
    let title = match f.kind {
        Kind::Offline => t!("Hors ligne", "Offline"),
        Kind::Denied => t!("Serveur : accès refusé", "Server: access denied"),
        Kind::Account => t!("Compte à vérifier", "Check your account"),
        Kind::DiskFull => t!("Récupération interrompue : disque plein", "Update stopped: disk full"),
        Kind::MissingLfs => t!("Git LFS est absent de cette machine", "Git LFS is missing on this computer"),
        Kind::Signature => t!("Nom ou e-mail manquant", "Name or email missing"),
        Kind::Changed => t!("Le projet a changé entre-temps", "The project changed meanwhile"),
        _ => t!("Récupération impossible", "Could not get the versions"),
    };
    widgets::banner(ui, &icons::WARNING, theme::DANGER(), title, &f.error.message, |ui| {
        ui.horizontal(|ui| {
            if ui.button(if f.kind == Kind::Changed { t!("Vérifier à nouveau", "Check again") } else { t!("Réessayer", "Try again") }).clicked() {
                *action = Some(Do::Check);
            }
            if matches!(f.kind, Kind::Denied | Kind::Account | Kind::Signature) && ui.button(t!("Ouvrir le Compte", "Open Account")).clicked() {
                *action = Some(Do::Account);
            }
        });
        widgets::error_detail(ui, &f.error);
    });
}

fn foot(ui: &mut egui::Ui, stage: &Stage, opened: bool, quitting: bool, pick: &Pick, confirm: &mut Option<bool>) -> Option<Do> {
    let mut action = None;
    widgets::foot(ui, |ui| {
        let plan = match stage {
            Stage::Ready(Prepared { plan: Some(plan), in_use, .. }) if plan.blocked.is_empty() => Some((plan, *in_use || opened)),
            _ => None,
        };
        let close = |ui: &mut egui::Ui, label: &str| ui.button(label).clicked().then_some(Do::Close);
        match (stage, plan) {
            (_, Some((_, false))) if confirm.is_some() => {
                if widgets::danger(ui, &icons::GET, t!("Copier puis remplacer", "Copy then replace"), true).clicked() {
                    action = Some(Do::Start { replace: true });
                }
                ui.add_space(theme::GAP_BLOCK - theme::GAP);
                let cancel = ui.button(t!("Annuler", "Cancel"));
                if *confirm == Some(true) {
                    cancel.request_focus();
                    *confirm = Some(false);
                }
                if cancel.clicked() {
                    action = Some(Do::Keep);
                }
                ""
            }
            (_, Some((plan, in_use))) => {
                let label = if plan.count == 1 {
                    t!("Récupérer 1 version", "Get 1 version").to_owned()
                } else {
                    t!(format!("Récupérer {} versions", plan.count), format!("Get {} versions", plan.count))
                };
                let missing = pick.missing(plan);
                let label = if plan.conflicts.is_empty() { label } else { t!("Appliquer mes choix", "Apply my choices").to_owned() };
                if widgets::primary(ui, &label, !in_use && missing == 0).clicked() {
                    action = Some(if pick.replaced(plan).is_empty() { Do::Start { replace: false } } else { Do::Ask });
                }
                action = action.take().or(close(ui, t!("Fermer", "Close")));
                if in_use {
                    t!("Ferme l'éditeur pour récupérer.", "Close the editor to get them.")
                } else if missing > 0 {
                    t!("Choisis une version pour chaque fichier. Rien n'est remplacé avant ce bouton.", "Choose a version for each file. Nothing is replaced before this button.")
                } else {
                    ""
                }
            }
            (Stage::Running { .. } | Stage::Checking(_), _) if quitting => {
                t!("Git Medulla se fermera dès que tes fichiers seront en place.", "Git Medulla will close once your files are in place.")
            }
            (Stage::Running { .. }, _) => {
                action = close(ui, t!("Fermer", "Close"));
                t!("N'ouvre pas le projet pendant la récupération.", "Do not open the project during the update.")
            }
            (Stage::Waiting | Stage::Checking(_), _) => {
                action = close(ui, t!("Annuler", "Cancel"));
                ""
            }
            (Stage::Done(_), _) => {
                if widgets::primary(ui, t!("Retour au projet", "Back to the project"), true).clicked() {
                    action = Some(Do::Close);
                }
                ""
            }
            _ => {
                action = close(ui, t!("Fermer", "Close"));
                ""
            }
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Pos2, Rect, Shape};
    use hub_core::vcs::Place;
    use std::time::{Duration, SystemTime};

    fn state() -> Overview {
        Overview { remote: true, compared: true, ..Default::default() }
    }

    fn plan(files: usize) -> Plan {
        let version = |message: &str, author: &str| Version {
            id: message.into(),
            author: author.into(),
            email: String::new(),
            message: message.into(),
            date: SystemTime::now() - Duration::from_secs(90_000),
            place: Place::Server,
        };
        let mut p = Plan::default();
        p.count = 2;
        p.versions = vec![version("Réglage du brouillard", "Camille"), version("Sons du port", "Alex")];
        p.changes = vec![
            Change { path: "Content/Audio/Vagues.wav".into(), kind: ChangeKind::Added, size: Some(8_000_000) },
            Change { path: "Content/Blueprints/BP_Bateau.uasset".into(), kind: ChangeKind::Modified, size: Some(180_000) },
            Change { path: "Vieux.uasset".into(), kind: ChangeKind::Deleted, size: None },
        ];
        for i in 3..files {
            p.changes.push(Change { path: format!("Content/Décor/Rocher_{i}.uasset").into(), kind: ChangeKind::Added, size: Some(1_200_000) });
        }
        p
    }

    fn conflict(path: &str, lines: Option<(usize, String)>, theirs: Option<u64>) -> Conflict {
        let date = Some(SystemTime::now() - Duration::from_secs(9_000));
        Conflict {
            path: path.into(),
            mine: Side { size: Some(212_000), date, lines, ..Default::default() },
            theirs: Side { size: theirs, date, author: "Camille".into(), message: "Réglage du brouillard".into(), lines: None },
        }
    }

    fn ready(plan: Option<Plan>) -> Prepared {
        Prepared { state: state(), plan, repaired: None, in_use: false }
    }

    /// Tous les états, avec les mots attendus.
    fn cases() -> Vec<(&'static str, Stage, Option<bool>, Vec<&'static str>)> {
        let failure = |kind, m: &str| Failure { kind, error: hub_core::Error::new(m, "write error: No space left on device") };
        let mut across = plan(3);
        across.in_the_way = vec!["Content/Audio/Vagues.wav".into()];
        let mut double = plan(3);
        double.conflicts = vec![conflict("Content/Blueprints/BP_Bateau.uasset", None, Some(180_000)), conflict("Docs/Notes.md", Some((2, "Phare : 1 tour en 8 s".into())), None)];
        let mut stuck = plan(3);
        stuck.blocked = vec!["Docs".into()];
        let done = Received { state: Some(Overview { changed: 3, ..state() }), versions: 2, files: 3, backup: Some("/x".into()) };
        vec![
            ("verification", Stage::Waiting, None, vec!["Vérification du serveur…", "Annuler"]),
            ("a-jour", Stage::Ready(ready(None)), None, vec!["À jour", "Rien à récupérer.", "Vérifier à nouveau", "Fermer"]),
            (
                "recevoir",
                Stage::Ready(ready(Some(plan(3)))),
                None,
                vec![
                    "3 fichiers seront mis à jour.",
                    "Vagues.wav",
                    "Content/Audio",
                    "Ajouté · 8,0 Mo",
                    "Supprimé",
                    "2 versions sur le serveur",
                    "Sons du port",
                    "Récupérer 2 versions",
                ],
            ),
            (
                "beaucoup",
                Stage::Ready(Prepared { repaired: Some(vcs::Repair { copies: Some("/x".into()) }), ..ready(Some(plan(4000))) }),
                None,
                vec!["4000 fichiers", "remise en ordre", "Ouvrir les copies de secours"],
            ),
            (
                "unreal",
                Stage::Ready(Prepared { in_use: true, ..ready(Some(plan(3))) }),
                None,
                vec!["Ce projet est ouvert dans son éditeur, ferme-le", "Ferme l'éditeur pour récupérer."],
            ),
            ("remplacer", Stage::Ready(ready(Some(across))), Some(false), vec!["Remplacer Vagues.wav ?", "Copier puis remplacer", "Annuler"]),
            (
                "conflit",
                Stage::Ready(ready(Some(double))),
                None,
                vec![
                    "Deux versions à départager",
                    "0 choix sur 2",
                    "À choisir",
                    "Garder ma version",
                    "Prendre celle du serveur",
                    "« Réglage du brouillard »",
                    "Appliquer mes choix",
                ],
            ),
            ("bloque", Stage::Ready(ready(Some(stuck))), None, vec!["À déplacer d'abord", "Vérifier à nouveau"]),
            (
                "erreur",
                Stage::Failed(failure(Kind::DiskFull, "Le disque est plein. Libère de la place, puis réessaie. Tous tes fichiers sont comme avant."), Some(plan(3))),
                None,
                vec!["disque plein", "comme avant", "Réessayer", "Détail technique"],
            ),
            ("signature", Stage::Failed(failure(Kind::Signature, "Ton nom manque."), None), None, vec!["Nom ou e-mail manquant", "Ouvrir le Compte"]),
            (
                "recupere",
                Stage::Done(done),
                None,
                vec!["2 versions récupérées", "3 fichiers mis à jour. Tes changements locaux sont toujours là.", "Ouvrir les copies de secours", "Retour au projet"],
            ),
        ]
    }

    fn library(stage: Stage, confirm: Option<bool>) -> Library {
        let mut l = Library::with(Default::default(), None, None);
        let file = PathBuf::from("/jeux/Lanterne Creuse.uproject");
        l.receiving.stages.insert(file.clone(), stage);
        (l.receiving.file, l.receiving.confirm) = (file, confirm);
        l
    }

    fn read(shape: &Shape, all: &mut String) {
        match shape {
            Shape::Text(t) => *all += &format!("{}\n", t.galley.text()),
            Shape::Vec(v) => v.iter().for_each(|s| read(s, all)),
            _ => {}
        }
    }

    #[test]
    fn chaque_etat_s_affiche() {
        for size in [vec2(1280.0, 800.0), vec2(683.0, 1000.0)] {
            for (name, stage, confirm, words) in cases() {
                let ctx = egui::Context::default();
                theme::apply(&ctx);
                let mut l = library(stage, confirm);
                l.receiving.panel.toggle(&ctx);
                let mut text = String::new();
                for _ in 0..4 {
                    let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default() };
                    let mut out = ctx.run_ui(input, |ui| l.show_receiving(ui.ctx()));
                    out.textures_delta.clear();
                    text.clear();
                    out.shapes.iter().for_each(|s| read(&s.shape, &mut text));
                }
                for w in words {
                    assert!(text.contains(w), "{name} {size:?} : « {w} » absent de :\n{text}");
                }
                assert!(l.receiving.is_open());
            }
        }
    }

    #[test]
    fn choix_complets_avant_de_remplacer() {
        let mut p = plan(3);
        p.conflicts = vec![conflict("a.uasset", None, Some(1)), conflict("b.uasset", None, None)];
        let mut pick = Pick::default();
        assert_eq!(pick.missing(&p), 2);
        pick.choices.insert("a.uasset".into(), Choice::Mine);
        // Un choix fait pour un fichier qui n'est plus en double ne compte pas.
        pick.choices.insert("autre".into(), Choice::Theirs);
        assert!(pick.missing(&p) == 1 && pick.replaced(&p).is_empty());
        pick.choices.insert("b.uasset".into(), Choice::Theirs);
        assert_eq!((pick.missing(&p), pick.replaced(&p)), (0, vec![Path::new("b.uasset")]));
    }

    #[test]
    fn ferme_seule_une_recuperation_lancee_reste() {
        let ctx = egui::Context::default();
        let mut l = library(Stage::Ready(ready(Some(plan(3)))), None);
        let file = l.receiving.file.clone();
        l.receiving.panel.toggle(&ctx);
        l.receiving.panel.close(&ctx);
        l.update_receiving(&ctx);
        assert!(l.receiving.pending(&file) && !l.receiving.busy(&file));
        l.receiving.stages.insert(file.clone(), Stage::Waiting);
        l.update_receiving(&ctx);
        assert!(!l.receiving.pending(&file), "rien n'est vérifié panneau fermé");
    }

    #[test]
    fn echap_annule_la_question_et_les_fleches_defilent() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut l = library(Stage::Ready(ready(Some(plan(4000)))), Some(false));
        l.receiving.panel.toggle(&ctx);
        let frame = |l: &mut Library, key: Option<egui::Key>| {
            let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }).into_iter().collect();
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))), events, ..Default::default() };
            let mut text = String::new();
            let mut out = ctx.run_ui(input, |ui| l.show_receiving(ui.ctx()));
            out.textures_delta.clear();
            out.shapes.iter().for_each(|s| read(&s.shape, &mut text));
            text
        };
        frame(&mut l, None);
        frame(&mut l, Some(egui::Key::Escape));
        assert!(l.receiving.confirm.is_none() && l.receiving.is_open());
        // Tab jusqu'à la liste, puis plusieurs pages.
        for _ in 0..8 {
            frame(&mut l, Some(egui::Key::Tab));
            for _ in 0..3 {
                frame(&mut l, Some(egui::Key::PageDown));
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(10));
            frame(&mut l, None);
        }
        assert!(!frame(&mut l, None).contains("Vagues.wav"), "la liste a défilé");
        frame(&mut l, Some(egui::Key::Escape));
        assert!(!l.receiving.is_open());
    }
}
