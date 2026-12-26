//! Post-its de l'équipe : un fichier par note dans `.hub/notes`, pour que deux personnes puissent en ajouter sans se gêner.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::{Error, Result, paths, vcs};

/// Notes au plus par projet.
pub const MAX: usize = 5;
pub const MAX_CHARS: usize = 70;
pub const MAX_WORDS: usize = 12;
/// Nombre de couleurs.
pub const COLORS: u8 = 6;

const FOLDER: &str = ".hub/notes";
/// Bien au-delà d'une note : un fichier plus gros n'en est pas une.
const MAX_BYTES: u64 = 16 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// Peut contenir des liens `[mot](https://…)`.
    pub text: String,
    #[serde(default)]
    pub color: u8,
    #[serde(default)]
    pub author: String,
    /// Secondes depuis 1970.
    #[serde(default)]
    pub date: u64,
}

/// Une note lue, ou le fichier qui n'a pas pu l'être.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Nom du fichier, sans extension.
    pub id: String,
    pub note: Result<Note>,
    /// Contenu du fichier au moment de la lecture.
    raw: Vec<u8>,
    /// Pas encore envoyée : l'équipe ne la voit pas.
    pub unsent: bool,
}

/// Morceau de texte d'une note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Text(String),
    Link { word: String, address: String },
}

fn folder(dir: &Path) -> Result<PathBuf> {
    // Un lien reçu avec le projet pourrait mener hors de lui.
    for part in [".hub", FOLDER] {
        if dir.join(part).symlink_metadata().is_ok_and(|m| !m.is_dir()) {
            return Err(Error::new("Le dossier des notes n'est pas un vrai dossier. Git Medulla n'y touche pas.", dir.join(part).display()));
        }
    }
    Ok(dir.join(FOLDER))
}

/// Notes du projet, les plus anciennes d'abord. À lancer hors du fil de l'interface.
pub fn read(dir: &Path) -> Result<Vec<Entry>> {
    let folder = folder(dir)?;
    let files = match std::fs::read_dir(&folder) {
        Ok(files) => files,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(Error::new("Les notes de ce projet sont illisibles.", format!("{} : {e}", folder.display()))),
    };
    // Sans réponse de Git, aucune note n'est dite envoyée.
    let unsent = vcs::unsent_files(dir, FOLDER).unwrap_or(None);
    let mut list = Vec::new();
    for file in files.flatten() {
        let path = file.path();
        if path.extension().is_none_or(|e| e != "toml") {
            continue;
        }
        let id = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let raw = open(&path);
        let bytes = raw.clone().unwrap_or_default();
        let sent = unsent.as_ref().is_some_and(|u: &HashSet<PathBuf>| !u.contains(Path::new(&file.file_name())));
        list.push(Entry { note: raw.and_then(|b| parse(&b, &path)), raw: bytes, unsent: !sent, id });
        // Un dossier rempli exprès ne doit pas bloquer le Hub.
        if list.len() == 50 {
            break;
        }
    }
    list.sort_by(|a, b| (a.note.as_ref().map_or(u64::MAX, |n| n.date), &a.id).cmp(&(b.note.as_ref().map_or(u64::MAX, |n| n.date), &b.id)));
    Ok(list)
}

fn unreadable(path: &Path, cause: impl std::fmt::Display) -> Error {
    Error::new("Cette note est illisible. Son fichier n'est pas modifié.", format!("{} : {cause}", path.display()))
}

fn open(path: &Path) -> Result<Vec<u8>> {
    let kind = path.symlink_metadata().map_err(|e| unreadable(path, e))?;
    if !kind.is_file() || kind.len() > MAX_BYTES {
        return Err(unreadable(path, "pas un fichier de note"));
    }
    std::fs::read(path).map_err(|e| unreadable(path, e))
}

fn parse(bytes: &[u8], path: &Path) -> Result<Note> {
    let text = std::str::from_utf8(bytes).map_err(|e| unreadable(path, e))?;
    let mut note: Note = toml::from_str(text).map_err(|e| unreadable(path, e))?;
    note.color %= COLORS;
    Ok(note)
}

/// Texte affiché : les liens n'y comptent que pour leur mot.
pub fn shown(text: &str) -> String {
    pieces(text)
        .into_iter()
        .map(|p| match p {
            Piece::Text(t) => t,
            Piece::Link { word, .. } => word,
        })
        .collect()
}

/// Ce qui empêche d'enregistrer ce texte.
pub fn refuse(text: &str) -> Option<&'static str> {
    let shown = shown(text);
    if shown.trim().is_empty() {
        Some("Écris au moins un mot.")
    } else if shown.split_whitespace().count() > MAX_WORDS || shown.chars().count() > MAX_CHARS {
        Some("Trop long : 12 mots et 70 caractères au plus.")
    } else {
        None
    }
}

/// Écrit une note neuve, ou `old` modifiée. Une note illisible, ou changée entre-temps, n'est jamais écrasée.
pub fn save(dir: &Path, old: Option<&Entry>, mut note: Note) -> Result<()> {
    if let Some(why) = refuse(&note.text) {
        return Err(Error::new(why, "note refusée"));
    }
    let folder = folder(dir)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    note.text = note.text.trim().to_owned();
    note.date = now.as_secs();
    let path = match old {
        Some(old) => {
            let first = old.note.clone()?;
            note.date = first.date;
            unchanged(&folder, old)?
        }
        None => {
            if read(dir)?.len() >= MAX {
                return Err(Error::new("5 notes au plus : supprime-en une pour en ajouter.", "nombre de notes"));
            }
            // Deux machines ne tirent pas le même nom ; le programme et l'heure n'y suffisent pas toujours.
            let mut n = 0;
            loop {
                let path = folder.join(format!("{:x}-{:x}.toml", now.as_nanos(), std::process::id() + n));
                if !path.exists() {
                    break path;
                }
                n += 1;
            }
        }
    };
    let text = toml::to_string_pretty(&note).map_err(|e| Error::new("La note n'a pas pu être écrite.", e))?;
    paths::write_atomic(&path, text.as_bytes())
        .map_err(|e| Error::new("La note n'a pas pu être écrite. Vérifie les droits et la place sur le disque.", format!("{} : {e}", path.display())))
}

/// Supprime une note, après copie dans les copies de secours.
pub fn delete(dir: &Path, old: &Entry, backups: &Path) -> Result<()> {
    let folder = folder(dir)?;
    let path = unchanged(&folder, old)?;
    let project = dir.file_name().unwrap_or_default().to_string_lossy();
    let name = PathBuf::from(FOLDER).join(path.file_name().unwrap_or_default());
    let fail = |e: std::io::Error| Error::new("La note n'a pas pu être supprimée.", format!("{} : {e}", path.display()));
    vcs::keep_copy(backups, &project, dir, &[name]).map_err(fail)?;
    std::fs::remove_file(&path).map_err(fail)
}

/// Chemin d'une note, si son fichier est toujours celui qui a été lu.
fn unchanged(folder: &Path, old: &Entry) -> Result<PathBuf> {
    let path = folder.join(format!("{}.toml", old.id));
    let now = std::fs::read(&path).ok();
    if old.note.is_ok() && now.as_ref() != Some(&old.raw) {
        return Err(Error::new("Cette note a changé entre-temps. Relis-la, puis recommence.", path.display()));
    }
    Ok(path)
}

/// Découpe le texte. Un lien refusé reste du texte simple, réduit à son mot.
pub fn pieces(text: &str) -> Vec<Piece> {
    let mut list = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('[') {
        let after = &rest[start + 1..];
        let link = after.split_once("](").and_then(|(word, tail)| tail.split_once(')').map(|(address, next)| (word, address, next)));
        match link.filter(|(word, ..)| !word.trim().is_empty() && !word.contains(['[', ']', '\n'])) {
            Some((word, address, next)) => {
                plain += &rest[..start];
                if is_safe(address) {
                    if !plain.is_empty() {
                        list.push(Piece::Text(std::mem::take(&mut plain)));
                    }
                    list.push(Piece::Link { word: word.to_owned(), address: address.to_owned() });
                } else {
                    plain += word;
                }
                rest = next;
            }
            None => {
                plain += &rest[..=start];
                rest = after;
            }
        }
    }
    plain += rest;
    if !plain.is_empty() {
        list.push(Piece::Text(plain));
    }
    list
}

/// Adresse web qu'une note peut ouvrir. Les notes viennent d'autres personnes : rien d'autre que http et https,
/// et rien qui déguise la destination.
pub fn is_safe(address: &str) -> bool {
    let Some(rest) = address.strip_prefix("https://").or_else(|| address.strip_prefix("http://")) else { return false };
    let host = host_of(rest);
    // Un domaine en lettres étrangères doit être écrit sous sa vraie forme, `xn--…`.
    let clean = |c: char| c.is_ascii_graphic() && !matches!(c, '"' | '<' | '>' | '\\' | '`' | '(' | ')');
    !host.is_empty() && !host.contains('@') && host.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '[') && address.len() <= 2000 && address.chars().all(clean)
}

fn host_of(rest: &str) -> &str {
    rest.split(['/', '?', '#']).next().unwrap_or_default()
}

/// Domaine à montrer avant d'ouvrir un lien.
pub fn domain(address: &str) -> &str {
    address.split_once("://").map_or("", |(_, rest)| host_of(rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(text: &str) -> Note {
        Note { text: text.into(), color: 2, author: "Zoé".into(), date: 0 }
    }

    #[test]
    fn ajouter_modifier_supprimer() {
        let tmp = tempfile::tempdir().unwrap();
        let (dir, backups) = (tmp.path().join("Forêt"), tmp.path().join("secours"));
        std::fs::create_dir(&dir).unwrap();
        assert!(read(&dir).unwrap().is_empty() && !dir.join(".hub").exists());
        for i in 0..MAX {
            save(&dir, None, note(&format!("note {i}"))).unwrap();
        }
        assert!(save(&dir, None, note("de trop")).is_err());
        let list = read(&dir).unwrap();
        assert!(list.len() == MAX && list.iter().all(|e| e.unsent && e.note.as_ref().unwrap().date > 0));
        save(&dir, Some(&list[0]), note("changée")).unwrap();
        // L'ancienne lecture ne peut plus rien écraser.
        assert!(save(&dir, Some(&list[0]), note("encore")).is_err() && delete(&dir, &list[0], &backups).is_err());
        let now = read(&dir).unwrap();
        let changed = now.iter().find(|e| e.id == list[0].id).unwrap();
        assert_eq!((now.len(), changed.note.as_ref().unwrap().text.as_str()), (MAX, "changée"));
        delete(&dir, changed, &backups).unwrap();
        assert_eq!(read(&dir).unwrap().len(), MAX - 1);
        let copy = std::fs::read_dir(backups.join("Forêt")).unwrap().next().unwrap().unwrap().path();
        assert!(std::fs::read_to_string(copy.join(".hub/notes").join(format!("{}.toml", changed.id))).unwrap().contains("changée"));
    }

    #[test]
    fn fichier_abime_signale_sans_etre_ecrase() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join(FOLDER);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.toml"), "text = « cassé").unwrap();
        std::fs::write(folder.join("b.toml"), "text = 'bien'\ncolor = 200").unwrap();
        let list = read(tmp.path()).unwrap();
        let broken = list.iter().find(|e| e.id == "a").unwrap();
        assert!(broken.note.is_err() && list[0].note.as_ref().unwrap().color < COLORS);
        assert!(save(tmp.path(), Some(broken), note("x")).is_err());
        assert_eq!(std::fs::read_to_string(folder.join("a.toml")).unwrap(), "text = « cassé");
    }

    #[test]
    fn liens() {
        let link = |word: &str, address: &str| Piece::Link { word: word.into(), address: address.into() };
        assert_eq!(
            pieces("Voir [la doc](https://example.com/a?b=1) vite"),
            [Piece::Text("Voir ".into()), link("la doc", "https://example.com/a?b=1"), Piece::Text(" vite".into())]
        );
        for bad in [
            "javascript:alert(1",
            "file:///etc/passwd",
            "https://banque.fr@pirate.fr/",
            "https://exa mple.com",
            "https://bаnque.fr",
            "https://a.fr/\u{202e}x",
            "http://",
            "https://-x",
        ] {
            assert!(!is_safe(bad), "{bad}");
            assert!(pieces(&format!("[mot]({bad})")).iter().all(|p| matches!(p, Piece::Text(_))));
        }
        assert_eq!(pieces("[mot](ftp://x)"), [Piece::Text("mot".into())]);
        assert_eq!(pieces("a [b] c [d"), [Piece::Text("a [b] c [d".into())]);
        assert_eq!((shown("[la doc](https://example.com) ici").as_str(), domain("https://example.com:80/x")), ("la doc ici", "example.com:80"));
        assert!(refuse(&"mot ".repeat(13)).is_some() && refuse(&"a".repeat(71)).is_some() && refuse(" ").is_some() && refuse("ok").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn lien_vers_l_exterieur_refuse() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("ailleurs/notes")).unwrap();
        std::fs::create_dir(tmp.path().join("jeu")).unwrap();
        std::os::unix::fs::symlink("../ailleurs", tmp.path().join("jeu/.hub")).unwrap();
        assert!(read(&tmp.path().join("jeu")).is_err() && save(&tmp.path().join("jeu"), None, note("x")).is_err());
    }
}
