//! Panneau « Envoyer » : fichiers à cocher, message, puis vérifier, récupérer, envoyer. Un état par projet.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use eframe::egui::{self, Rect, RichText, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use hub_core::projects::launch;
use hub_core::vcs::{self, Failure, Kind, Operation, Order, Ready, Reservation, Sent, Step};

use super::cloning::{detail, gauge, hint};
use super::receiving::{FOOT, Line, big, centre, check_box, columns, foot_line, head, kind, repair_banner, rows};
use super::{Library, project::since, reserving};
use crate::overlay::{Panel, large_area, panel_scroll};
use crate::{icons, theme, widgets};

pub(super) struct Sending {
    pub panel: Panel,
    file: PathBuf,
    stages: HashMap<PathBuf, Stage>,
    /// Message de chaque projet, gardé tant qu'il n'est pas envoyé.
    messages: HashMap<PathBuf, String>,
    /// Fichiers décochés du projet montré.
    left_out: HashSet<PathBuf>,
}

enum Stage {
    /// Attend la fin d'une autre opération du Hub sur ce projet.
    Waiting,
    Reading(Operation<Ready>),
    Ready(Ready),
    Running {
        operation: Operation<Sent>,
        ready: Ready,
        step: Step,
        since: Instant,
        cancelling: bool,
    },
    Failed(Failure),
    /// Envoi, son message et ses fichiers.
    Done(Sent, String, Vec<PathBuf>),
}

enum Do {
    Read,
    Send,
    Cancel,
    Account,
    Receive,
    Configure,
    Backups(PathBuf),
    Release(Vec<String>),
    /// Décocher ces fichiers.
    Uncheck(Vec<PathBuf>),
    Close,
}

impl Default for Sending {
    fn default() -> Self {
        Sending { panel: Panel::new("envoyer"), file: PathBuf::new(), stages: HashMap::new(), messages: HashMap::new(), left_out: HashSet::new() }
    }
}

impl Sending {
    /// Oublie ce qui est fini ou seulement lu, jamais un envoi en cours.
    pub fn forget(&mut self) {
        self.stages.retain(|_, s| !matches!(s, Stage::Ready(_) | Stage::Failed(_) | Stage::Done(..)));
    }

    pub fn is_open(&self) -> bool {
        self.panel.is_open()
    }

    pub fn running(&self, file: &Path) -> bool {
        matches!(self.stages.get(file), Some(Stage::Running { .. }))
    }

    pub fn pending(&self, file: &Path) -> bool {
        self.stages.contains_key(file)
    }

    pub fn busy(&self, file: &Path) -> bool {
        matches!(self.stages.get(file), Some(Stage::Reading(_) | Stage::Running { .. }))
    }

    /// Des fichiers du projet sont en train d'être remplacés : à ne pas interrompre.
    pub fn replacing(&self) -> Option<&PathBuf> {
        let now = |s: &Stage| match s {
            Stage::Reading(op) => op.progress().step == Step::Files,
            Stage::Running { operation, .. } => operation.progress().step == Step::Files,
            _ => false,
        };
        self.stages.iter().find(|(_, s)| now(s)).map(|(f, _)| f)
    }

    /// Le panneau montre un échec.
    pub fn failed(&self) -> bool {
        self.is_open() && matches!(self.stages.get(&self.file), Some(Stage::Failed(_)))
    }

    pub fn cancel(&self) {
        for stage in self.stages.values() {
            match stage {
                Stage::Reading(op) => op.cancel(),
                Stage::Running { operation, .. } => operation.cancel(),
                _ => {}
            }
        }
    }

    fn chosen(&self, ready: &Ready) -> Vec<PathBuf> {
        ready.files.iter().filter(|f| !self.left_out.contains(&f.path)).map(|f| f.path.clone()).collect()
    }
}

impl Library {
    pub fn sending_open(&self) -> bool {
        self.sending.is_open()
    }

    pub(super) fn open_sending(&mut self, ctx: &egui::Context, file: &Path) {
        let s = &mut self.sending;
        if s.file != file {
            s.left_out.clear();
        }
        s.file = file.to_path_buf();
        s.stages.entry(file.to_path_buf()).or_insert(Stage::Waiting);
        if !s.is_open() {
            s.panel.toggle(ctx);
        }
        // Pour avertir si un fichier est réservé par quelqu'un d'autre.
        self.want_reservations(file, false);
        ctx.request_repaint();
    }

    pub(super) fn update_sending(&mut self, ctx: &egui::Context) {
        for file in self.sending.stages.keys().cloned().collect::<Vec<_>>() {
            let open = self.sending.is_open() && self.sending.file == file;
            let Some(mut stage) = self.sending.stages.remove(&file) else { continue };
            let next = match &mut stage {
                Stage::Waiting if !open => None,
                Stage::Waiting
                    if self.servers.get(&file).is_some_and(|s| s.checking())
                        || self.receiving.busy(&file)
                        || self.branching.busy(&file)
                        || self.reserving.busy(&file)
                        || self.plugging.busy(&file) =>
                {
                    Some(stage)
                }
                Stage::Waiting => Some(self.read_changes(ctx, &file)),
                Stage::Reading(op) => match op.poll() {
                    None => Some(stage),
                    Some(Ok(r)) => {
                        if r.unreachable.is_none() {
                            self.known(&file, r.state.clone());
                        }
                        (open || r.repaired.is_some()).then_some(Stage::Ready(r))
                    }
                    Some(Err(f)) if f.kind == Kind::Cancelled => open.then_some(Stage::Waiting),
                    Some(Err(f)) => Some(Stage::Failed(f)),
                },
                Stage::Running { operation, step, since, ready, .. } => {
                    let done = operation.poll();
                    if operation.progress().step != *step {
                        (*step, *since) = (operation.progress().step, Instant::now());
                    }
                    match done {
                        None => Some(stage),
                        Some(done) => {
                            // Même en échec : des nouveautés ont pu arriver, ou la version être prête ici.
                            if let Some(docs) = self.docs.as_mut().filter(|d| d.project == file) {
                                docs.refresh(ctx);
                            }
                            self.refresh_notes(ctx, &file);
                            self.refresh_tasks(ctx, &file);
                            match done {
                                Ok(sent) => {
                                    match sent.state.clone() {
                                        Some(state) => self.known(&file, state),
                                        None => self.enter_server(ctx, &file),
                                    }
                                    let message = self.sending.messages.remove(&file).unwrap_or_default();
                                    self.want_reservations(&file, true);
                                    let files = if sent.files > 0 { self.sending.chosen(ready) } else { Vec::new() };
                                    Some(Stage::Done(sent, message, files))
                                }
                                Err(f) => {
                                    self.enter_server(ctx, &file);
                                    if f.kind == Kind::Cancelled { open.then_some(Stage::Waiting) } else { Some(Stage::Failed(f)) }
                                }
                            }
                        }
                    }
                }
                Stage::Ready(_) | Stage::Failed(_) | Stage::Done(..) => Some(stage),
            };
            if let Some(next) = next {
                self.sending.stages.insert(file, next);
            }
        }
    }

    fn booked(&self, file: &Path) -> Booked {
        match self.sending.stages.get(file) {
            Some(Stage::Ready(r)) => {
                let chosen = r.files.iter().map(|f| f.path.as_path()).filter(|p| !self.sending.left_out.contains(*p)).collect();
                Booked { taken: self.reserving.taken(file, &chosen).into_iter().cloned().collect(), ..Default::default() }
            }
            Some(Stage::Done(_, _, files)) => {
                Booked { mine: self.reserving.mine(file, files), busy: self.reserving.busy(file), failure: self.reserving.failure(file).cloned(), ..Default::default() }
            }
            _ => Booked::default(),
        }
    }

    fn read_changes(&mut self, ctx: &egui::Context, file: &Path) -> Stage {
        let notify = ctx.clone();
        let place = self.receive_place(file).map_err(Failure::from);
        match place.and_then(|p| vcs::changes(p, self.token(false), move || notify.request_repaint())) {
            Ok(op) => Stage::Reading(op),
            Err(f) => Stage::Failed(f),
        }
    }

    fn start_sending(&mut self, ctx: &egui::Context, file: &Path) {
        let Some(stage) = self.sending.stages.remove(file) else { return };
        let Stage::Ready(ready) = stage else {
            self.sending.stages.insert(file.to_path_buf(), stage);
            return;
        };
        let files = self.sending.chosen(&ready);
        let message = self.sending.messages.get(file).cloned().unwrap_or_default();
        let notify = ctx.clone();
        let place = self.receive_place(file).map_err(Failure::from);
        let stage = match place.and_then(|p| vcs::send(p, Order { files, message }, self.token(true), move || notify.request_repaint())) {
            Ok(operation) => Stage::Running { operation, ready, step: Step::Connecting, since: Instant::now(), cancelling: false },
            Err(f) => Stage::Failed(f),
        };
        self.sending.stages.insert(file.to_path_buf(), stage);
    }

    pub fn show_sending(&mut self, ctx: &egui::Context) {
        let file = self.sending.file.clone();
        let was_open = self.sending.is_open();
        let mut panel = std::mem::replace(&mut self.sending.panel, Panel::new("envoyer"));
        let opened = self.opening.iter().any(|(f, _)| *f == file);
        let signed = self.config.signature.is_complete();
        let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let mut action = None;
        let booked = self.booked(&file);
        let s = &mut self.sending;
        panel.show(ctx, large_area, |ui, bottom, opening| {
            if head(ui, &name, t!("Envoyer", "Send")) {
                action = Some(Do::Close);
            }
            let Some(stage) = s.stages.get(&file) else { return };
            let message = s.messages.entry(file.clone()).or_default();
            let asked = body(ui, stage, message, &mut s.left_out, &booked, signed, opened, bottom - FOOT, opening);
            foot_line(ui);
            action = foot(ui, stage, message, &s.left_out, signed, opened).or(asked).or(action.take());
        });
        self.sending.panel = panel;
        let mut close = false;
        match action {
            Some(Do::Read) => {
                self.sending.stages.insert(file.clone(), Stage::Waiting);
                ctx.request_repaint();
            }
            Some(Do::Send) => self.start_sending(ctx, &file),
            Some(Do::Cancel) => {
                if let Some(Stage::Running { operation, cancelling, .. }) = self.sending.stages.get_mut(&file) {
                    operation.cancel();
                    *cancelling = true;
                }
            }
            Some(Do::Backups(dir)) => {
                self.launched(&file, launch::open_folder(&dir));
                close = self.open_error.is_some();
            }
            Some(Do::Release(ids)) => self.release(ctx, &file, ids, false),
            Some(Do::Uncheck(files)) => self.sending.left_out.extend(files),
            Some(Do::Close) => close = true,
            // Un seul panneau à la fois : celui-ci laisse la place.
            Some(Do::Account) => (close, self.wants_account) = (true, true),
            Some(Do::Receive) => {
                close = true;
                self.open_receiving(ctx, &file);
            }
            Some(Do::Configure) => {
                close = true;
                self.open_setup(ctx, &file);
            }
            None => {}
        }
        if close {
            self.sending.panel.close(ctx);
        }
        if was_open && !self.sending.is_open() {
            match self.sending.stages.get(&file) {
                Some(Stage::Reading(op)) => op.cancel(),
                Some(Stage::Running { .. }) | None => {}
                Some(_) => _ = self.sending.stages.remove(&file),
            }
        }
    }
}

/// Réservations qui concernent cet envoi.
#[derive(Default)]
struct Booked {
    /// Fichiers cochés, réservés par quelqu'un d'autre.
    taken: Vec<Reservation>,
    /// À libérer, une fois envoyés.
    mine: Vec<String>,
    busy: bool,
    failure: Option<Failure>,
}

/// Ce qui empêche d'envoyer, ou `None`.
fn missing(r: &Ready, message: &str, left_out: &HashSet<PathBuf>, signed: bool, opened: bool) -> Option<&'static str> {
    let mut chosen = r.files.iter().filter(|f| !left_out.contains(&f.path)).peekable();
    let some = chosen.peek().is_some();
    if !r.state.remote {
        Some(t!("Relie d'abord ce projet à un serveur.", "Link this project to a server first."))
    } else if r.unreachable.is_some() {
        Some(t!("Envoyer demande le réseau.", "Sending needs the network."))
    } else if first_get(r) {
        Some(t!("Récupère d'abord les nouveautés.", "Get the new versions first."))
    } else if r.plan.is_some() && (r.in_use || opened) {
        Some(t!("Ferme Unreal pour envoyer.", "Close Unreal to send."))
    } else if !some && r.state.unsent == 0 {
        Some(t!("Coche au moins un fichier.", "Check at least one file."))
    } else if some && !signed {
        Some(t!("Renseigne ton nom et ton e-mail.", "Fill in your name and email."))
    } else if chosen.any(|f| f.heavy) {
        Some(t!("Règle le gros fichier pour envoyer.", "Sort out the large file to send."))
    } else if some && message.trim().is_empty() {
        Some(t!("Écris un message pour envoyer.", "Write a message to send."))
    } else {
        None
    }
}

/// Des nouveautés demandent une réponse, à donner dans « Récupérer ».
fn first_get(r: &Ready) -> bool {
    r.plan.as_ref().is_some_and(|p| !p.conflicts.is_empty() || !p.in_the_way.is_empty() || !p.blocked.is_empty())
}

#[expect(clippy::too_many_arguments)]
fn body(
    ui: &mut egui::Ui,
    stage: &Stage,
    message: &mut String,
    left_out: &mut HashSet<PathBuf>,
    booked: &Booked,
    signed: bool,
    opened: bool,
    bottom: f32,
    opening: bool,
) -> Option<Do> {
    let mut action = None;
    match stage {
        Stage::Waiting | Stage::Reading(_) => centre(ui, bottom, |ui| {
            ui.add(egui::Spinner::new().size(theme::ICON_BIG));
            ui.label(RichText::new(t!("Lecture des changements…", "Reading the changes…")).font(theme::title_font(theme::SECTION)));
        }),
        Stage::Ready(r) if r.files.is_empty() && r.state.unsent == 0 => centre(ui, bottom, |ui| {
            if let Some(repair) = &r.repaired {
                action = repair_banner(ui, repair).map(Do::Backups);
            }
            big(ui, &icons::CHECK, t!("Rien à envoyer", "Nothing to send"));
            if r.plan.is_some() && ui.button(t!("Voir les nouveautés du serveur", "See what is new on the server")).clicked() {
                action = Some(Do::Receive);
            }
        }),
        Stage::Ready(r) => {
            let mut clicked = None;
            let list = |ui: &mut egui::Ui, height: f32| clicked = files(ui, r, left_out, true, height);
            columns(ui, bottom, opening, false, theme::GOLDEN, list, |ui| action = choices(ui, r, message, &booked.taken, signed, opened));
            toggle(r, left_out, clicked);
            if matches!(action, Some(Do::Close)) {
                // « Décocher » les trop gros.
                left_out.extend(r.files.iter().filter(|f| f.heavy).map(|f| f.path.clone()));
                action = None;
            }
        }
        Stage::Running { operation, ready, since, cancelling, .. } => {
            let p = operation.progress();
            let list = |ui: &mut egui::Ui, height: f32| _ = files(ui, ready, left_out, false, height);
            columns(ui, bottom, opening, true, theme::GOLDEN, list, |ui| {
                steps(ui, p.stage);
                let text = match (p.stage, p.step) {
                    _ if *cancelling && p.step != Step::Files => t!("Annulation", "Cancelling"),
                    (0 | 1, _) => t!("Vérification du serveur", "Checking the server"),
                    (2, Step::Files) => t!("Mise à jour des fichiers", "Updating files"),
                    (2, _) => t!("Récupération", "Getting the versions"),
                    (_, Step::SendingAssets) => t!("Envoi des gros fichiers", "Sending large files"),
                    (_, Step::Sending) => t!("Envoi", "Sending"),
                    _ => t!("Préparation de la version", "Preparing the version"),
                };
                if gauge(ui, p, text, *since, !*cancelling && p.step != Step::Files) {
                    action = Some(Do::Cancel);
                }
            });
        }
        Stage::Failed(f) => panel_scroll(ui, bottom, opening, |ui| failed(ui, f, &mut action)),
        Stage::Done(sent, message, _) => centre(ui, bottom, |ui| {
            big(ui, &icons::CHECK, if sent.files > 0 { t!("Version envoyée", "Version sent") } else { t!("Versions envoyées", "Versions sent") });
            let mut parts = Vec::new();
            if sent.files > 0 {
                parts.push(format!("« {} » · {}", message.lines().next().unwrap_or_default().trim(), count(sent.files)));
            }
            if sent.received > 0 {
                let n = sent.received;
                parts.push(if n == 1 {
                    t!("1 version récupérée avant l'envoi.", "1 version received before sending.").to_owned()
                } else {
                    t!(format!("{n} versions récupérées avant l'envoi."), format!("{n} versions received before sending."))
                });
            }
            let left = sent.state.as_ref().map_or(0, |s| s.changed);
            if left > 0 {
                parts.push(if left == 1 {
                    t!("1 fichier changé reste sur cette machine.", "1 changed file stays on this computer.").to_owned()
                } else {
                    t!(format!("{left} fichiers changés restent sur cette machine."), format!("{left} changed files stay on this computer."))
                });
            }
            parts.iter().for_each(|p| hint(ui, p));
            if let Some(f) = &booked.failure {
                ui.label(RichText::new(&f.error.message).color(theme::DANGER()));
            }
            if booked.busy {
                ui.add(egui::Spinner::new().size(theme::ICON_BIG));
            } else if !booked.mine.is_empty() {
                let n = booked.mine.len();
                let label = if n == 1 {
                    t!("Libérer l'asset envoyé", "Release the asset you sent").to_owned()
                } else {
                    t!(format!("Libérer les {n} assets envoyés"), format!("Release the {n} assets you sent"))
                };
                if ui.button(label).on_hover_text(t!("L'équipe pourra les réserver à son tour", "The team can then reserve them")).clicked() {
                    action = Some(Do::Release(booked.mine.clone()));
                }
            }
        }),
    }
    action
}

pub(super) fn count(n: usize) -> String {
    if n == 1 { t!("1 fichier", "1 file").to_owned() } else { t!(format!("{n} fichiers"), format!("{n} files")) }
}

/// Ligne cliquée : `usize::MAX` pour la case de toute la liste.
fn files(ui: &mut egui::Ui, r: &Ready, left_out: &HashSet<PathBuf>, active: bool, height: f32) -> Option<usize> {
    let all = r.files.len();
    if all == 0 {
        hint(ui, t!("Aucun fichier changé : tes versions déjà prêtes partiront.", "No changed file: your versions already prepared will be sent."));
        return None;
    }
    let on = r.files.iter().filter(|f| !left_out.contains(&f.path)).count();
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP;
        let label = t!(format!("{on} sur {all} cochés"), format!("{on} of {all} checked"));
        if active {
            // Alignée sur les cases de la liste.
            ui.add_space(theme::GAP_INSET - (theme::ROW - theme::ICON_BIG) / 2.0);
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(theme::ROW), Sense::click());
            check_box(ui.painter(), rect.center(), on == all);
            theme::focus_ring(ui.painter(), &resp, rect.shrink(theme::GAP_ICON), theme::RADIUS);
            let tip = if on == all { t!("Tout décocher", "Uncheck all") } else { t!("Tout cocher", "Check all") };
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on == all, tip));
            if resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                clicked = Some(usize::MAX);
            }
        }
        ui.add(egui::Label::new(RichText::new(label).color(theme::TEXT_MUTED())).truncate());
    });
    let row = rows(ui, "envoi", all, height, |i| {
        let f = &r.files[i];
        let (icon, state) = kind(f.kind, f.size);
        let state = if f.heavy { format!("{} · {state}", t!("Hors LFS", "Not in LFS")) } else { state };
        Line { checked: active.then(|| !left_out.contains(&f.path)), ..Line::new(if f.heavy { &icons::WARNING } else { icon }, &f.path, state) }
    });
    clicked.or(row)
}

fn toggle(r: &Ready, left_out: &mut HashSet<PathBuf>, clicked: Option<usize>) {
    match clicked {
        Some(usize::MAX) if r.files.iter().all(|f| !left_out.contains(&f.path)) => left_out.extend(r.files.iter().map(|f| f.path.clone())),
        Some(usize::MAX) => left_out.clear(),
        Some(i) => {
            let path = &r.files[i].path;
            if !left_out.remove(path) {
                left_out.insert(path.clone());
            }
        }
        None => {}
    }
}

/// Avertissements, nouveautés et message. `Do::Close` : décocher les fichiers trop lourds.
fn choices(ui: &mut egui::Ui, r: &Ready, message: &mut String, taken: &[Reservation], signed: bool, opened: bool) -> Option<Do> {
    let mut action = None;
    ui.spacing_mut().item_spacing.y = theme::GAP_INSET;
    let again = |ui: &mut egui::Ui| ui.button(t!("Réessayer", "Try again")).clicked();
    if let Some(repair) = &r.repaired {
        action = repair_banner(ui, repair).map(Do::Backups);
    }
    if !r.state.remote {
        let text = "";
        widgets::banner(ui, &icons::WARNING, theme::ACCENT(), t!("Aucun serveur", "No server"), text, |ui| {
            if ui.button(t!("Ajouter un serveur", "Add a server")).clicked() {
                action = Some(Do::Configure);
            }
        });
    } else if let Some(f) = &r.unreachable {
        let offline = f.kind == Kind::Offline;
        let title = if offline { t!("Hors ligne", "Offline") } else { t!("Serveur inaccessible", "Server unavailable") };
        let text = match r.state.fetched.filter(|_| offline) {
            Some(d) => {
                let d = super::ago(since(d));
                t!(format!("Tes changements restent là. Serveur vérifié {d}."), format!("Your changes stay here. Server checked {d}."))
            }
            None => f.error.message.clone(),
        };
        widgets::banner(ui, &icons::WARNING, if offline { theme::ACCENT() } else { theme::DANGER() }, title, &text, |ui| {
            ui.horizontal(|ui| {
                if again(ui) {
                    action = Some(Do::Read);
                }
                if matches!(f.kind, Kind::Denied | Kind::Account) && ui.button(t!("Ouvrir le Compte", "Open Account")).clicked() {
                    action = Some(Do::Account);
                }
            });
            if !offline {
                widgets::error_detail(ui, &f.error);
            }
        });
    }
    if first_get(r) {
        let text = t!("Des fichiers ont changé ici et sur le serveur. Choisis d'abord lesquels garder.", "Files changed here and on the server. First choose which to keep.");
        widgets::banner(ui, &icons::GET, theme::ACCENT(), t!("À récupérer d'abord", "Get these first"), text, |ui| {
            if ui.button(t!("Récupérer", "Get")).clicked() {
                action = Some(Do::Receive);
            }
        });
    } else if let Some(plan) = &r.plan {
        let title = if plan.count == 1 {
            t!("1 version sur le serveur", "1 version on the server").to_owned()
        } else {
            t!(format!("{} versions sur le serveur", plan.count), format!("{} versions on the server", plan.count))
        };
        let in_use = r.in_use || opened;
        let text = if in_use {
            t!("Elles doivent être récupérées avant l'envoi : ferme Unreal, puis réessaie.", "They must be received before sending: close Unreal, then try again.")
        } else {
            t!("Elles seront récupérées avant l'envoi.", "They will be received before sending.")
        };
        widgets::banner(ui, &icons::GET, theme::ACCENT(), &title, text, |ui| {
            if in_use && again(ui) {
                action = Some(Do::Read);
            }
        });
    }
    if let Some(first) = taken.first() {
        let mut names: Vec<&str> = taken.iter().map(reserving::owner).collect();
        names.sort_unstable();
        names.dedup();
        let who = names.join(", ");
        let title = if taken.len() == 1 {
            let file = first.path.file_name().unwrap_or_default().to_string_lossy();
            t!(format!("« {file} » est réservé par {who}"), format!("“{file}” is reserved by {who}"))
        } else {
            t!(format!("{} fichiers réservés par {who}", taken.len()), format!("{} files reserved by {who}", taken.len()))
        };
        let text = t!("Vos deux versions ne pourront pas être réunies. Voyez ensemble laquelle garder.", "Your two versions cannot be merged. Agree on which one to keep.");
        widgets::banner(ui, &icons::BOOKMARK, theme::DANGER(), &title, text, |ui| {
            if ui.button(if taken.len() == 1 { t!("Le décocher", "Uncheck it") } else { t!("Les décocher", "Uncheck them") }).clicked() {
                action = Some(Do::Uncheck(taken.iter().map(|r| r.path.clone()).collect()));
            }
        });
    }
    let heavy = r.files.iter().filter(|f| f.heavy).count();
    if heavy > 0 {
        let title = if heavy == 1 {
            t!("1 fichier trop lourd sans Git LFS", "1 file too large without Git LFS").to_owned()
        } else {
            t!(format!("{heavy} fichiers trop lourds sans Git LFS"), format!("{heavy} files too large without Git LFS"))
        };
        let text =
            t!("Refus certain du serveur, et du poids gardé pour toujours dans les versions.", "The server would refuse, and the weight would stay in the versions forever.");
        widgets::banner(ui, &icons::WARNING, theme::DANGER(), &title, text, |ui| {
            if ui.button(t!("Les décocher", "Uncheck them")).clicked() {
                action = Some(Do::Close);
            }
        });
    }
    if !signed && !r.files.is_empty() {
        let text = "";
        widgets::banner(ui, &icons::WARNING, theme::ACCENT(), t!("Nom ou e-mail manquant", "Name or email missing"), text, |ui| {
            if ui.button(t!("Ouvrir le Compte", "Open Account")).clicked() {
                action = Some(Do::Account);
            }
        });
    }
    if r.state.unsent > 0 {
        hint(ui, &super::versions::to_send(r.state.unsent));
    }
    if !r.files.is_empty() {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = theme::GAP_ICON;
            let label = ui.label(RichText::new(t!("Message de la version", "Version message")).font(theme::title_font(theme::BODY)));
            let edit =
                egui::TextEdit::multiline(message).desired_rows(3).desired_width(f32::INFINITY).margin(theme::GAP_INSET).hint_text(t!("Ce que tu as changé", "What you changed"));
            let resp = ui.add(edit).labelled_by(label.id);
            theme::focus_ring(ui.painter(), &resp, resp.rect, theme::RADIUS);
        });
    }
    action
}

/// Les trois temps d'un envoi ; `now` : 1, 2 ou 3.
fn steps(ui: &mut egui::Ui, now: u8) {
    let now = now.max(1);
    for (n, label) in [(1, t!("Vérifier le serveur", "Check the server")), (2, t!("Récupérer", "Get")), (3, t!("Envoyer", "Send"))] {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), theme::ICON_BIG), Sense::hover());
        let state = match n {
            _ if n < now => t!("fait", "done"),
            _ if n == now => t!("en cours", "in progress"),
            _ => t!("à venir", "to come"),
        };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{label} : {state}")));
        let p = ui.painter();
        let round = Rect::from_min_size(rect.min, Vec2::splat(theme::ICON_BIG));
        let ink = if n > now { theme::TEXT_FAINT() } else { theme::TEXT() };
        let stroke = if n == now { Stroke::new(2.0, theme::TEXT()) } else { Stroke::new(1.0, theme::CONTROL_BORDER()) };
        p.rect(round, theme::ICON_BIG / 2.0, theme::SURFACE_HI(), stroke, StrokeKind::Inside);
        if n < now {
            icons::paint(p, Rect::from_center_size(round.center(), Vec2::splat(theme::ICON)), &icons::CHECK, ink);
        } else {
            p.text(round.center(), egui::Align2::CENTER_CENTER, n, theme::title_font(theme::DETAIL), ink);
        }
        p.text(pos2(round.right() + theme::GAP, rect.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(theme::BODY), ink);
    }
}

fn failed(ui: &mut egui::Ui, f: &Failure, action: &mut Option<Do>) {
    let title = match f.kind {
        Kind::Offline => t!("Hors ligne", "Offline"),
        Kind::Denied => t!("Serveur : accès refusé", "Server: access denied"),
        Kind::Account => t!("Compte à vérifier", "Check your account"),
        Kind::DiskFull => t!("Envoi interrompu : disque plein", "Sending stopped: disk full"),
        Kind::MissingLfs => t!("Git LFS est absent de cette machine", "Git LFS is missing on this computer"),
        Kind::Quota => t!("Quota de gros fichiers dépassé sur le serveur", "Large file quota exceeded on the server"),
        Kind::Signature => t!("Nom ou e-mail manquant", "Name or email missing"),
        Kind::Changed => t!("Le projet a changé entre-temps", "The project changed meanwhile"),
        Kind::Conflict => t!("À récupérer d'abord", "Get these first"),
        Kind::InUse => t!("Unreal est ouvert sur ce projet, ferme-le", "Unreal is open on this project, close it"),
        _ => t!("Envoi impossible", "Could not send"),
    };
    widgets::banner(ui, &icons::WARNING, theme::DANGER(), title, &f.error.message, |ui| {
        ui.horizontal(|ui| {
            if f.kind == Kind::Conflict {
                if ui.button(t!("Récupérer", "Get")).clicked() {
                    *action = Some(Do::Receive);
                }
            } else if ui.button(t!("Réessayer", "Try again")).clicked() {
                *action = Some(Do::Read);
            }
            if matches!(f.kind, Kind::Denied | Kind::Account | Kind::Signature) && ui.button(t!("Ouvrir le Compte", "Open Account")).clicked() {
                *action = Some(Do::Account);
            }
        });
        widgets::error_detail(ui, &f.error);
    });
    detail(ui, t!("Rien n'est jamais forcé : tes fichiers et ceux du serveur sont intacts.", "Nothing is ever forced: your files and the server's are intact."));
}

fn foot(ui: &mut egui::Ui, stage: &Stage, message: &str, left_out: &HashSet<PathBuf>, signed: bool, opened: bool) -> Option<Do> {
    let mut action = None;
    widgets::foot(ui, |ui| {
        let mut text = "";
        let close = |ui: &mut egui::Ui, label: &str| ui.button(label).clicked().then_some(Do::Close);
        match stage {
            Stage::Ready(r) if !r.files.is_empty() || r.state.unsent > 0 => {
                let missing = missing(r, message, left_out, signed, opened);
                let n = r.files.iter().filter(|f| !left_out.contains(&f.path)).count();
                let label = if n > 0 { format!("{} {}", t!("Envoyer", "Send"), count(n)) } else { t!("Envoyer", "Send").to_owned() };
                if widgets::primary(ui, &label, missing.is_none()).clicked() {
                    action = Some(Do::Send);
                }
                action = action.take().or(close(ui, t!("Fermer", "Close")));
                text = missing.unwrap_or("");
            }
            Stage::Waiting | Stage::Reading(_) => action = close(ui, t!("Annuler", "Cancel")),
            Stage::Running { .. } => {
                action = close(ui, t!("Fermer", "Close"));
                text = "";
            }
            Stage::Done(..) => {
                if widgets::primary(ui, t!("Retour au projet", "Back to the project"), true).clicked() {
                    action = Some(Do::Close);
                }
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
    use hub_core::vcs::{ChangeKind, Outgoing, Overview, Plan};
    use std::time::{Duration, SystemTime};

    fn ready() -> Ready {
        let file = |path: &str, kind, size| Outgoing { path: path.into(), kind, size, heavy: false };
        Ready {
            state: Overview { remote: true, compared: true, changed: 3, fetched: Some(SystemTime::now() - Duration::from_secs(7_300)), ..Default::default() },
            files: vec![
                file("Content/Blueprints/BP_Phare.uasset", ChangeKind::Modified, Some(212_000)),
                file("Content/Maps/Port.umap", ChangeKind::Modified, Some(48_000_000)),
                file("Docs/Vieux plan.md", ChangeKind::Deleted, None),
            ],
            plan: None,
            in_use: false,
            repaired: None,
            unreachable: None,
        }
    }

    fn news(conflict: bool) -> Option<Plan> {
        let mut p = Plan::default();
        p.count = 2;
        if conflict {
            p.in_the_way = vec!["Docs/Notes.md".into()];
        }
        Some(p)
    }

    fn cases() -> Vec<(&'static str, Library, Vec<&'static str>)> {
        let failure = |kind, m: &str| Failure { kind, error: hub_core::Error::new(m, "détail") };
        let mut heavy = ready();
        heavy.files[1].heavy = true;
        let nothing = Ready { files: vec![], state: Overview { remote: true, ..Default::default() }, ..ready() };
        let only = Ready { files: vec![], state: Overview { remote: true, unsent: 2, ..Default::default() }, ..ready() };
        let alone = Ready { state: Overview { changed: 3, ..Default::default() }, ..ready() };
        let sent = Sent { state: Some(Overview { changed: 1, ..Default::default() }), files: 2, received: 2 };
        let is = Stage::Ready;
        let list: Vec<(&str, Stage, &str, bool, Vec<&str>)> = vec![
            ("lecture", Stage::Waiting, "", true, vec!["Lecture des changements…", "Annuler"]),
            ("pret", is(ready()), "Lumière du phare", true, vec!["3 sur 3 cochés", "BP_Phare.uasset", "Modifié · 48 Mo", "Message de la version", "Envoyer 3 fichiers"]),
            ("sans-message", is(ready()), "", true, vec!["Écris un message pour envoyer."]),
            ("nouveautes", is(Ready { plan: news(false), ..ready() }), "a", true, vec!["2 versions sur le serveur", "Elles seront récupérées avant l'envoi."]),
            ("unreal", is(Ready { plan: news(false), in_use: true, ..ready() }), "a", true, vec!["ferme Unreal", "Ferme Unreal pour envoyer."]),
            ("departager", is(Ready { plan: news(true), ..ready() }), "a", true, vec!["À récupérer d'abord", "Récupère d'abord les nouveautés."]),
            ("lourd", is(heavy), "a", true, vec!["1 fichier trop lourd sans Git LFS", "Les décocher", "Hors LFS"]),
            ("signature", is(ready()), "a", false, vec!["Nom ou e-mail manquant", "Ouvrir le Compte"]),
            (
                "hors-ligne",
                is(Ready { unreachable: Some(failure(Kind::Offline, "x")), ..ready() }),
                "a",
                true,
                vec!["Hors ligne", "Serveur vérifié il y a 2 h", "Envoyer demande le réseau."],
            ),
            ("sans-serveur", is(alone), "a", true, vec!["Aucun serveur", "Ajouter un serveur"]),
            ("rien", is(nothing), "", true, vec!["Rien à envoyer", "Fermer"]),
            ("renvoyer", is(only), "", true, vec!["2 versions à envoyer", "Aucun fichier changé"]),
            (
                "quota",
                Stage::Failed(failure(Kind::Quota, "Ta version est prête sur cette machine : renvoie-la quand tu veux.")),
                "",
                true,
                vec!["Quota de gros fichiers dépassé", "Réessayer"],
            ),
            (
                "envoye",
                Stage::Done(sent, "Lumière du phare".into(), vec![]),
                "",
                true,
                vec!["Version envoyée", "« Lumière du phare » · 2 fichiers", "2 versions récupérées", "1 fichier changé reste"],
            ),
        ];
        list.into_iter()
            .map(|(name, stage, message, signed, words)| {
                let signature = if signed { Signature { name: "Zoé".into(), email: "zoe@example.invalid".into() } } else { Signature::default() };
                let mut l = Library::with(Config { signature, ..Default::default() }, None, None);
                let file = PathBuf::from("/jeux/Lanterne Creuse.uproject");
                l.sending.stages.insert(file.clone(), stage);
                l.sending.messages.insert(file.clone(), message.into());
                l.sending.file = file;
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
        for size in [vec2(1280.0, 800.0), vec2(683.0, 1600.0)] {
            for (name, mut l, words) in cases() {
                let ctx = egui::Context::default();
                theme::apply(&ctx);
                l.sending.panel.toggle(&ctx);
                let mut text = String::new();
                for _ in 0..4 {
                    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), ..Default::default() };
                    let mut out = ctx.run_ui(input, |ui| l.show_sending(ui.ctx()));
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
    fn fichiers_decoches_et_bouton() {
        let (mut r, mut out) = (ready(), HashSet::new());
        assert!(missing(&r, "a", &out, true, false).is_none() && missing(&r, " ", &out, true, false).is_some());
        toggle(&r, &mut out, Some(usize::MAX));
        assert!(out.len() == 3 && missing(&r, "a", &out, true, false).is_some());
        toggle(&r, &mut out, Some(1));
        assert!(!out.contains(&r.files[1].path) && missing(&r, "a", &out, true, false).is_none());
        // Un fichier trop lourd ne bloque que s'il est coché.
        r.files[1].heavy = true;
        assert!(missing(&r, "a", &out, true, false).is_some());
        r.files[1].heavy = false;
        r.files[0].heavy = true;
        assert!(missing(&r, "a", &out, true, false).is_none());
        // Versions déjà prêtes : ni fichier, ni message.
        r.state.unsent = 1;
        out.extend(r.files.iter().map(|f| f.path.clone()));
        assert!(missing(&r, "", &out, false, false).is_none());
    }
}
