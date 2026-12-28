//! Catalogue des projets de la machine : Unreal, Unity, et dépôts sans moteur. Lecture seule : rien n'est écrit dedans.

pub mod engines;
pub mod launch;
pub(crate) mod logo;
pub mod metadata;
pub mod running;
pub(crate) mod scan;
pub mod unity;
mod uproject;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Error;

pub(crate) use scan::is_passed_over;
pub use scan::{Scan, scan};
pub use uproject::read;

/// Ce qui ouvre un projet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Unreal,
    Unity,
    /// Dépôt Git sans projet Unreal ni Unity.
    Plain,
}

impl Kind {
    /// D'après ce qui désigne le projet : `.uproject`, dossier `ProjectSettings`, ou dossier `.git`.
    pub fn of(file: &Path) -> Kind {
        match file.file_name() {
            Some(n) if n == unity::SETTINGS => Kind::Unity,
            Some(n) if n == ".git" => Kind::Plain,
            _ => Kind::Unreal,
        }
    }

    /// Nom de l'éditeur ; vide sans moteur.
    pub fn editor(self) -> &'static str {
        match self {
            Kind::Unreal => "Unreal",
            Kind::Unity => "Unity",
            Kind::Plain => "",
        }
    }
}

/// Nom d'un projet, d'après ce qui le désigne : son `.uproject`, ou son dossier.
pub fn name(file: &Path) -> String {
    let named = if Kind::of(file) == Kind::Unreal { file.file_stem() } else { file.parent().and_then(Path::file_name) };
    named.unwrap_or_default().to_string_lossy().into_owned()
}

/// Un projet trouvé sur la machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    /// Nom du fichier `.uproject`, sans l'extension ; sinon celui du dossier.
    pub name: String,
    /// Chemin du `.uproject`, de `ProjectSettings` pour Unity, de `.git` sans moteur. Toujours à la racine du projet.
    pub file: PathBuf,
    /// Version (« 5.7 », « 2022.3.10f1 ») ou identifiant du moteur, tel qu'écrit dans le projet.
    /// `None` : absent ou vide.
    pub engine_association: Option<String>,
    /// Le fichier du projet est illisible : le projet reste listé, avec la raison.
    pub problem: Option<Error>,
}

impl Project {
    pub fn kind(&self) -> Kind {
        Kind::of(&self.file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorte_et_nom_d_apres_le_fichier() {
        for (file, kind, called) in
            [("/p/Forêt.uproject", Kind::Unreal, "Forêt"), ("/p/Mon jeu/ProjectSettings", Kind::Unity, "Mon jeu"), ("/p/mon.app/.git", Kind::Plain, "mon.app")]
        {
            assert_eq!((Kind::of(Path::new(file)), name(Path::new(file)).as_str()), (kind, called));
        }
    }
}
