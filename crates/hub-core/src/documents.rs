//! Documents d'un projet : PDF, images, Markdown et fichiers de bureautique.

mod edit;
mod links;

use std::cmp::Reverse;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::projects::scan::is_ignored;
use crate::{Error, Result};

pub use edit::{Saved, Source, TEXT_MAX, create, delete, import_image, is_editable, load, move_to, rename, save};
pub use links::{Fix, broken_by, relative, relink, target};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pdf,
    Image,
    Markdown,
    /// Ouvert avec l'application du système.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub path: PathBuf,
    pub name: String,
    /// Chemin affiché, depuis le dossier du projet.
    pub place: String,
    /// Sous-dossier de `Docs`, séparé par des « / ». Vide : directement dans `Docs`.
    pub folder: String,
    pub kind: Kind,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// Au-delà, la liste ne serait plus lisible.
const MAX: usize = 2000;

#[derive(Debug, Default)]
pub struct Index {
    /// Les plus récents devant.
    pub documents: Vec<Document>,
    /// Un dossier n'a pas pu être lu, ou il y a trop de documents.
    pub partial: bool,
}

/// Format d'un document, d'après son extension. `None` : pas un document.
pub fn kind(file: &Path) -> Option<Kind> {
    let ext = file.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "pdf" => Some(Kind::Pdf),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" => Some(Kind::Image),
        "md" | "markdown" => Some(Kind::Markdown),
        "txt" | "rtf" | "doc" | "docx" | "odt" | "xls" | "xlsx" | "ods" | "csv" | "ppt" | "pptx" | "odp" => Some(Kind::Other),
        _ => None,
    }
}

/// Dossier `Docs` du projet, quelle que soit sa casse. Un lien, qui mènerait peut-être ailleurs, n'est pas suivi.
fn docs_dir(root: &Path) -> std::io::Result<Option<PathBuf>> {
    let mut entries = std::fs::read_dir(root)?.flatten();
    Ok(entries.find(|e| e.file_name().eq_ignore_ascii_case("Docs") && e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()))
}

/// Dossier `Docs` du projet, créé s'il manque.
pub fn folder(uproject: &Path) -> Result<PathBuf> {
    let root = uproject.parent().unwrap_or(Path::new(""));
    let failed = |e: std::io::Error, path: &Path| {
        Error::new("Le dossier « Docs » n'a pas pu être créé. Vérifie que le dossier du projet n'est pas en lecture seule.", format!("{} : {e}", path.display()))
    };
    if let Some(dir) = docs_dir(root).map_err(|e| failed(e, root))? {
        return Ok(dir);
    }
    let dir = root.join("Docs");
    if let Err(e) = std::fs::create_dir(&dir)
        && e.kind() != ErrorKind::AlreadyExists
    {
        return Err(failed(e, &dir));
    }
    if !std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
        return Err(Error::new("« Docs » n'est pas un vrai dossier dans ce projet. Renomme-le, puis réessaie.", dir.display()));
    }
    Ok(dir)
}

/// Liste les documents rangés dans `Docs/`, sous-dossiers compris. `None` : arrêté par `cancelled`. À lancer
/// hors du fil de l'interface. Les dossiers cachés, ceux qu'Unreal recrée et les liens ne sont pas parcourus.
pub fn index(uproject: &Path, cancelled: impl Fn() -> bool) -> Option<Index> {
    let mut out = Index::default();
    let Some(root) = uproject.parent() else { return Some(out) };
    let mut todo = match docs_dir(root) {
        Ok(dir) => Vec::from_iter(dir),
        Err(_) => {
            out.partial = true;
            Vec::new()
        }
    };
    let docs = todo.first().cloned().unwrap_or_default();
    while let Some(dir) = todo.pop() {
        if cancelled() {
            return None;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            out.partial = true;
            continue;
        };
        for entry in entries {
            let Ok((entry, file_type)) = entry.and_then(|e| e.file_type().map(|t| (e, t))) else {
                out.partial = true;
                continue;
            };
            let (path, name) = (entry.path(), entry.file_name());
            let name_text = name.to_string_lossy();
            // « ._ » et « ~$ » : fichiers de service de macOS et d'Office.
            if name_text.starts_with('.') || name_text.starts_with("~$") {
                continue;
            }
            if file_type.is_dir() {
                if !is_ignored(&name) {
                    todo.push(path);
                }
            } else if file_type.is_file()
                && let Some(kind) = kind(&path)
            {
                let place = path.strip_prefix(root).unwrap_or(&path).display().to_string();
                let folder = dir.strip_prefix(&docs).unwrap_or(&dir).components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
                let metadata = entry.metadata().ok();
                out.documents.push(Document {
                    name: name_text.into_owned(),
                    place,
                    folder,
                    kind,
                    size: metadata.as_ref().map_or(0, |m| m.len()),
                    modified: metadata.and_then(|m| m.modified().ok()),
                    path,
                });
            }
        }
    }
    out.documents.sort_by_cached_key(|d| (Reverse(d.modified), d.place.to_lowercase()));
    if out.documents.len() > MAX {
        out.documents.truncate(MAX);
        out.partial = true;
    }
    Some(out)
}

/// Le nom contient chaque mot cherché, sans tenir compte de la casse.
pub fn matches(name: &str, query: &str) -> bool {
    let name = name.to_lowercase();
    query.to_lowercase().split_whitespace().all(|word| name.contains(word))
}

/// Vrai pour un fichier LFS pas encore récupéré : seule sa référence est sur le disque.
pub fn is_missing_lfs(file: &Path) -> bool {
    const START: &[u8] = b"version https://git-lfs";
    let mut head = [0; START.len()];
    std::fs::File::open(file).and_then(|mut f| f.read_exact(&mut head)).is_ok() && head == START
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_classe_et_ignore() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Forêt d'hiver");
        for f in [
            "Jeu.uproject",
            "Jeu.png",
            "README.md",
            "Content/Textures/pierre.png",
            "Docs/GDD.PDF",
            "Docs/Références/été.jpg",
            "Docs/planning.docx",
            "Docs/~$planning.docx",
            "Content/Carte.uasset",
            "Content/script.sh",
            "Saved/capture.png",
            "Binaries/lisez-moi.txt",
            "Intermediate/a.pdf",
            "DerivedDataCache/b.md",
            ".git/c.md",
        ] {
            let path = root.join(f);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        }
        let index = index(&root.join("Jeu.uproject"), || false).unwrap();
        assert!(!index.partial);
        let mut found: Vec<(&str, Kind)> = index.documents.iter().map(|d| (d.name.as_str(), d.kind)).collect();
        found.sort_by_key(|f| f.0);
        assert_eq!(found, [("GDD.PDF", Kind::Pdf), ("planning.docx", Kind::Other), ("été.jpg", Kind::Image)]);
        let photo = index.documents.iter().find(|d| d.kind == Kind::Image).unwrap();
        assert_eq!(Path::new(&photo.place), Path::new("Docs/Références/été.jpg"));
        assert_eq!(photo.folder, "Références");
        assert!(super::index(&root.join("Jeu.uproject"), || true).is_none());
    }

    #[test]
    fn recherche_sans_casse() {
        for (query, found) in [("", true), ("gdd", true), ("ÉTÉ gdd", true), ("hiver", false)] {
            assert_eq!(matches("GDD - Été.pdf", query), found, "{query}");
        }
    }

    #[test]
    fn reference_lfs_reconnue() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.pdf");
        std::fs::write(&file, "version https://git-lfs.github.com/spec/v1\noid sha256:0\nsize 1\n").unwrap();
        assert!(is_missing_lfs(&file));
        std::fs::write(&file, "%PDF").unwrap();
        assert!(!is_missing_lfs(&file) && !is_missing_lfs(&dir.path().join("absent")));
    }
}
