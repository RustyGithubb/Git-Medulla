//! Catalogue des projets Unreal de la machine. Lecture seule : rien n'est écrit dans les projets.

pub mod engines;
pub mod launch;
pub mod metadata;
pub mod running;
pub(crate) mod scan;
mod uproject;

use std::path::PathBuf;

use crate::Error;

pub(crate) use scan::is_ignored;
pub use scan::{Scan, scan};
pub use uproject::read;

/// Un projet trouvé sur la machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    /// Nom du fichier `.uproject`, sans l'extension.
    pub name: String,
    /// Chemin du `.uproject`.
    pub file: PathBuf,
    /// Version (« 5.7 ») ou identifiant du moteur, tel qu'écrit dans le projet.
    /// `None` : absent ou vide.
    pub engine_association: Option<String>,
    /// Le `.uproject` est illisible : le projet reste listé, avec la raison.
    pub problem: Option<Error>,
}
