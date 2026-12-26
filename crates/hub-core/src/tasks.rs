//! Tâches de l'équipe : un fichier Markdown par tâche dans `.hub/tasks`, lisible dans n'importe quel éditeur.
//! Un en-tête `clé: valeur` entre deux lignes `---`, puis le texte libre.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{Error, Result, date, vcs};

const FOLDER: &str = ".hub/tasks";
/// Bien au-delà d'une tâche.
const MAX_BYTES: u64 = 256 * 1024;
/// Un dossier rempli exprès ne doit pas bloquer le Hub.
const MAX: usize = 2000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Column {
    #[default]
    Todo,
    Doing,
    Done,
}

impl Column {
    pub const ALL: [Column; 3] = [Column::Todo, Column::Doing, Column::Done];

    fn key(self) -> &'static str {
        match self {
            Column::Todo => "todo",
            Column::Doing => "doing",
            Column::Done => "done",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Task {
    pub title: String,
    pub column: Column,
    pub owner: String,
    /// Voir `date`.
    pub due: Option<i64>,
    pub tags: Vec<String>,
    /// Document ou asset, depuis le dossier du projet.
    pub link: String,
    pub text: String,
}

/// Une tâche lue, ou le fichier qui n'a pas pu l'être.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Nom du fichier, sans extension.
    pub id: String,
    pub task: Result<Task>,
    raw: Vec<u8>,
    /// Pas encore envoyée : l'équipe ne la voit pas.
    pub unsent: bool,
}

fn folder(dir: &Path) -> Result<PathBuf> {
    // Un lien reçu avec le projet pourrait mener hors de lui.
    for part in [".hub", FOLDER] {
        if dir.join(part).symlink_metadata().is_ok_and(|m| !m.is_dir()) {
            return Err(Error::new("Le dossier des tâches n'est pas un vrai dossier. Git Medulla n'y touche pas.", dir.join(part).display()));
        }
    }
    Ok(dir.join(FOLDER))
}

/// Tâches du projet : échéances les plus proches d'abord, puis les plus anciennes. À lancer hors du fil de l'interface.
pub fn read(dir: &Path) -> Result<Vec<Entry>> {
    let folder = folder(dir)?;
    let files = match std::fs::read_dir(&folder) {
        Ok(files) => files,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(Error::new("Les tâches de ce projet sont illisibles.", format!("{} : {e}", folder.display()))),
    };
    // Sans réponse de Git, aucune tâche n'est dite envoyée. Sans dépôt, il n'y a rien à envoyer.
    let unsent = vcs::unsent_files(dir, FOLDER);
    let mut list = Vec::new();
    for file in files.flatten() {
        let path = file.path();
        if path.extension().is_none_or(|e| e != "md") {
            continue;
        }
        let id = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let raw = open(&path);
        let bytes = raw.clone().unwrap_or_default();
        let unsent = unsent.as_ref().map_or(true, |u| u.as_ref().is_some_and(|u| u.contains(Path::new(&file.file_name()))));
        list.push(Entry { task: raw.and_then(|b| parse(&b).map_err(|cause| unreadable(&path, cause))), raw: bytes, unsent, id });
        if list.len() == MAX {
            break;
        }
    }
    // Le nom commence par l'heure de création.
    list.sort_by_cached_key(|e| (e.task.as_ref().ok().and_then(|t| t.due).unwrap_or(i64::MAX), e.id.clone()));
    Ok(list)
}

fn unreadable(path: &Path, cause: impl std::fmt::Display) -> Error {
    Error::new("Cette tâche est illisible. Son fichier n'est pas modifié.", format!("{} : {cause}", path.display()))
}

fn open(path: &Path) -> Result<Vec<u8>> {
    let kind = path.symlink_metadata().map_err(|e| unreadable(path, e))?;
    if !kind.is_file() || kind.len() > MAX_BYTES {
        return Err(unreadable(path, "pas un fichier de tâche"));
    }
    std::fs::read(path).map_err(|e| unreadable(path, e))
}

/// Lignes de l'en-tête, et le texte qui suit.
fn split(text: &str) -> Option<(Vec<&str>, &str)> {
    let mut rest = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = Vec::new();
    let mut first = true;
    loop {
        let (line, next) = rest.split_once('\n').unwrap_or((rest, ""));
        let line = line.strip_suffix('\r').unwrap_or(line);
        let mark = line.trim_end() == "---";
        if first && !mark {
            return None;
        } else if mark && !first {
            return Some((lines, next));
        } else if !first {
            lines.push(line);
        }
        first = false;
        if next.is_empty() {
            return None;
        }
        rest = next;
    }
}

/// Clé et valeur d'une ligne de l'en-tête. `None` : commentaire, suite d'une liste…
fn field(line: &str) -> Option<(&str, String)> {
    let (key, value) = line.split_once(':')?;
    let known = !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    known.then(|| (key, unquoted(value.trim())))
}

fn parse(bytes: &[u8]) -> std::result::Result<Task, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    let (lines, body) = split(text).ok_or("en-tête absent ou incomplet")?;
    // Deux versions mélangées par un outil Git.
    if text.lines().any(|l| l.starts_with("<<<<<<< ") || l.starts_with(">>>>>>> ")) {
        return Err("deux versions mélangées".into());
    }
    let value = |key: &str| lines.iter().filter_map(|l| field(l)).find(|f| f.0 == key).map(|f| f.1).unwrap_or_default();
    let title = value("title");
    if title.trim().is_empty() {
        return Err("sans titre".into());
    }
    let column = value("column");
    Ok(Task {
        title,
        column: Column::ALL.into_iter().find(|c| c.key() == column).unwrap_or_default(),
        owner: value("owner"),
        due: date::parse(&value("due")),
        tags: tags(&value("tags")),
        link: value("link"),
        text: body.replace("\r\n", "\n").trim_matches('\n').to_owned(),
    })
}

/// Étiquettes séparées par des virgules, sans doublon.
pub fn tags(text: &str) -> Vec<String> {
    let text = text.trim();
    let text = text.strip_prefix('[').and_then(|t| t.strip_suffix(']')).unwrap_or(text);
    let mut list: Vec<String> = Vec::new();
    for tag in text.split(',').map(|t| unquoted(t.trim())).map(|t| t.trim_start_matches('#').replace(['[', ']', '"', '\''], "").trim().to_owned()) {
        if !tag.is_empty() && !list.contains(&tag) {
            list.push(tag);
        }
    }
    list
}

fn unquoted(value: &str) -> String {
    if let Some(v) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        let mut out = String::new();
        let mut chars = v.chars();
        while let Some(c) = chars.next() {
            out.push(if c == '\\' { chars.next().unwrap_or(c) } else { c });
        }
        return out;
    }
    value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')).map_or_else(|| value.to_owned(), |v| v.replace("''", "'"))
}

/// Valeur sur une ligne, entre guillemets si un lecteur de YAML la comprendrait autrement.
fn quoted(value: &str) -> String {
    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let plain = value.starts_with(|c: char| c.is_alphabetic()) && !value.contains(": ") && !value.contains(" #") && !value.ends_with(':');
    let word = ["true", "false", "yes", "no", "null", "on", "off"].contains(&value.to_lowercase().as_str());
    if value.is_empty() || (plain && !word) { value } else { format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\"")) }
}

/// Contenu du fichier. Les lignes que le Hub ne connaît pas, et les champs qui n'ont pas changé, restent tels quels.
fn write(old: Option<(&[u8], &Task)>, task: &Task) -> String {
    let text = old.and_then(|(raw, _)| std::str::from_utf8(raw).ok()).unwrap_or_default();
    let mut lines: Vec<String> = split(text).map(|(l, _)| l.into_iter().map(str::to_owned).collect()).unwrap_or_default();
    let values = |t: &Task| {
        let list = if t.tags.is_empty() { String::new() } else { format!("[{}]", t.tags.iter().map(|t| quoted(t)).collect::<Vec<_>>().join(", ")) };
        [
            ("title", quoted(&t.title)),
            ("column", t.column.key().to_owned()),
            ("owner", quoted(&t.owner)),
            ("due", t.due.map(date::text).unwrap_or_default()),
            ("tags", list),
            ("link", quoted(&t.link)),
        ]
    };
    let before = old.map(|(_, t)| values(t));
    for (i, (key, value)) in values(task).into_iter().enumerate() {
        if before.as_ref().is_some_and(|b| b[i].1 == value) {
            continue;
        }
        let at = lines.iter().position(|l| field(l).is_some_and(|f| f.0 == key));
        // Une valeur sur plusieurs lignes part avec elles.
        if let Some(at) = at {
            let more = lines[at + 1..].iter().take_while(|l| l.starts_with([' ', '\t']) || l.starts_with("- ")).count();
            lines.drain(at..=at + more);
        }
        if !value.is_empty() {
            lines.insert(at.unwrap_or(lines.len()), format!("{key}: {value}"));
        }
    }
    let mut out = format!("---\n{}\n---\n", lines.join("\n"));
    let body = task.text.trim_matches('\n');
    if !body.is_empty() {
        out += &format!("\n{body}\n");
    }
    out
}

/// Écrit une tâche neuve, ou `old` modifiée. Une tâche illisible, ou changée entre-temps, n'est jamais écrasée.
pub fn save(dir: &Path, old: Option<&Entry>, task: &Task) -> Result<()> {
    if task.title.trim().is_empty() {
        return Err(Error::new("Donne un titre à la tâche.", "titre vide"));
    }
    let folder = folder(dir)?;
    let fail = |path: &Path, e: std::io::Error| Error::new("La tâche n'a pas pu être écrite. Vérifie les droits et la place sur le disque.", format!("{} : {e}", path.display()));
    let Some(old) = old else {
        std::fs::create_dir_all(&folder).map_err(|e| fail(&folder, e))?;
        // Deux machines ne tirent pas le même nom ; le programme et l'heure n'y suffisent pas toujours.
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let path = (0..).map(|n| folder.join(format!("{now:x}-{:x}.md", std::process::id() + n))).find(|p| !p.exists()).unwrap_or_default();
        return crate::paths::write_atomic(&path, write(None, task).as_bytes()).map_err(|e| fail(&path, e));
    };
    let before = old.task.clone()?;
    let path = unchanged(&folder, old)?;
    crate::paths::write_atomic(&path, write(Some((&old.raw, &before)), task).as_bytes()).map_err(|e| fail(&path, e))
}

/// Supprime une tâche, après copie dans les copies de secours.
pub fn delete(dir: &Path, old: &Entry, backups: &Path) -> Result<()> {
    let folder = folder(dir)?;
    let path = unchanged(&folder, old)?;
    let project = dir.file_name().unwrap_or_default().to_string_lossy();
    let name = PathBuf::from(FOLDER).join(path.file_name().unwrap_or_default());
    let fail = |e: std::io::Error| Error::new("La tâche n'a pas pu être supprimée.", format!("{} : {e}", path.display()));
    vcs::keep_copy(backups, &project, dir, &[name]).map_err(fail)?;
    std::fs::remove_file(&path).map_err(fail)
}

/// Chemin d'une tâche, si son fichier est toujours celui qui a été lu.
fn unchanged(folder: &Path, old: &Entry) -> Result<PathBuf> {
    let path = folder.join(format!("{}.md", old.id));
    if std::fs::read(&path).ok().as_ref() != Some(&old.raw) {
        return Err(Error::new("Cette tâche a changé entre-temps. Relis-la, puis recommence.", path.display()));
    }
    Ok(path)
}

/// Adresse de `file` dans une tâche. `None` : hors du projet.
pub fn link_to(dir: &Path, file: &Path) -> Option<String> {
    let parts = file.strip_prefix(dir).ok()?.components().map(|c| c.as_os_str().to_str()).collect::<Option<Vec<_>>>()?;
    (!parts.is_empty() && !parts.contains(&"..")).then(|| parts.join("/"))
}

/// Fichier du projet lié à une tâche. Une tâche vient d'une autre personne : rien hors du projet.
pub fn linked(dir: &Path, link: &str) -> Option<PathBuf> {
    let plain = !link.is_empty() && !link.contains(['\\', ':', '\0']) && link.split('/').all(|p| !p.is_empty() && p != "." && p != "..");
    // Par morceaux : sous Windows, un chemin aux barres mélangées trompe l'explorateur de fichiers.
    let file = dir.join(link.split('/').collect::<PathBuf>());
    let through = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.is_symlink());
    (plain && !file.ancestors().take_while(|p| *p != dir).any(through)).then_some(file)
}

/// Tâches liées à un document : `old` est devenu `new`. Les autres ne sont pas touchées.
pub fn relink(dir: &Path, old: &Path, new: &Path) -> Result<()> {
    let (Some(old), Some(new)) = (link_to(dir, old), link_to(dir, new)) else { return Ok(()) };
    for e in read(dir)? {
        if let Ok(task) = &e.task
            && task.link == old
        {
            save(dir, Some(&e), &Task { link: new.clone(), ..task.clone() })?;
        }
    }
    Ok(())
}

/// Nombre de tâches liées à `file`.
pub fn count_linked(dir: &Path, file: &Path) -> usize {
    let Some(link) = link_to(dir, file) else { return 0 };
    read(dir).map_or(0, |l| l.iter().filter(|e| e.task.as_ref().is_ok_and(|t| t.link == link)).count())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(title: &str) -> Task {
        Task {
            title: title.into(),
            owner: "Zoé".into(),
            due: date::parse("2026-12-31"),
            tags: vec!["niveau".into(), "son".into()],
            text: "Voir **le quai**".into(),
            ..Task::default()
        }
    }

    fn put(dir: &Path, name: &str, text: &str) {
        std::fs::create_dir_all(dir.join(FOLDER)).unwrap();
        std::fs::write(dir.join(FOLDER).join(name), text).unwrap();
    }

    fn file(dir: &Path, e: &Entry) -> String {
        std::fs::read_to_string(dir.join(FOLDER).join(format!("{}.md", e.id))).unwrap()
    }

    #[test]
    fn ajouter_deplacer_supprimer() {
        let tmp = tempfile::tempdir().unwrap();
        let (dir, backups) = (tmp.path().join("Forêt"), tmp.path().join("secours"));
        std::fs::create_dir(&dir).unwrap();
        assert!(read(&dir).unwrap().is_empty() && !dir.join(".hub").exists());
        save(&dir, None, &Task { due: None, ..task("Sans date") }).unwrap();
        save(&dir, None, &task("Réparer : le \"port\" #2")).unwrap();
        assert!(save(&dir, None, &task(" ")).is_err());
        let list = read(&dir).unwrap();
        assert_eq!((list.len(), list[0].task.as_ref().unwrap(), list[0].unsent), (2, &task("Réparer : le \"port\" #2"), false));
        assert_eq!(file(&dir, &list[0]), "---\ntitle: \"Réparer : le \\\"port\\\" #2\"\ncolumn: todo\nowner: Zoé\ndue: 2026-12-31\ntags: [niveau, son]\n---\n\nVoir **le quai**\n");
        save(&dir, Some(&list[0]), &Task { column: Column::Doing, ..task("Réparer") }).unwrap();
        // L'ancienne lecture ne peut plus rien écraser.
        assert!(save(&dir, Some(&list[0]), &task("encore")).is_err() && delete(&dir, &list[0], &backups).is_err());
        let now = read(&dir).unwrap();
        assert_eq!(now[0].task.as_ref().unwrap().column, Column::Doing);
        delete(&dir, &now[0], &backups).unwrap();
        assert!(read(&dir).unwrap().len() == 1 && backups.join("Forêt").exists());
    }

    #[test]
    fn champs_inconnus_gardes() {
        let tmp = tempfile::tempdir().unwrap();
        let text = "---\r\n# à la main\r\ntitle: 'L''échelle'\r\ncolumn: relecture\r\nestimate: 3\r\ntags:\r\n  - a\r\nblocked_by:\r\n  - x\r\n---\r\nTexte\r\n";
        put(tmp.path(), "a.md", text);
        let e = &read(tmp.path()).unwrap()[0];
        let t = e.task.clone().unwrap();
        assert_eq!((t.title.as_str(), t.column, t.text.as_str()), ("L'échelle", Column::Todo, "Texte"));
        save(tmp.path(), Some(e), &Task { owner: "Léo".into(), ..t.clone() }).unwrap();
        let e = &read(tmp.path()).unwrap()[0];
        // Seul le responsable a changé.
        assert_eq!(file(tmp.path(), e), "---\n# à la main\ntitle: 'L''échelle'\ncolumn: relecture\nestimate: 3\ntags:\n  - a\nblocked_by:\n  - x\nowner: Léo\n---\n\nTexte\n");
        save(tmp.path(), Some(e), &Task { tags: vec!["b".into()], column: Column::Done, ..t }).unwrap();
        let now = file(tmp.path(), e);
        assert!(now.contains("column: done\nestimate: 3\ntags: [b]\nblocked_by:\n  - x") && !now.contains("owner"), "{now}");
    }

    #[test]
    fn fichier_abime_jamais_ecrase() {
        let tmp = tempfile::tempdir().unwrap();
        let bad = ["", "sans en-tête", "---\ntitle: x", "---\nowner: Zoé\n---\n", "---\ntitle: x\n<<<<<<< HEAD\ncolumn: done\n>>>>>>> x\n---\n"];
        for (i, text) in bad.iter().enumerate() {
            put(tmp.path(), &format!("{i}.md"), text);
        }
        put(tmp.path(), "bon.md", "---\ntitle: bon\n---");
        let list = read(tmp.path()).unwrap();
        assert_eq!(list.iter().filter(|e| e.task.is_ok()).count(), 1);
        for e in list.iter().filter(|e| e.task.is_err()) {
            assert!(save(tmp.path(), Some(e), &task("x")).is_err());
            assert_eq!(file(tmp.path(), e), bad[e.id.parse::<usize>().unwrap()]);
        }
    }

    #[test]
    fn deux_personnes_deux_taches() {
        let tmp = tempfile::tempdir().unwrap();
        save(tmp.path(), None, &task("a")).unwrap();
        save(tmp.path(), None, &task("b")).unwrap();
        let (mine, theirs) = (read(tmp.path()).unwrap(), read(tmp.path()).unwrap());
        save(tmp.path(), Some(&mine[0]), &task("a2")).unwrap();
        save(tmp.path(), Some(&theirs[1]), &task("b2")).unwrap();
        let titles: Vec<_> = read(tmp.path()).unwrap().into_iter().map(|e| e.task.unwrap().title).collect();
        assert_eq!(titles, ["a2", "b2"]);
    }

    #[test]
    fn lien_du_projet_seulement() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let (old, new) = (dir.join("Docs/Été.md"), dir.join("Docs/Hiver.md"));
        assert_eq!(linked(dir, &link_to(dir, &old).unwrap()), Some(old.clone()));
        for out in ["", "../x", "/etc/passwd", "a/../../x", "C:/x", "\\\\serveur\\x", "a//b"] {
            assert_eq!(linked(dir, out), None, "{out}");
        }
        save(dir, None, &Task { link: "Docs/Été.md".into(), ..task("a") }).unwrap();
        assert_eq!(count_linked(dir, &old), 1);
        relink(dir, &old, &new).unwrap();
        assert_eq!((count_linked(dir, &old), count_linked(dir, &new)), (0, 1));
    }

    #[cfg(unix)]
    #[test]
    fn lien_vers_l_exterieur_refuse() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("ailleurs/tasks")).unwrap();
        std::fs::create_dir(tmp.path().join("jeu")).unwrap();
        std::os::unix::fs::symlink("../ailleurs", tmp.path().join("jeu/.hub")).unwrap();
        assert!(read(&tmp.path().join("jeu")).is_err() && save(&tmp.path().join("jeu"), None, &task("x")).is_err());
    }
}
