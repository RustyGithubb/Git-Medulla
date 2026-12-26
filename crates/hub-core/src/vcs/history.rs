//! Historique complet d'un projet, d'ici et du serveur, et le contenu de chaque version. Lecture seule, sans réseau.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, SystemTime};

use super::git::{self, Git};
use super::receive::{self, Change};
use super::{Place, Version};
use crate::{Error, Result};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub version: Version,
    /// Versions dont elle part ; plusieurs si elle en réunit.
    pub parents: Vec<String>,
    pub names: Vec<Name>,
}

/// Copie de travail, ou serveur, arrêtés sur une version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    pub text: String,
    pub server: bool,
    /// La copie de travail ouverte.
    pub current: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    /// Les plus récentes devant ; jamais une version avant celles qui en partent.
    pub entries: Vec<Entry>,
    /// Il y en a d'autres, plus anciennes.
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    /// En entier.
    pub message: String,
    /// Par rapport à la version d'avant ; à la première des deux pour une réunion.
    pub changes: Vec<Change>,
    /// La version d'avant n'a pas été téléchargée : `changes` est vide, faute de comparaison.
    pub alone: bool,
}

/// Les `max` dernières versions. À lancer hors du fil de l'interface.
pub fn history(dir: &Path, max: usize) -> Result<History> {
    let git = Git::new(dir)?;
    let head = receive::version(&git, "HEAD")?;
    let server = git::server(&git)?;
    let tips: Vec<&str> = head.iter().chain(&server).map(String::as_str).collect();
    if tips.is_empty() {
        return Ok(History::default());
    }
    let only = |range: &[String]| -> Result<HashSet<String>> {
        let limit = format!("--max-count={}", max + 1);
        let mut args = vec!["rev-list", "--date-order", &limit];
        args.extend(range.iter().map(String::as_str));
        Ok(String::from_utf8_lossy(&git.run(&args)?).lines().map(str::to_owned).collect())
    };
    // Même règle que dans l'aperçu : ce qu'aucune copie du serveur n'avait. Sans serveur, rien n'est à envoyer.
    let mine = match git::remote(&git)?.filter(|_| head.is_some()) {
        Some(name) => {
            let detached = git::line(&git, &["symbolic-ref", "--quiet", "HEAD"])?.is_none();
            only(&git::unknown(&name, detached))?
        }
        None => HashSet::new(),
    };
    let theirs = match &server {
        Some(server) => only(&git::news(server, head.is_some()))?,
        None => HashSet::new(),
    };
    let mut names = names(&git, server.as_deref())?;

    let limit = format!("--max-count={}", max + 1);
    // Vérifier une signature lancerait un programme que le dépôt peut choisir.
    let mut args = vec!["log", "-z", "--date-order", "--no-show-signature", "--encoding=UTF-8", "--format=tformat:%H%x00%P%x00%an%x00%ae%x00%at%x00%s", &limit];
    args.extend(tips);
    args.push("--");
    let out = git.run(&args)?;
    let fields: Vec<String> = out.split(|b| *b == 0).map(|f| String::from_utf8_lossy(f).into_owned()).collect();
    let mut entries: Vec<Entry> = fields
        .as_chunks::<6>()
        .0
        .iter()
        .map(|[id, parents, author, email, date, message]| {
            let place = if theirs.contains(id) {
                Place::Server
            } else if mine.contains(id) {
                Place::Local
            } else {
                Place::Both
            };
            // Une date d'avant 1970 est ramenée à 1970.
            let date = SystemTime::UNIX_EPOCH + Duration::from_secs(date.parse::<i64>().map_or(0, |s| s.max(0) as u64));
            Entry {
                version: Version { id: id.clone(), author: author.clone(), email: email.clone(), message: message.clone(), date, place },
                parents: parents.split_whitespace().map(str::to_owned).collect(),
                names: names.remove(id).unwrap_or_default(),
            }
        })
        .collect();
    let more = entries.len() > max;
    entries.truncate(max);
    Ok(History { entries, more })
}

/// Copies de travail d'ici, et position du serveur, par version.
fn names(git: &Git, server: Option<&str>) -> Result<HashMap<String, Vec<Name>>> {
    let mut all: HashMap<String, Vec<Name>> = HashMap::new();
    let out = git.run(&["for-each-ref", "--format=%(objectname) %(HEAD)%(refname:lstrip=2)", "refs/heads"])?;
    for line in String::from_utf8_lossy(&out).lines() {
        let Some((id, rest)) = line.split_once(' ') else { continue };
        let (current, text) = (rest.starts_with('*'), rest.get(1..).unwrap_or_default());
        all.entry(id.to_owned()).or_default().push(Name { text: text.to_owned(), server: false, current });
    }
    for list in all.values_mut() {
        list.sort_by_key(|n| !n.current);
    }
    if let (Some(id), Some(name)) = (server, git::remote(git)?) {
        all.entry(id.to_owned()).or_default().push(Name { text: name, server: true, current: false });
    }
    Ok(all)
}

/// Message entier et fichiers de la version `id`. À lancer hors du fil de l'interface.
pub fn content(dir: &Path, id: &str) -> Result<Content> {
    let unreadable = |detail: String| Error::new("Cette version n'a pas pu être lue.", detail);
    if id.len() < 40 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(unreadable(format!("identifiant inattendu : {id}")));
    }
    // Depuis la racine : chemins et tailles portent alors sur le dépôt entier.
    let root = git::root(&Git::new(dir)?)?;
    let git = Git::new(&root)?;
    let message = git.run(&["log", "--max-count=1", "--no-show-signature", "--encoding=UTF-8", "--format=%B", id, "--"])?;
    let message = String::from_utf8_lossy(&message).trim().to_owned();
    let cut = std::fs::read_to_string(git::git_path(&git, "shallow")?).unwrap_or_default();
    if cut.lines().any(|l| l == id) {
        return Ok(Content { message, changes: Vec::new(), alone: true });
    }
    let before = match receive::version(&git, &format!("{id}^1"))? {
        Some(parent) => parent,
        // Première version : comparée à un contenu vide, que Git connaît sans qu'il soit enregistré.
        None => String::from_utf8_lossy(&git.run(&["hash-object", "-t", "tree", "--stdin"])?).trim().to_owned(),
    };
    let changes = receive::changes(&git, &before, id).map_err(|f| unreadable(f.error.detail))?;
    Ok(Content { message, changes, alone: false })
}

#[cfg(test)]
mod tests {
    use super::super::ChangeKind;
    use super::super::operation::tests::git;
    use super::super::receive::tests::{send, trio, write};
    use super::*;

    #[test]
    fn versions_des_deux_cotes_puis_reunies() {
        let t = trio();
        write(&t.other, "ailleurs.txt", "a");
        send(&t.other, "ailleurs");
        write(&t.mine, "ici.txt", "i");
        git(&t.mine, &["add", "."]);
        git(&t.mine, &["commit", "-qm", "ici\n\nEn détail."]);
        git(&t.mine, &["fetch", "-q"]);
        let h = history(&t.mine, 50).unwrap();
        let find = |h: &History, m: &str| h.entries.iter().find(|e| e.version.message == m).unwrap().clone();
        let (here, there, first) = (find(&h, "ici"), find(&h, "ailleurs"), find(&h, "début"));
        assert_eq!((h.entries.len(), h.more), (3, false));
        assert_eq!((here.version.place, there.version.place, first.version.place), (Place::Local, Place::Server, Place::Both));
        assert_eq!((&here.parents, &there.parents, first.parents.len()), (&vec![first.version.id.clone()], &vec![first.version.id.clone()], 0));
        assert!(here.names[0].current && !here.names[0].server && there.names[0].server);
        assert_eq!(content(&t.mine, &here.version.id).unwrap().message, "ici\n\nEn détail.");

        git(&t.mine, &["merge", "-q", "-m", "réunion", "origin/main"]);
        let h = history(&t.mine, 50).unwrap();
        let merge = find(&h, "réunion");
        assert_eq!(merge.parents, [here.version.id, there.version.id]);
        let c = content(&t.mine, &merge.version.id).unwrap();
        assert_eq!(c.changes.iter().map(|c| c.path.to_str().unwrap()).collect::<Vec<_>>(), ["ailleurs.txt"]);
        // Coupé : dit qu'il en reste.
        let h = history(&t.mine, 2).unwrap();
        assert!(h.entries.len() == 2 && h.more);
    }

    #[test]
    fn copie_jamais_envoyee_puis_connue_ailleurs() {
        let t = trio();
        git(&t.mine, &["checkout", "-qb", "essai"]);
        write(&t.mine, "ici.txt", "i");
        git(&t.mine, &["add", "."]);
        git(&t.mine, &["commit", "-qm", "ici"]);
        let places = || history(&t.mine, 50).unwrap().entries.iter().map(|e| e.version.place).collect::<Vec<_>>();
        assert_eq!(places(), [Place::Local, Place::Both]);
        git(&t.mine, &["checkout", "-q", "--detach"]);
        assert_eq!(places(), [Place::Local, Place::Both]);
        git(&t.mine, &["push", "-q", "origin", "HEAD:refs/heads/ailleurs"]);
        assert_eq!(places(), [Place::Both, Place::Both]);
    }

    #[test]
    fn sous_dossier_et_copie_incomplete() {
        let t = trio();
        write(&t.mine, "Sous/notes.txt", "plus long");
        write(&t.mine, "notes.txt", "un\ndeux\ntrois et plus\n");
        send(&t.mine, "deux");
        let id = git(&t.mine, &["rev-parse", "HEAD"]);
        let c = content(&t.mine.join("Sous"), &id).unwrap();
        assert_eq!(c.changes.iter().map(|c| (c.path.to_str().unwrap(), c.size)).collect::<Vec<_>>(), [("Sous/notes.txt", Some(9)), ("notes.txt", Some(22))]);

        let from = super::super::operation::tests::address(&t.tmp.path().join("serveur"));
        git(t.tmp.path(), &["clone", "-q", "--depth=1", "--branch=main", &from, "court"]);
        let c = content(&t.tmp.path().join("court"), &id).unwrap();
        assert!(c.alone && c.changes.is_empty() && c.message == "deux");
    }

    #[test]
    fn premiere_version_et_identifiant_refuse() {
        let t = trio();
        let id = git(&t.mine, &["rev-parse", "HEAD"]);
        let c = content(&t.mine, &id).unwrap();
        assert!(c.changes.len() == 6 && c.changes.iter().all(|c| c.kind == ChangeKind::Added && c.size.is_some()), "{c:?}");
        assert!(content(&t.mine, "--output=x").is_err() && content(&t.mine, "HEAD").is_err());
    }
}
