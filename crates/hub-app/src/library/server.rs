//! État Git du projet ouvert et vérification du serveur, à l'ouverture ou à la demande.

use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui;
use hub_core::vcs::{self, Failure, Kind, Operation, Overview};
use hub_core::{Error, Result};

use super::Library;
use crate::jobs::{Job, Poll};

/// En revenant sur un projet, le serveur n'est recontacté qu'après ce délai.
const FRESH: Duration = Duration::from_secs(60);

type State = Option<Overview>;

#[derive(Default)]
pub(super) struct Server {
    /// Lecture du dépôt, sans réseau.
    pub reading: Option<Job<Result<State>>>,
    pub check: Option<Operation<State>>,
    pub state: Option<Result<State>>,
    /// Dernière vérification ratée.
    pub failure: Option<Failure>,
    /// Le serveur a répondu depuis le lancement du Hub.
    pub checked: bool,
    pub tried: Option<Instant>,
}

impl Server {
    /// État lu, s'il y a un dépôt.
    pub fn overview(&self) -> Option<&Overview> {
        self.state.as_ref()?.as_ref().ok()?.as_ref()
    }

    pub fn checking(&self) -> bool {
        self.check.is_some()
    }

    pub fn cancel(&self) {
        if let Some(check) = &self.check {
            check.cancel();
        }
    }

    /// État donné par une autre opération, qui vient de joindre le serveur.
    pub fn answered(&mut self, state: Overview) {
        (self.reading, self.failure, self.tried) = (None, None, Some(Instant::now()));
        (self.state, self.checked) = (Some(Ok(Some(state))), true);
    }

    fn read(&mut self, ctx: &egui::Context, file: &Path) {
        if self.check.is_none()
            && let Some(dir) = file.parent().map(Path::to_path_buf)
        {
            self.reading = Some(Job::start(ctx, move || vcs::overview(&dir)));
        }
    }

    fn check(&mut self, ctx: &egui::Context, file: &Path, token: vcs::Token) {
        let Some(dir) = file.parent().filter(|_| self.check.is_none()) else { return };
        let ctx = ctx.clone();
        (self.reading, self.failure, self.tried) = (None, None, Some(Instant::now()));
        match vcs::check(dir, token, move || ctx.request_repaint()) {
            Ok(op) => self.check = Some(op),
            Err(e) => self.failure = Some(e),
        }
    }

    /// Vrai si l'état vient de changer.
    fn update(&mut self, ctx: &egui::Context, file: &Path, token: vcs::Token) -> bool {
        let mut changed = false;
        if let Some(job) = &self.reading {
            match job.poll() {
                Poll::Waiting => {}
                Poll::Done(state) => {
                    let remote = matches!(&state, Ok(Some(o)) if o.remote);
                    (self.reading, self.state, changed) = (None, Some(state), true);
                    if remote && self.tried.is_none_or(|t| t.elapsed() >= FRESH) {
                        self.check(ctx, file, token);
                    }
                }
                Poll::Lost => {
                    let e = Error::new(t!("La lecture s'est arrêtée. Réessaie.", "Reading stopped. Try again."), "fil de lecture interrompu");
                    (self.reading, self.state) = (None, Some(Err(e)));
                }
            }
        }
        if let Some(done) = self.check.as_mut().and_then(Operation::poll) {
            self.check = None;
            match done {
                Ok(state) => (self.state, self.checked, changed) = (Some(Ok(state)), true, true),
                Err(e) if e.kind == Kind::Cancelled => {}
                // La liste ne doit plus dire « À jour » non plus.
                Err(e) => (self.failure, self.checked, changed) = (Some(e), false, true),
            }
        }
        changed
    }
}

impl Library {
    /// Relit le dépôt, puis vérifie le serveur s'il y en a un.
    pub(super) fn enter_server(&mut self, ctx: &egui::Context, file: &Path) {
        // Fichiers en cours de remplacement : l'état sera donné à la fin.
        if self.held(file) {
            return;
        }
        self.servers.entry(file.to_path_buf()).or_default().read(ctx, file);
    }

    /// Une autre opération tient ce projet.
    pub(super) fn held(&self, file: &Path) -> bool {
        self.receiving.busy(file) || self.sending.busy(file) || self.configuring.busy(file) || self.branching.busy(file) || self.reserving.busy(file) || self.plugging.busy(file)
    }

    /// À la demande.
    pub(super) fn check_server(&mut self, ctx: &egui::Context, file: &Path) {
        self.reserving.give_way(file);
        if self.held(file) {
            return;
        }
        let token = self.token(false);
        let server = self.servers.entry(file.to_path_buf()).or_default();
        if matches!(server.state, Some(Ok(_))) {
            server.check(ctx, file, token);
        } else {
            // Dépôt illisible : à relire d'abord.
            (server.state, server.tried) = (None, None);
            server.read(ctx, file);
        }
    }

    pub(super) fn update_servers(&mut self, ctx: &egui::Context) {
        for file in self.servers.keys().cloned().collect::<Vec<_>>() {
            // Lecture lancée avant : elle attend, puis l'état à jour la remplace.
            if self.held(&file) {
                continue;
            }
            let token = self.token(false);
            let Some(server) = self.servers.get_mut(&file) else { continue };
            if server.update(ctx, &file, token)
                && let Some(Ok(state)) = &server.state
            {
                let remote = state.as_ref().is_some_and(|o| o.remote);
                let info = self.infos.entry(file.clone()).or_default();
                info.git = Some(Ok(state.as_ref().map(Overview::status)));
                info.checked = server.checked;
                if remote {
                    self.want_reservations(&file, false);
                }
            }
        }
    }

    /// Fermeture du Hub : Git ne doit pas continuer seul.
    pub fn stop(&mut self) {
        self.servers.values().for_each(Server::cancel);
        self.cloning.cancel();
        self.receiving.cancel();
        self.sending.cancel();
        self.configuring.cancel();
        self.branching.cancel();
        self.reserving.cancel();
        self.plugging.cancel();
        self.cloning = Default::default();
        self.receiving = Default::default();
        self.sending = Default::default();
        self.configuring = Default::default();
        self.branching = Default::default();
        self.reserving = Default::default();
        self.plugging = Default::default();
        self.servers.clear();
    }
}
