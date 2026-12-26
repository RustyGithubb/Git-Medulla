//! Emplacement des réglages de la machine et écriture sans risque.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use directories::ProjectDirs;

use crate::{Error, Result};

/// Nom de l'app, utilisé pour ses dossiers.
const APP: &str = "Git Medulla";
/// Son premier nom : ses dossiers sont repris par `adopt_former`.
const FORMER: &str = "UE Hub";

/// Fichier des réglages de la machine, dans `%APPDATA%` sous Windows et `~/.config` sous Linux.
pub fn config_file() -> Result<PathBuf> {
    Ok(dir(|d| d.config_dir())?.join("config.toml"))
}

/// Copies de secours de tous les projets.
pub fn backups_dir() -> Result<PathBuf> {
    Ok(dir(|d| d.data_local_dir())?.join("Copies de secours"))
}

/// L'ancien dossier sert encore tant qu'il n'a pas pu être repris.
fn dir(pick: fn(&ProjectDirs) -> &Path) -> Result<PathBuf> {
    let [new, old] = both(pick).ok_or_else(|| Error::new("Dossier personnel introuvable. Vérifie ta session, puis relance Git Medulla.", "ProjectDirs::from : aucun dossier"))?;
    Ok(if !new.exists() && old.is_dir() { old } else { new })
}

fn both(pick: fn(&ProjectDirs) -> &Path) -> Option<[PathBuf; 2]> {
    let of = |app| ProjectDirs::from("", "", app).map(|d| pick(&d).to_path_buf());
    Some([of(APP)?, of(FORMER)?])
}

/// Au lancement : copie les réglages et les copies de secours de l'ancien nom vers le nouveau. L'ancien dossier reste.
pub fn adopt_former() {
    for [new, old] in [both(|d| d.config_dir()), both(|d| d.data_local_dir())].into_iter().flatten() {
        // Échec : `dir` continue avec l'ancien dossier, et le prochain lancement réessaie.
        let _ = adopt(&old, &new);
    }
}

/// Le nouveau dossier n'apparaît qu'une fois complet.
fn adopt(old: &Path, new: &Path) -> io::Result<()> {
    let (false, true, Some(parent)) = (new.exists(), old.is_dir(), new.parent()) else { return Ok(()) };
    std::fs::create_dir_all(parent)?;
    let work = tempfile::Builder::new().prefix(".gitmedulla-").tempdir_in(parent)?;
    let whole = work.path().join("copie");
    copy_dir(old, &whole)?;
    std::fs::rename(&whole, new)
}

fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::create_dir(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &to)?;
        } else {
            crate::vcs::backup::copy_one(&entry.path(), &to)?;
        }
    }
    // En dernier : un dossier en lecture seule refuserait ses fichiers.
    std::fs::set_permissions(to, from.metadata()?.permissions())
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
    fn reprend_l_ancien_dossier_une_seule_fois() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("ancien"), dir.path().join("x/nouveau"));
        adopt(&old, &new).unwrap();
        assert!(!new.exists(), "rien à reprendre");

        std::fs::create_dir_all(old.join("Copies de secours/Jeu")).unwrap();
        std::fs::write(old.join("Copies de secours/Jeu/a"), "1").unwrap();
        std::fs::write(old.join("config.toml"), "ancien").unwrap();
        adopt(&old, &new).unwrap();
        assert_eq!(std::fs::read(new.join("Copies de secours/Jeu/a")).unwrap(), b"1");
        assert_eq!(std::fs::read(old.join("config.toml")).unwrap(), b"ancien");

        std::fs::write(new.join("config.toml"), "changé").unwrap();
        adopt(&old, &new).unwrap();
        assert_eq!(std::fs::read(new.join("config.toml")).unwrap(), "changé".as_bytes());
        assert_eq!(std::fs::read_dir(new.parent().unwrap()).unwrap().count(), 1, "aucun dossier provisoire oublié");
    }

    /// Les copies de secours peuvent contenir des liens, même cassés.
    #[cfg(unix)]
    #[test]
    fn reprend_les_liens() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("ancien"), dir.path().join("nouveau"));
        std::fs::create_dir(&old).unwrap();
        std::os::unix::fs::symlink("nulle/part", old.join("lien")).unwrap();
        adopt(&old, &new).unwrap();
        assert_eq!(std::fs::read_link(new.join("lien")).unwrap(), Path::new("nulle/part"));
    }

    /// Copie impossible : rien à moitié repris, et l'ancien dossier sert encore.
    #[cfg(unix)]
    #[test]
    fn reprise_ratee() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("ancien"), dir.path().join("nouveau"));
        std::fs::create_dir(&old).unwrap();
        // Une prise réseau ne se copie pas, même par l'administrateur.
        let _socket = std::os::unix::net::UnixListener::bind(old.join("prise")).unwrap();
        assert!(adopt(&old, &new).is_err());
        assert!(!new.exists());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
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
