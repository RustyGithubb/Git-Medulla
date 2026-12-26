//! Copies de secours : hors des projets, dans le dossier de données du Hub. Jamais effacées par lui.

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Copie `files`, donnés depuis `root`, dans un dossier neuf sous `base/<projet>`. Rend ce dossier.
/// Une erreur en route laisse les copies déjà faites, et `root` intact.
pub(super) fn copy(base: &Path, project: &str, root: &Path, files: &[PathBuf]) -> io::Result<PathBuf> {
    let above = base.join(project);
    std::fs::create_dir_all(&above)?;
    let day = day(SystemTime::now());
    let mut n = 1;
    let dir = loop {
        let dir = above.join(format!("{day} copie {n}"));
        match std::fs::create_dir(&dir) {
            Ok(()) => break dir,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e),
        }
    };
    for file in files {
        let (from, to) = (root.join(file), dir.join(file));
        // À travers un lien, la copie recréée ici mènerait au fichier d'origine : il serait vidé.
        if let Some(link) = link_above(root, file).or_else(|| link_above(&dir, file)) {
            return Err(io::Error::other(format!("{} : dans un dossier qui est un lien", link.display())));
        }
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        copy_one(&from, &to)?;
    }
    Ok(dir)
}

/// Premier dossier de `file`, donné depuis `root`, qui est un lien vers ailleurs.
pub(super) fn link_above(root: &Path, file: &Path) -> Option<PathBuf> {
    let mut folders: Vec<&Path> = file.ancestors().skip(1).filter(|p| !p.as_os_str().is_empty()).collect();
    folders.reverse();
    folders.into_iter().find(|p| root.join(p).symlink_metadata().is_ok_and(|m| m.is_symlink())).map(Path::to_path_buf)
}

/// Copie un fichier, ou un lien sans le suivre.
pub(crate) fn copy_one(from: &Path, to: &Path) -> io::Result<()> {
    if from.symlink_metadata()?.is_symlink() {
        let target = std::fs::read_link(from)?;
        #[cfg(unix)]
        return std::os::unix::fs::symlink(target, to);
        #[cfg(windows)]
        return std::os::windows::fs::symlink_file(target, to);
    }
    let size = std::fs::copy(from, to)?;
    // Sur le disque avant que l'original soit remplacé.
    // Windows : un asset réservable est en lecture seule, et sa copie aussi, qui refuserait `sync_all`.
    #[cfg(windows)]
    let locked = {
        let mut rights = to.metadata()?.permissions();
        let locked = rights.readonly();
        if locked {
            #[expect(clippy::permissions_set_readonly_false, reason = "Windows seulement : un simple attribut")]
            rights.set_readonly(false);
            std::fs::set_permissions(to, rights)?;
        }
        locked
    };
    std::fs::File::options().write(true).open(to).or_else(|_| std::fs::File::open(to))?.sync_all()?;
    #[cfg(windows)]
    if locked {
        let mut rights = to.metadata()?.permissions();
        rights.set_readonly(true);
        std::fs::set_permissions(to, rights)?;
    }
    if size != from.metadata()?.len() {
        return Err(io::Error::other(format!("{} : copie incomplète", to.display())));
    }
    Ok(())
}

/// « 2026-12-24 », en temps universel.
fn day(at: SystemTime) -> String {
    crate::date::text(crate::date::of(at))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn jours() {
        for (secs, text) in [(0, "1970-01-01"), (951_782_400, "2000-02-29"), (951_868_800, "2000-03-01"), (1_798_070_400, "2026-12-24"), (1_735_689_599, "2024-12-31")] {
            assert_eq!(day(UNIX_EPOCH + Duration::from_secs(secs)), text);
        }
    }

    #[test]
    fn copies_jamais_melangees() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("projet");
        std::fs::create_dir_all(root.join("Été")).unwrap();
        std::fs::write(root.join("Été/a"), "un").unwrap();
        let base = tmp.path().join("secours");
        let first = copy(&base, "Forêt", &root, &["Été/a".into()]).unwrap();
        std::fs::write(root.join("Été/a"), "deux").unwrap();
        let second = copy(&base, "Forêt", &root, &["Été/a".into()]).unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read_to_string(first.join("Été/a")).unwrap(), "un");
        assert!(copy(&base, "Forêt", &root, &["absent".into()]).is_err());
    }
}
