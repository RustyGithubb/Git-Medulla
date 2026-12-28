//! État Git d'un projet, en lecture seule et sans réseau, et opérations longues avec le serveur.

pub(crate) mod backup;
mod branches;
mod clone;
mod git;
mod history;
#[cfg(windows)]
mod job;
mod operation;
mod plugin;
mod receive;
mod redact;
mod reservations;
mod send;
mod server;
mod setup;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::Result;

pub use branches::{Branch, create_branch, switch_branch};
pub use clone::{Address, Resume, clone, destination, origin};
pub use history::{Content, Entry, History, Name, content, history};
pub use operation::{Failure, Kind, Operation, Progress, Step, Token};
pub use plugin::{Plugin, install_plugin, plugin};
pub use receive::{Accepted, Change, ChangeKind, Choice, Conflict, Place as ReceivePlace, Plan, Prepared, Received, Repair, Side, is_interrupted, prepare, receive};
pub use reservations::{Reservation, Reservations, known as known_reservations, release, reservations, reserve};
pub use send::{HEAVY, Order, Outgoing, Ready, Sent, changes, send};
pub use server::check;
pub(crate) use setup::BINARIES;
pub use setup::{Addition, Check, Prepared as SetUp, Setup, for_team, inspect, setup};

/// Début du nom des dossiers provisoires du Hub.
pub(crate) const TEMPORARY: &str = ".uehub-";

/// État local d'un projet sous Git. Lire l'état ne contacte pas le serveur : ce qu'on sait de lui
/// date du dernier échange.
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
    /// Le serveur a une version à comparer à celle d'ici. Sinon, « À jour » ne veut rien dire.
    pub compared: bool,
    /// Dernier échange réussi, par le Hub ou un autre outil. `None` : jamais depuis le clonage.
    pub fetched: Option<SystemTime>,
}

/// Comptes exacts et dernières versions d'un projet, pour sa page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overview {
    /// Fichiers modifiés, ajoutés ou supprimés dans le dossier du projet.
    pub changed: usize,
    pub unsent: usize,
    pub incoming: usize,
    pub remote: bool,
    /// Serveur, s'il est en HTTPS : « https://github.com ».
    pub origin: Option<String>,
    /// Comme dans `Status`.
    pub compared: bool,
    /// Une récupération s'est arrêtée au milieu : fichiers à moitié mis à jour, `prepare` les remet en ordre.
    pub interrupted: bool,
    /// Un serveur est configuré, mais rien de lui n'est connu ici.
    pub empty_server: bool,
    pub fetched: Option<SystemTime>,
    /// Celle ouverte d'abord.
    pub branches: Vec<Branch>,
    /// D'abord celles à récupérer, puis celles d'ici ; les plus récentes devant.
    pub versions: Vec<Version>,
}

impl Overview {
    /// Branche ouverte. `None` : une version précise, choisie dans un autre outil.
    pub fn branch(&self) -> Option<&str> {
        self.branches.iter().find(|b| b.current).map(|b| b.name.as_str())
    }

    pub fn status(&self) -> Status {
        Status { changed: self.changed > 0, unsent: self.unsent > 0, incoming: self.incoming > 0, remote: self.remote, compared: self.compared, fetched: self.fetched }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub id: String,
    pub author: String,
    /// Son adresse, telle qu'écrite dans la version. Sert seulement à retrouver son image.
    pub email: String,
    /// Première ligne.
    pub message: String,
    pub date: SystemTime,
    pub place: Place,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// À récupérer.
    Server,
    /// Pas encore envoyée.
    Local,
    Both,
}

/// Lit l'état du dossier d'un projet. `None` : pas de dépôt Git, ou
/// projet ignoré par le dépôt qui le contient. Rien n'est écrit, `.git` compris.
/// À lancer hors du fil de l'interface.
pub fn status(dir: &Path) -> Result<Option<Status>> {
    if in_repo(dir) { git::status(dir) } else { Ok(None) }
}

/// Comme `status`, en plus complet et plus lent.
pub fn overview(dir: &Path) -> Result<Option<Overview>> {
    if in_repo(dir) { git::overview(dir) } else { Ok(None) }
}

/// « propriétaire/dépôt », si le serveur du projet est GitHub.
pub fn github_repository(dir: &Path) -> Result<Option<String>> {
    if in_repo(dir) { git::github_repository(dir) } else { Ok(None) }
}

/// Vrai si `name` peut nommer un fichier sur tous les systèmes.
pub(crate) fn is_name(name: &str) -> bool {
    clone::is_name(name)
}

/// Fichiers de `folder` que le serveur n'a pas, ou pas ainsi, donnés depuis `folder`. `None` : pas de dépôt.
pub(crate) fn unsent_files(dir: &Path, folder: &str) -> Result<Option<HashSet<PathBuf>>> {
    if in_repo(dir) && status(dir)?.is_some() { git::unsent_files(dir, folder).map(Some) } else { Ok(None) }
}

/// Vrai si `file` a changé sur le serveur depuis la dernière version d'ici, d'après la dernière vérification.
pub fn changed_on_server(dir: &Path, file: &Path) -> Result<bool> {
    if in_repo(dir) && status(dir)?.is_some() { git::changed_on_server(dir, file) } else { Ok(false) }
}

/// Copie de secours de `files`, donnés depuis `root`.
pub(crate) fn keep_copy(base: &Path, project: &str, root: &Path, files: &[PathBuf]) -> std::io::Result<PathBuf> {
    backup::copy(base, project, root, files)
}

/// Chemin d'un fichier depuis la racine du dépôt de `dir`. Relatif, il part de `dir`. `None` : hors du dépôt.
/// Le fichier peut ne plus exister.
pub fn in_repository(dir: &Path, file: &Path) -> Option<PathBuf> {
    let dir = dir.canonicalize().ok()?;
    let root = dir.ancestors().find(|d| d.join(".git").exists())?;
    let file = dir.join(file);
    // Un dossier peut être atteint par un lien ; le dernier dossier qui existe suffit à le savoir.
    let above = file.ancestors().skip(1).find(|d| d.exists())?;
    let rest = file.strip_prefix(above).ok()?;
    if rest.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return None;
    }
    above.canonicalize().ok()?.join(rest).strip_prefix(root).ok().map(Path::to_path_buf)
}

/// Cherché ici plutôt que par Git : un dépôt abîmé ne doit pas passer pour une absence de dépôt.
fn in_repo(dir: &Path) -> bool {
    dir.ancestors().any(|d| d.join(".git").exists())
}
