//! Documents d'un projet : PDF, images, Markdown et fichiers de bureautique. Lecture seule.

use std::cmp::Reverse;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::projects::scan::is_ignored;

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
    pub kind: Kind,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// Au-delà, la liste ne serait plus lisible.
const MAX: usize = 2000;

#[derive(Debug, Default)]
pub struct Index {
    /// Ceux de `Docs/` d'abord, puis les plus récents.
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

/// Liste les documents du projet. `None` : arrêté par `cancelled`. À lancer hors du fil de
/// l'interface. Les dossiers cachés, ceux qu'Unreal recrée et les liens ne sont pas parcourus.
pub fn index(uproject: &Path, cancelled: impl Fn() -> bool) -> Option<Index> {
    let mut out = Index::default();
    let Some(root) = uproject.parent() else { return Some(out) };
    // Vignette du projet, déjà affichée en haut de sa page.
    let thumbnail = uproject.with_extension("png");
    let mut todo = vec![root.to_path_buf()];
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
                && path != thumbnail
                && let Some(kind) = kind(&path)
            {
                let place = path.strip_prefix(root).unwrap_or(&path).display().to_string();
                let metadata = entry.metadata().ok();
                out.documents.push(Document {
                    name: name_text.into_owned(),
                    place,
                    kind,
                    size: metadata.as_ref().map_or(0, |m| m.len()),
                    modified: metadata.and_then(|m| m.modified().ok()),
                    path,
                });
            }
        }
    }
    let in_docs = |d: &Document| d.path.strip_prefix(root).ok().and_then(|p| p.components().next()).is_some_and(|c| c.as_os_str().eq_ignore_ascii_case("Docs"));
    out.documents.sort_by_cached_key(|d| (!in_docs(d), Reverse(d.modified), d.place.to_lowercase()));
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
        assert_eq!(found.pop(), Some(("README.md", Kind::Markdown)), "Docs/ d'abord");
        found.sort_by_key(|f| f.0);
        assert_eq!(found, [("GDD.PDF", Kind::Pdf), ("planning.docx", Kind::Other), ("été.jpg", Kind::Image)]);
        let photo = index.documents.iter().find(|d| d.kind == Kind::Image).unwrap();
        assert_eq!(Path::new(&photo.place), Path::new("Docs/Références/été.jpg"));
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
