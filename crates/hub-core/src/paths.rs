//! Emplacement des réglages de la machine et écriture sans risque.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::{Error, Result};

/// Nom provisoire de l'app, utilisé pour son dossier de réglages.
const APP: &str = "UE Hub";

/// Fichier des réglages de la machine, dans `%APPDATA%` sous Windows et `~/.config` sous Linux.
pub fn config_file() -> Result<PathBuf> {
    directories::ProjectDirs::from("", "", APP)
        .map(|d| d.config_dir().join("config.toml"))
        .ok_or_else(|| Error::new("Dossier personnel introuvable. Vérifie ta session, puis relance le Hub.", "ProjectDirs::from : aucun dossier"))
}

/// Copies de secours de tous les projets.
pub fn backups_dir() -> Result<PathBuf> {
    directories::ProjectDirs::from("", "", APP)
        .map(|d| d.data_local_dir().join("Copies de secours"))
        .ok_or_else(|| Error::new("Dossier personnel introuvable. Vérifie ta session, puis relance le Hub.", "ProjectDirs::from : aucun dossier"))
}

/// Remplace un fichier d'un seul coup : l'ancien reste intact si l'écriture échoue.
/// Crée le dossier si besoin.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace_with(path, |f| f.write_all(bytes))
}

fn replace_with(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "chemin sans dossier"))?;
    std::fs::create_dir_all(dir)?;
    // Même dossier que la cible : le renommage final ne change pas de disque.
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    write(tmp.as_file_mut())?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ecriture_interrompue_garde_l_ancien_fichier() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        write_atomic(&path, b"ancien").unwrap();

        let err = replace_with(&path, |f| {
            f.write_all(b"nouv")?;
            Err(io::ErrorKind::StorageFull.into())
        })
        .unwrap_err();

        assert_eq!(err.kind(), io::ErrorKind::StorageFull);
        assert_eq!(std::fs::read(&path).unwrap(), b"ancien");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "aucun fichier temporaire oublié");
    }

    #[test]
    fn ecriture_remplace_le_fichier() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        write_atomic(&path, b"ancien").unwrap();
        write_atomic(&path, b"nouveau").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"nouveau");
    }
}
