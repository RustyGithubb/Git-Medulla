//! Mises à jour de l'app : état montré dans les réglages, et redémarrage.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use eframe::egui::{self, RichText};
use hub_core::update::{self, Blocked, Release};
use hub_core::{Error, Result};

use crate::jobs::{Job, Poll};
use crate::library::ago;
use crate::{theme, widgets};

/// Chemin de l'app à son lancement : une fois remplacée, le système donne celui de l'ancienne.
static EXE: OnceLock<PathBuf> = OnceLock::new();
static RESTART: AtomicBool = AtomicBool::new(false);

/// À appeler en premier.
pub fn remember() {
    if let Ok(exe) = std::env::current_exe() {
        update::forget_old(&exe);
        let _ = EXE.set(exe);
    }
}

/// L'app doit se rouvrir une fois fermée.
pub fn reopen() {
    RESTART.store(true, Ordering::Relaxed);
}

/// Une fois la fenêtre fermée : finit un remplacement en cours, puis relance l'app si c'est demandé.
pub fn finish() {
    let _done = update::lock();
    if RESTART.load(Ordering::Relaxed)
        && let Some(exe) = EXE.get()
    {
        let _ = std::process::Command::new(exe).spawn();
    }
}

enum State {
    Idle,
    Checking(Job<Result<Option<Release>>>),
    UpToDate,
    Available(Release),
    Installing(Release, Job<Result<()>>),
    /// Démarre au prochain lancement.
    Ready(String),
    /// `Some` : page de la version qui n'a pas pu s'installer.
    Failed(Error, Option<String>),
}

pub struct Updater {
    state: State,
    checked: Option<Instant>,
    /// « Redémarrer » a été cliqué : relevé par l'app.
    pub restart: bool,
}

impl Updater {
    /// Cherche tout de suite une nouvelle version.
    pub fn start(ctx: &egui::Context) -> Updater {
        let mut u = Updater { state: State::Idle, checked: None, restart: false };
        u.check(ctx);
        u
    }

    fn check(&mut self, ctx: &egui::Context) {
        self.state = State::Checking(Job::start(ctx, update::newer));
    }

    /// À signaler sur le bouton Réglages.
    pub fn waiting(&self) -> bool {
        matches!(self.state, State::Available(_) | State::Ready(_))
    }

    pub fn update(&mut self) {
        let lost = || Error::new(t!("La mise à jour s'est arrêtée. Réessaie.", "The update stopped. Try again."), "fil interrompu");
        let next = match &self.state {
            State::Checking(job) => match job.poll() {
                Poll::Waiting => return,
                Poll::Done(Ok(found)) => {
                    self.checked = Some(Instant::now());
                    found.map_or(State::UpToDate, State::Available)
                }
                Poll::Done(Err(e)) => State::Failed(e, None),
                Poll::Lost => State::Failed(lost(), None),
            },
            State::Installing(release, job) => match job.poll() {
                Poll::Waiting => return,
                Poll::Done(Ok(())) => State::Ready(release.version.clone()),
                Poll::Done(Err(e)) => State::Failed(e, Some(release.page.clone())),
                Poll::Lost => State::Failed(lost(), Some(release.page.clone())),
            },
            _ => return,
        };
        self.state = next;
    }

    fn install(&mut self, ctx: &egui::Context) {
        if let (State::Available(release), Some(exe)) = (&self.state, EXE.get()) {
            let (r, exe) = (release.clone(), exe.clone());
            let job = Job::start(ctx, move || update::install(&r, &exe));
            self.state = State::Installing(release.clone(), job);
        }
    }

    /// Partie des réglages. `busy` : une opération sur un projet est en cours.
    pub fn show(&mut self, ui: &mut egui::Ui, busy: bool) {
        let current = update::CURRENT;
        let (text, color) = match &self.state {
            State::Idle => (format!("Version {current}"), theme::TEXT_MUTED()),
            State::Checking(_) => (t!("Recherche d'une nouvelle version…", "Looking for a new version…").to_owned(), theme::TEXT_MUTED()),
            State::UpToDate => {
                let when = self.checked.map(|c| ago(c.elapsed())).unwrap_or_default();
                (t!(format!("Version {current}, à jour (vérifié {when})"), format!("Version {current}, up to date (checked {when})")), theme::TEXT_MUTED())
            }
            State::Available(r) => {
                (t!(format!("Version {} disponible (ici : {current})", r.version), format!("Version {} available (here: {current})", r.version)), theme::ACCENT())
            }
            State::Installing(r, _) => (t!(format!("Installation de la version {}…", r.version), format!("Installing version {}…", r.version)), theme::TEXT_MUTED()),
            State::Ready(v) => (t!(format!("Version {v} installée. Redémarre pour l'utiliser."), format!("Version {v} installed. Restart to use it.")), theme::ACCENT()),
            State::Failed(e, _) => (e.message.clone(), theme::DANGER()),
        };
        let mut act: Option<fn(&mut Updater, &egui::Context)> = None;
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(theme::ROW);
            ui.spacing_mut().item_spacing.x = theme::GAP;
            if matches!(self.state, State::Checking(_) | State::Installing(..)) {
                ui.add(egui::Spinner::new().size(theme::ICON));
            }
            ui.label(RichText::new(text).color(color));
        });
        ui.horizontal(|ui| {
            // Même vide : la suite des réglages ne bouge pas.
            ui.set_min_height(theme::ROW);
            ui.spacing_mut().item_spacing.x = theme::GAP;
            match &self.state {
                State::Idle | State::UpToDate | State::Failed(..) => {
                    if widgets::plain(ui, t!("Vérifier", "Check")).clicked() {
                        act = Some(Updater::check);
                    }
                    if let State::Failed(_, Some(page)) = &self.state {
                        news(ui, page);
                    }
                }
                State::Available(r) => {
                    let why = match EXE.get().map(|exe| update::blocked(exe)) {
                        Some(None) => None,
                        Some(Some(Blocked::Development)) => Some(t!(
                            "Cette version a été construite sur cette machine : télécharge celle de « Nouveautés ».",
                            "This version was built on this machine: download the one in “What's new”."
                        )),
                        Some(Some(Blocked::System)) | None => Some(t!("Installation possible sous Windows et Linux seulement.", "Installing only works on Windows and Linux.")),
                    };
                    let button = widgets::primary(ui, t!("Installer", "Install"), why.is_none());
                    if button.on_disabled_hover_text(why.unwrap_or_default()).clicked() {
                        act = Some(Updater::install);
                    }
                    news(ui, &r.page);
                }
                State::Ready(_) => {
                    let wait = t!("Une opération est en cours sur un projet. Attends sa fin.", "A project operation is running. Wait for it to finish.");
                    if widgets::primary(ui, t!("Redémarrer", "Restart"), !busy).on_disabled_hover_text(wait).clicked() {
                        act = Some(|u, _| u.restart = true);
                    }
                }
                State::Checking(_) | State::Installing(..) => {}
            }
        });
        if let State::Failed(e, _) = &self.state {
            widgets::error_detail(ui, e);
        }
        if let Some(act) = act {
            act(self, ui.ctx());
        }
    }
}

/// Page de la version sur GitHub.
fn news(ui: &mut egui::Ui, page: &str) {
    if widgets::plain(ui, t!("Nouveautés", "What's new")).clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(page));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(state: State) -> Updater {
        let mut u = Updater { state, checked: None, restart: false };
        for _ in 0..200 {
            u.update();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        u
    }

    #[test]
    fn resultats_releves() {
        let ctx = egui::Context::default();
        let u = after(State::Checking(Job::start(&ctx, || Ok(None))));
        assert!(matches!(u.state, State::UpToDate) && u.checked.is_some() && !u.waiting());
        let u = after(State::Checking(Job::start(&ctx, || Err(Error::new("a", "b")))));
        assert!(matches!(u.state, State::Failed(..)) && u.checked.is_none() && !u.waiting());
    }
}
