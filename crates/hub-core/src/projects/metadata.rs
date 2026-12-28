//! Image, taille et date d'un projet. Lit le disque : à lancer hors du fil de l'interface.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::scan::is_recreated;
use super::{Kind, Project, logo, unity};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Metadata {
    /// Taille de tout le dossier du projet, en octets.
    pub size: u64,
    /// Dernière modification d'un fichier du projet, hors dossiers recréés par les outils et `.git`.
    pub modified: Option<SystemTime>,
    /// Une partie du dossier n'a pas pu être lue : la vraie taille est plus grande.
    pub partial: bool,
}

/// Images possibles, la meilleure d'abord : l'écran de lancement du projet, son image, la capture faite
/// par l'éditeur, puis l'écran de lancement du moteur, le même pour tous. Unity : son écran de lancement seulement.
/// Sans moteur : le logo de l'app.
pub fn thumbnails(project: &Project, engine: Option<&Path>) -> Vec<PathBuf> {
    let dir = project.file.parent().unwrap_or(Path::new(""));
    match project.kind() {
        Kind::Unreal => {}
        Kind::Unity => return unity::splash(dir),
        Kind::Plain => return logo::find(&project.name, dir),
    }
    let splash = |place: PathBuf, name: &str| ["png", "jpg", "bmp"].map(|e| place.join("Content").join("Splash").join(format!("{name}.{e}")));
    // `EdSplash` : celui de l'éditeur ; `Splash` : celui du jeu.
    let mut all = [splash(dir.to_path_buf(), "EdSplash"), splash(dir.to_path_buf(), "Splash")].concat();
    all.extend([project.file.with_extension("png"), dir.join("Saved").join("AutoScreenshot.png")]);
    all.extend(engine.into_iter().flat_map(|e| splash(e.join("Engine"), "EdSplash")));
    all
}

/// Mesure le dossier d'un projet, sans suivre les liens. `None` : arrêté par `cancelled`.
pub fn measure(project: &Project, cancelled: impl Fn() -> bool) -> Option<Metadata> {
    let mut out = Metadata::default();
    let kind = project.kind();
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
                todo.push((entry.path(), dated && !is_recreated(kind, &entry.file_name())));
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
        let images = thumbnails(&project, Some(Path::new("/moteur")));
        let place = |p: PathBuf| images.iter().position(|i| *i == p).unwrap();
        let order = [
            root.join("Content/Splash/EdSplash.png"),
            root.join("Content/Splash/EdSplash.bmp"),
            root.join("Content/Splash/Splash.png"),
            root.join("Jeu.png"),
            root.join("Saved/AutoScreenshot.png"),
        ]
        .map(place);
        assert!(order.is_sorted() && order[0] == 0);
        assert_eq!(*images.last().unwrap(), Path::new("/moteur/Engine/Content/Splash/EdSplash.bmp"));
        assert!(thumbnails(&project, None).iter().all(|i| i.starts_with(&root)));
    }
}
