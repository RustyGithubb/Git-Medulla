//! Image, taille et date d'un projet. Lit le disque : à lancer hors du fil de l'interface.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::Project;
use super::scan::is_ignored;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Metadata {
    /// Taille de tout le dossier du projet, en octets.
    pub size: u64,
    /// Dernière modification d'un fichier du projet, hors dossiers recréés par Unreal et `.git`.
    pub modified: Option<SystemTime>,
    /// Une partie du dossier n'a pas pu être lue : la vraie taille est plus grande.
    pub partial: bool,
}

/// Images possibles, la meilleure d'abord : celle du projet, puis la capture faite par l'éditeur.
pub fn thumbnails(project: &Project) -> [PathBuf; 2] {
    let dir = project.file.parent().unwrap_or(Path::new(""));
    [project.file.with_extension("png"), dir.join("Saved").join("AutoScreenshot.png")]
}

/// Mesure le dossier d'un projet, sans suivre les liens. `None` : arrêté par `cancelled`.
pub fn measure(project: &Project, cancelled: impl Fn() -> bool) -> Option<Metadata> {
    let mut out = Metadata::default();
    // Dossier, et faut-il compter la date de ses fichiers.
    let mut todo = vec![(project.file.parent()?.to_path_buf(), true)];
    while let Some((dir, dated)) = todo.pop() {
        if cancelled() {
            return None;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            out.partial = true;
            continue;
        };
        for entry in entries {
            // `DirEntry::metadata` ne suit pas les liens.
            let Ok((entry, meta)) = entry.and_then(|e| e.metadata().map(|m| (e, m))) else {
                out.partial = true;
                continue;
            };
            if meta.is_dir() {
                todo.push((entry.path(), dated && !is_ignored(&entry.file_name())));
            } else if meta.is_file() {
                out.size += meta.len();
                if dated {
                    out.modified = out.modified.max(meta.modified().ok());
                }
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn taille_totale_et_date_du_vrai_contenu() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Forêt d'hiver");
        let at = |days: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + days * 86_400);
        for (path, size, days) in [("Jeu.uproject", 10, 0), ("Content/Été/a.uasset", 200, 5), ("Saved/Logs/log.txt", 3000, 9), (".git/index", 40, 9)] {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, vec![0; size]).unwrap();
            std::fs::File::options().write(true).open(&path).unwrap().set_modified(at(days)).unwrap();
        }
        let project = Project { name: "Jeu".into(), file: root.join("Jeu.uproject"), engine_association: None, problem: None };
        assert_eq!(measure(&project, || false), Some(Metadata { size: 3250, modified: Some(at(5)), partial: false }));
        assert_eq!(measure(&project, || true), None);
        assert_eq!(thumbnails(&project), [root.join("Jeu.png"), root.join("Saved/AutoScreenshot.png")]);
    }
}
