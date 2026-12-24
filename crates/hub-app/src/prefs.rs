//! Préférences d'apparence (`apparence.toml`, à côté des réglages de la machine).

use std::path::Path;

use hub_core::{Error, Result, paths};
use serde::{Deserialize, Serialize};

use crate::matiere::MatierePrefs;

/// Barre de titre dessinée par l'app (sans « Fusionner avec le système »).
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum WindowStyle {
    /// Boutons rectangulaires à droite, coins carrés.
    #[default]
    Windows,
    /// Pastilles de couleur, coins arrondis.
    MacCustom,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// « Fusionner avec le système » : cadre et boutons de fenêtre du système.
    pub system_frame: bool,
    pub window_style: WindowStyle,
    pub matiere: MatierePrefs,
}

impl Prefs {
    /// Fichier absent ou illisible : valeurs par défaut (seule l'apparence est concernée).
    /// Un fichier illisible est copié à côté avant d'être un jour remplacé.
    pub fn load(path: &Path) -> Prefs {
        let Ok(bytes) = std::fs::read(path) else { return Prefs::default() };
        toml::from_slice(&bytes).unwrap_or_else(|_| {
            let _ = std::fs::write(path.with_extension("illisible.toml"), &bytes);
            Prefs::default()
        })
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let fail = |e: String| {
            Error::new(
                t!("Impossible d'enregistrer l'apparence. Vérifie l'espace disque.", "Could not save the appearance. Check the disk space."),
                format!("{} : {e}", path.display()),
            )
        };
        let text = toml::to_string_pretty(self).map_err(|e| fail(e.to_string()))?;
        paths::write_atomic(path, text.as_bytes()).map_err(|e| fail(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matiere::Kind;

    #[test]
    fn valeurs_par_defaut() {
        let dir = tempfile::tempdir().unwrap();
        let p = Prefs::load(&dir.path().join("absent.toml"));
        assert!(!p.system_frame);
        assert_eq!(p.window_style, WindowStyle::Windows);
        assert_eq!(p.matiere.matiere, Kind::Opaque);
        assert!(!p.matiere.suivre_entraille);
    }

    #[test]
    fn illisible_mis_de_cote() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("apparence.toml");
        std::fs::write(&path, "window_style = \"Autre\"").unwrap();
        assert_eq!(Prefs::load(&path), Prefs::default());
        assert_eq!(std::fs::read_to_string(dir.path().join("apparence.illisible.toml")).unwrap(), "window_style = \"Autre\"");
    }

    #[test]
    fn aller_retour() {
        let path = tempfile::tempdir().unwrap().path().join("Réglages/apparence.toml");
        for teinte in [None, Some([10, 20, 30])] {
            let p = Prefs {
                system_frame: true,
                window_style: WindowStyle::MacCustom,
                matiere: MatierePrefs { matiere: Kind::Aquarelle, teinte, opacite: 0.25, flou: 7, saturation: 0.5, suivre_entraille: true },
            };
            p.save(&path).unwrap();
            assert_eq!(Prefs::load(&path), p);
        }
        std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }
}
