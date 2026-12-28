//! Recherche des projets Unreal et Unity, et des dépôts sans moteur, dans les dossiers choisis.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use super::{Kind, Project, unity, uproject};
use crate::Error;

/// Dossiers recréés par Unreal, et données internes de Git : jamais parcourus.
const IGNORED: [&str; 5] = ["Binaries", "Intermediate", "Saved", "DerivedDataCache", ".git"];

/// Faux projets des tests, et bibliothèques copiées.
const PASSED_OVER: [&str; 2] = ["fixtures", "node_modules"];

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
    let mut todo: Vec<Todo> = dirs.iter().rev().map(|dir| Todo { dir: dir.clone(), hidden: false }).collect();
    let mut repositories = Vec::new();

    while let Some(Todo { dir, hidden }) = todo.pop() {
        if cancelled(out.projects.len()) {
            out.cancelled = true;
            break;
        }
        if !seen.insert(identity(&dir)) {
            continue;
        }
        match std::fs::read_dir(&dir) {
            Ok(entries) => {
                let unity = unity::is_root(&dir);
                if unity {
                    out.projects.push(unity::read(&dir.join(unity::SETTINGS)));
                }
                // Un sous-module n'a qu'un fichier `.git` : il fait partie de l'autre dépôt.
                if !hidden && dir.join(".git/HEAD").is_file() {
                    repositories.push(dir.clone());
                }
                // Ce que Cargo compile, reconnu à son voisin.
                let cargo = dir.join("Cargo.toml").is_file();
                for entry in entries {
                    // Une entrée illisible ne fait pas perdre le reste du dossier.
                    let entry = entry.and_then(|e| Ok((e.path(), e.file_name(), e.file_type()?)));
                    let (path, name, kind) = match entry {
                        Ok(e) => e,
                        Err(e) => {
                            out.warnings.push(unreadable(&dir, &e));
                            continue;
                        }
                    };
                    if kind.is_dir() {
                        let recreated = (unity && is_recreated(Kind::Unity, &name)) || (cargo && name == "target");
                        if !recreated && !is_passed_over(&name) {
                            todo.push(Todo { dir: path, hidden: hidden || name.to_string_lossy().starts_with('.') });
                        }
                    } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("uproject")) && (kind.is_file() || path.is_file()) && seen.insert(identity(&path)) {
                        out.projects.push(uproject::read(&path));
                    }
                }
            }
            Err(e) => out.warnings.push(unreadable(&dir, &e)),
        }
    }
    out.projects.extend(plain(repositories, &out.projects));
    out.projects.sort_by_cached_key(|p| (p.name.to_lowercase(), p.file.clone()));
    out
}

struct Todo {
    dir: PathBuf,
    /// Sous un dossier caché : un dépôt y appartient à un outil.
    hidden: bool,
}

/// Dépôts sans projet Unreal ni Unity, dedans ou autour. Un dépôt rangé dans un autre en fait partie.
fn plain(mut repositories: Vec<PathBuf>, projects: &[Project]) -> Vec<Project> {
    let roots: Vec<&Path> = projects.iter().filter_map(|p| p.file.parent()).collect();
    repositories.retain(|r| !roots.iter().any(|root| root.starts_with(r) || r.starts_with(root)));
    // Le dossier d'un dépôt vient toujours avant ceux qu'il contient.
    repositories.sort();
    let mut kept: Vec<PathBuf> = Vec::new();
    for r in repositories {
        if !kept.iter().any(|k| r.starts_with(k)) {
            kept.push(r);
        }
    }
    kept.into_iter().map(|dir| dir.join(".git")).map(|file| Project { name: super::name(&file), file, engine_association: None, problem: None }).collect()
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

/// Jamais parcourus pour y chercher un projet.
pub(crate) fn is_passed_over(name: &OsStr) -> bool {
    is_ignored(name) || PASSED_OVER.iter().any(|i| name.eq_ignore_ascii_case(i))
}

/// Dossier que les outils recréent, à la racine d'un projet : son contenu ne dit rien du travail fait.
pub(super) fn is_recreated(kind: Kind, name: &OsStr) -> bool {
    let list: &[&str] = match kind {
        Kind::Unreal => return is_ignored(name),
        Kind::Unity => &unity::RECREATED,
        Kind::Plain => &["target", "node_modules"],
    };
    is_ignored(name) || list.iter().any(|i| name.eq_ignore_ascii_case(i))
}
