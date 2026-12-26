//! Recherche des `.uproject` dans les dossiers choisis.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs::DirEntry;
use std::io;
use std::path::{Path, PathBuf};

use super::{Project, uproject};
use crate::Error;

/// Dossiers recréés par Unreal, et données internes de Git : jamais parcourus.
const IGNORED: [&str; 5] = ["Binaries", "Intermediate", "Saved", "DerivedDataCache", ".git"];

/// Résultat d'un scan.
#[derive(Debug, Default)]
pub struct Scan {
    /// Projets trouvés, triés par nom.
    pub projects: Vec<Project>,
    /// Dossiers qui n'ont pas pu être lus ; les autres l'ont été.
    pub warnings: Vec<Error>,
    /// Arrêté avant la fin : la liste est incomplète.
    pub cancelled: bool,
}

/// Cherche les projets dans `dirs`. À lancer hors du fil de l'interface ; la recherche s'arrête
/// dès que `cancelled`, appelé avant chaque dossier avec le nombre de projets trouvés, renvoie vrai.
///
/// Les liens vers des dossiers ne sont pas suivis : ils peuvent mener à tout le disque (`z:` de
/// Wine) ou à des dossiers système interdits (jonctions de `Documents` sous Windows). Un dossier
/// choisi peut, lui, être un lien.
pub fn scan(dirs: &[PathBuf], cancelled: impl Fn(usize) -> bool) -> Scan {
    let mut out = Scan::default();
    // Déjà vus : évite les doublons quand des dossiers choisis se recouvrent.
    let mut seen = HashSet::new();
    let mut todo: Vec<PathBuf> = dirs.iter().rev().cloned().collect();

    while let Some(dir) = todo.pop() {
        if cancelled(out.projects.len()) {
            out.cancelled = true;
            break;
        }
        if !seen.insert(identity(&dir)) {
            continue;
        }
        match std::fs::read_dir(&dir) {
            Ok(entries) => {
                for entry in entries {
                    // Une entrée illisible ne fait pas perdre le reste du dossier.
                    if let Err(e) = entry.and_then(|e| visit(&e, &mut seen, &mut todo, &mut out.projects)) {
                        out.warnings.push(unreadable(&dir, &e));
                    }
                }
            }
            Err(e) => out.warnings.push(unreadable(&dir, &e)),
        }
    }
    out.projects.sort_by_cached_key(|p| (p.name.to_lowercase(), p.file.clone()));
    out
}

fn visit(entry: &DirEntry, seen: &mut HashSet<PathBuf>, todo: &mut Vec<PathBuf>, projects: &mut Vec<Project>) -> io::Result<()> {
    let (path, kind) = (entry.path(), entry.file_type()?);
    if kind.is_dir() {
        if !is_ignored(&entry.file_name()) {
            todo.push(path);
        }
    } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("uproject")) && (kind.is_file() || path.is_file()) && seen.insert(identity(&path)) {
        projects.push(uproject::read(&path));
    }
    Ok(())
}

/// Vrai chemin, ou le chemin tel quel si le système ne sait pas le donner (certains disques virtuels).
fn identity(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn unreadable(dir: &Path, e: &io::Error) -> Error {
    Error::new(
        format!("Dossier illisible, en tout ou en partie : {}. Vérifie qu'il existe, que son disque est branché et que tu y as accès.", dir.display()),
        format!("{} : {e}", dir.display()),
    )
}

pub(crate) fn is_ignored(name: &OsStr) -> bool {
    // Clonage en cours, ou interrompu : projet incomplet.
    IGNORED.iter().any(|i| name.eq_ignore_ascii_case(i)) || name.to_string_lossy().starts_with(crate::vcs::TEMPORARY)
}
