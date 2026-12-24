//! État Git d'un projet, en lecture seule et sans réseau, et opérations longues avec le serveur.

mod git;
#[cfg(windows)]
#[cfg_attr(not(test), expect(dead_code, reason = "première opération : tâche 2"))]
mod job;
#[cfg_attr(not(test), expect(dead_code, reason = "première opération : tâche 2"))]
mod operation;
mod redact;

use std::path::Path;
use std::time::SystemTime;

use crate::Result;

pub use operation::{Failure, Kind, Operation, Progress, Step};

/// État local d'un projet sous Git. Le serveur n'est jamais contacté : ce qu'on sait de lui date
/// du dernier échange fait par un autre outil.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// Fichiers modifiés, ajoutés ou supprimés dans le dossier du projet.
    pub changed: bool,
    /// Versions que le serveur n'avait pas au dernier échange.
    pub unsent: bool,
    /// Versions du serveur déjà connues, mais pas encore reprises ici.
    pub incoming: bool,
    /// Un serveur est configuré.
    pub remote: bool,
    /// Dernier échange avec le serveur, fait par un autre outil. `None` : jamais depuis le clonage.
    pub fetched: Option<SystemTime>,
}

/// Lit l'état du dossier d'un projet. `None` : pas de dépôt Git, ou
/// projet ignoré par le dépôt qui le contient. Rien n'est écrit, `.git` compris.
/// À lancer hors du fil de l'interface.
pub fn status(dir: &Path) -> Result<Option<Status>> {
    // Cherché ici plutôt que par Git : un dépôt abîmé ne doit pas passer pour une absence de dépôt.
    if !dir.ancestors().any(|d| d.join(".git").exists()) {
        return Ok(None);
    }
    git::status(dir)
}
