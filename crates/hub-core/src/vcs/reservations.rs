//! Réservations : des verrous Git LFS, gardés par le serveur. Une réservation faite dans un autre outil se voit ici.
//! Les assets du mode équipe restent en lecture seule tant qu'ils ne sont pas réservés par ce compte.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::Deserialize;

use super::clone::{secure_lfs, secure_lfs_here};
use super::git::{self, Git, to_path};
use super::operation::{Access, Context, Failure, Kind, Operation, Token};
use super::{backup, receive, server};
use crate::Error;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reservation {
    pub id: String,
    /// Depuis la racine du dépôt.
    pub path: PathBuf,
    /// Compte, tel que le serveur le nomme. Vide s'il ne le dit pas.
    pub owner: String,
    pub since: Option<SystemTime>,
    pub mine: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reservations {
    /// Triées par chemin.
    pub list: Vec<Reservation>,
    /// Date de cette liste.
    pub known: SystemTime,
    /// Serveur injoignable : la liste est la dernière connue.
    pub offline: Option<Failure>,
    /// Assets du mode équipe : les seuls à se réserver. Triés.
    pub assets: Vec<PathBuf>,
}

/// Dernière liste reçue, dans le dossier de Git.
const SAVED: &str = "uehub-reservations";

/// Demande la liste au serveur. Hors ligne : la dernière connue, avec sa date.
pub fn reservations(dir: &Path, token: Token, notify: impl Fn() + Send + 'static) -> Result<Operation<Reservations>, Failure> {
    let project = dir.to_path_buf();
    Operation::start(dir, notify, move |context| list(context, &project, token))
}

/// Dernière liste connue, sans contacter le serveur. `known` : sa date, ou 1970 si elle n'a jamais été lue.
pub fn known(dir: &Path) -> crate::Result<Reservations> {
    let read_all = || -> Result<Reservations, Failure> {
        let git = Git::new(dir)?;
        let root = receive::root(&git)?;
        let file = git::git_path(&git, SAVED)?;
        let known = file.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        let list = std::fs::read(&file).ok().and_then(|b| read(&b).ok()).unwrap_or_default();
        Ok(Reservations { list, known, offline: None, assets: assets(&root)? })
    };
    read_all().map_err(|f| f.error)
}

/// Réserve des assets, donnés depuis la racine du dépôt. Tout est vérifié avant la première réservation.
pub fn reserve(dir: &Path, files: Vec<PathBuf>, token: Token, notify: impl Fn() + Send + 'static) -> Result<Operation<Reservations>, Failure> {
    let project = dir.to_path_buf();
    Operation::start(dir, notify, move |context| take(context, &project, &files, token))
}

/// Libère des réservations, telles que montrées. `force` : aussi celles des autres, après confirmation.
pub fn release(dir: &Path, ids: Vec<String>, force: bool, token: Token, notify: impl Fn() + Send + 'static) -> Result<Operation<Reservations>, Failure> {
    let project = dir.to_path_buf();
    Operation::start(dir, notify, move |context| free(context, &project, &ids, force, token))
}

fn refuse(kind: Kind, message: impl Into<String>, detail: impl std::fmt::Display) -> Failure {
    Failure { kind, error: Error::new(message, detail) }
}

/// Serveur de la copie de travail, connexion faite si besoin.
fn connect(context: &mut Context, git: &Git, token: Token) -> Result<String, Failure> {
    let Some(remote) = git::remote(git)? else {
        return Err(refuse(Kind::Other, "Ce projet n'a pas encore de serveur. Ajoute son adresse dans « Vérifier la configuration ».", "aucun serveur"));
    };
    if receive::version(git, "HEAD")?.is_some() {
        secure_lfs(git, "HEAD")?;
    } else {
        secure_lfs_here(git)?;
    }
    let address = git.run(&["remote", "get-url", "--", &remote])?;
    context.sign_in(String::from_utf8_lossy(&address).trim(), token)?;
    Ok(remote)
}

fn list(context: &mut Context, dir: &Path, token: Token) -> Result<Reservations, Failure> {
    let git = Git::new(dir)?;
    let root = receive::root(&git)?;
    let assets = assets(&root)?;
    // Pris avant la demande : sinon une réservation faite entre-temps par un autre Hub serait défaite ici.
    // S'il est tenu ailleurs, la liste est montrée, et les droits des fichiers revus la prochaine fois.
    let held = receive::lock(context, &git).is_ok();
    // Projet en solo, sans réservation connue : le serveur n'a rien à dire, et peut ne pas les gérer.
    let empty = |b: Vec<u8>| read(&b).is_ok_and(|l| l.is_empty());
    if assets.is_empty() && std::fs::read(git::git_path(&git, SAVED)?).ok().is_none_or(empty) {
        if held {
            protect(context, &root, &assets, &[])?;
        }
        return Ok(Reservations { list: Vec::new(), known: SystemTime::now(), offline: None, assets });
    }
    let asked = connect(context, &git, token).and_then(|remote| ask(context, &git, &root, &remote));
    match asked {
        Ok(list) => {
            if held {
                protect(context, &root, &assets, &list)?;
            }
            Ok(Reservations { list, known: SystemTime::now(), offline: None, assets })
        }
        Err(f) if f.kind == Kind::Offline => {
            let file = git::git_path(&git, SAVED)?;
            let known = file.metadata().and_then(|m| m.modified());
            match (std::fs::read(&file).ok().and_then(|b| read(&b).ok()), known) {
                (Some(list), Ok(known)) => Ok(Reservations { list, known, offline: Some(f), assets }),
                _ => Err(f),
            }
        }
        Err(f) => Err(f),
    }
}

/// Liste donnée par le serveur à l'instant, jamais une ancienne.
fn ask(context: &Context, git: &Git, root: &Path, remote: &str) -> Result<Vec<Reservation>, Failure> {
    let remote = format!("--remote={remote}");
    // Avec `--json`, Git LFS répond « aucune réservation » quand le serveur est en panne. Sans, il signale l'échec,
    // et garde la réponse, relue ensuite dans un format sûr.
    let shown = context.git(root, Access::Server, &["lfs", "locks", "--verify", &remote]).map_err(explain)?;
    let kept = context.git(root, Access::Server, &["lfs", "locks", "--verify", "--cached", "--json", &remote])?;
    let list = read(&kept).map_err(|e| Failure::new(Kind::Other, format!("git lfs locks : {e}")))?;
    let lines = shown.split(|b| *b == b'\n').filter(|l| !l.trim_ascii().is_empty()).count();
    if lines != list.len() {
        return Err(Failure::new(Kind::Other, format!("git lfs locks : {lines} réservations annoncées, {} gardées", list.len())));
    }
    // Sans gravité si elle ne peut pas être gardée : elle ne sert que hors ligne.
    let _ = crate::paths::write_atomic(&git::git_path(git, SAVED)?, &kept);
    Ok(list)
}

#[derive(Deserialize)]
struct Answer {
    ours: Vec<Lock>,
    theirs: Vec<Lock>,
}

#[derive(Deserialize)]
struct Lock {
    id: String,
    path: String,
    owner: Option<Owner>,
    locked_at: Option<String>,
}

#[derive(Deserialize)]
struct Owner {
    name: String,
}

fn read(bytes: &[u8]) -> serde_json::Result<Vec<Reservation>> {
    let answer: Answer = serde_json::from_slice(bytes)?;
    let one = |l: Lock, mine| Reservation {
        since: l.locked_at.as_deref().and_then(date),
        path: to_path(l.path.as_bytes()).unwrap_or_else(|| l.path.into()),
        id: l.id,
        owner: l.owner.map(|o| o.name).unwrap_or_default(),
        mine,
    };
    let mut list: Vec<Reservation> = answer.ours.into_iter().map(|l| one(l, true)).collect();
    list.extend(answer.theirs.into_iter().map(|l| one(l, false)));
    list.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(list)
}

/// « 2026-12-24T18:02:05Z », ou « …05.123+01:00 » selon les serveurs.
fn date(text: &str) -> Option<SystemTime> {
    let (day, time) = text.split_once('T')?;
    let (time, shift) = match time.strip_suffix('Z') {
        Some(time) => (time, 0),
        None => {
            let at = time.rfind(['+', '-'])?;
            let (h, m) = time[at + 1..].split_once(':')?;
            let seconds = (h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?) * 60;
            (&time[..at], if time[at..].starts_with('-') { -seconds } else { seconds })
        }
    };
    let time = time.split('.').next()?;
    let local = crate::github::date(&format!("{day}T{time}Z"))?;
    let gap = Duration::from_secs(shift.unsigned_abs());
    if shift < 0 { local.checked_add(gap) } else { local.checked_sub(gap) }
}

/// Assets suivis que le mode équipe permet de réserver.
fn assets(root: &Path) -> Result<Vec<PathBuf>, Failure> {
    tracked(root, ":(top,attr:lockable)")
}

fn tracked(root: &Path, which: &str) -> Result<Vec<PathBuf>, Failure> {
    let out = Git::new(root)?.run(&["ls-files", "-z", "--", which])?;
    let mut list: Vec<PathBuf> = out.split(|b| *b == 0).filter(|p| !p.is_empty()).filter_map(to_path).collect();
    // Avec un conflit, un fichier est listé plusieurs fois.
    list.sort();
    list.dedup();
    Ok(list)
}

/// Lecture seule pour ce qui n'est pas réservé ici ; modifiable pour le reste. Un fichier déjà modifié n'est pas touché.
fn protect(context: &Context, root: &Path, assets: &[PathBuf], list: &[Reservation]) -> Result<(), Failure> {
    // Depuis la racine : le projet peut n'être qu'un de ses dossiers.
    let git = &Git::new(root)?;
    if receive::interrupted(git)? {
        return Ok(());
    }
    let mut touched = false;
    // Plus en mode équipe, ou plus sur cette branche : rien ne doit rester bloqué.
    for path in tracked(root, ":(top,attr:filter=lfs)")?.iter().filter(|p| assets.binary_search(p).is_err()) {
        let file = root.join(path);
        if let Ok(there) = file.symlink_metadata()
            && there.is_file()
            && is_read_only(&there)
            && backup::link_above(root, path).is_none()
        {
            touched |= set_read_only(&file, &there, false).is_ok();
        }
    }
    let mine: HashSet<&Path> = list.iter().filter(|r| r.mine).map(|r| r.path.as_path()).collect();
    let mut changed = None;
    for path in assets {
        let file = root.join(path);
        let Ok(there) = file.symlink_metadata() else { continue };
        let locked = !mine.contains(path.as_path());
        if !there.is_file() || is_read_only(&there) == locked || backup::link_above(root, path).is_some() {
            continue;
        }
        if locked {
            // Lu seulement s'il y a quelque chose à protéger : c'est le plus long.
            if changed.is_none() {
                changed = Some(git::changed_files(git)?.into_iter().collect::<HashSet<_>>());
            }
            if changed.as_ref().is_some_and(|c| c.contains(path)) {
                continue;
            }
        }
        // Un fichier dont les droits ne changent pas reste utilisable : pas une raison d'échouer.
        touched |= set_read_only(&file, &there, locked).is_ok();
    }
    if touched {
        // Pour Git, des droits changés sont un fichier à relire : une fois ici, au lieu de chaque fois que l'état est lu.
        let _ = context.git(root, Access::Write, &["update-index", "-q", "--refresh"]);
    }
    Ok(())
}

#[cfg(unix)]
fn is_read_only(file: &std::fs::Metadata) -> bool {
    std::os::unix::fs::PermissionsExt::mode(&file.permissions()) & 0o200 == 0
}

#[cfg(unix)]
fn set_read_only(path: &Path, file: &std::fs::Metadata, on: bool) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = file.permissions().mode();
    // Rendu modifiable pour son propriétaire seulement.
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(if on { mode & !0o222 } else { mode | 0o200 }))
}

#[cfg(not(unix))]
fn is_read_only(file: &std::fs::Metadata) -> bool {
    file.permissions().readonly()
}

#[cfg(not(unix))]
#[allow(clippy::permissions_set_readonly_false)]
fn set_read_only(path: &Path, file: &std::fs::Metadata, on: bool) -> std::io::Result<()> {
    let mut rights = file.permissions();
    rights.set_readonly(on);
    std::fs::set_permissions(path, rights)
}

fn someone(r: &Reservation) -> &str {
    if r.owner.is_empty() { "quelqu'un d'autre" } else { &r.owner }
}

/// Récupération arrêtée au milieu : une partie du travail n'est que dans les copies de secours.
fn refuse_interrupted(git: &Git) -> Result<(), Failure> {
    if receive::interrupted(git)? {
        return Err(refuse(Kind::Other, "Une récupération s'est arrêtée au milieu. Clique d'abord sur Récupérer.", "repère de reprise présent"));
    }
    Ok(())
}

fn take(context: &mut Context, dir: &Path, files: &[PathBuf], token: Token) -> Result<Reservations, Failure> {
    let git = Git::new(dir)?;
    let root = receive::root(&git)?;
    receive::lock(context, &git)?;
    refuse_interrupted(&git)?;
    let assets = assets(&root)?;
    if let Some(f) = files.iter().find(|f| assets.binary_search(f).is_err()) {
        return Err(refuse(
            Kind::Other,
            format!("« {} » ne se réserve pas : seuls les assets déjà envoyés d'un projet en mode équipe se réservent.", f.display()),
            "pas « lockable »",
        ));
    }
    // Réserver une version périmée ferait perdre le travail de quelqu'un : le serveur est toujours consulté avant.
    server::fetch(context, dir, token)?;
    let remote = connect(context, &git, Box::new(|_| Ok(None)))?;
    let old = outdated(&Git::new(&root)?, &remote)?;
    if let Some(f) = files.iter().find(|f| old.contains(*f)) {
        let message = format!("« {} » a changé sur le serveur. Récupère d'abord, puis réserve-le.", f.display());
        return Err(refuse(Kind::Outdated, message, "version d'ici périmée"));
    }
    let list = ask(context, &git, &root, &remote)?;
    let taken = |list: &[Reservation], f: &Path| {
        let r = list.iter().find(|r| !r.mine && r.path == f)?;
        Some(refuse(Kind::Taken, format!("« {} » est déjà réservé par {}.", f.display(), someone(r)), &r.id))
    };
    if let Some(f) = files.iter().find_map(|f| taken(&list, f)) {
        return Err(f);
    }
    let server = format!("--remote={remote}");
    let mut done = 0;
    for f in files.iter().filter(|f| !list.iter().any(|r| r.path == **f)) {
        let path = String::from_utf8(git::from_path(f)).map_err(|_| Failure::new(Kind::Other, "nom de fichier illisible"))?;
        if let Err(failed) = context.git(&root, Access::Server, &["lfs", "lock", &server, "--", &path]) {
            if failed.kind == Kind::Cancelled {
                return Err(failed);
            }
            // Prise entre-temps par quelqu'un : la nouvelle liste dit par qui. Ou prise ici, mais la réponse s'est perdue.
            let now = ask(context, &git, &root, &remote).ok();
            if now.as_ref().is_some_and(|l| l.iter().any(|r| r.mine && r.path == *f)) {
                done += 1;
                continue;
            }
            let mut failed = now.and_then(|l| taken(&l, f)).unwrap_or_else(|| explain(failed));
            if done > 0 {
                failed.error.message += &format!(" {done} déjà réservé{} avant.", if done > 1 { "s" } else { "" });
            }
            return Err(failed);
        }
        done += 1;
    }
    finish(context, &git, &root, &remote, assets)
}

fn free(context: &mut Context, dir: &Path, ids: &[String], force: bool, token: Token) -> Result<Reservations, Failure> {
    let git = Git::new(dir)?;
    let root = receive::root(&git)?;
    receive::lock(context, &git)?;
    refuse_interrupted(&git)?;
    let assets = assets(&root)?;
    let remote = connect(context, &git, token)?;
    let list = ask(context, &git, &root, &remote)?;
    // Une réservation disparue entre-temps est déjà libre.
    let chosen: Vec<&Reservation> = list.iter().filter(|r| ids.contains(&r.id)).collect();
    if let Some(r) = chosen.iter().find(|r| !r.mine && !force) {
        return Err(refuse(Kind::Taken, format!("« {} » est réservé par {}.", r.path.display(), someone(r)), &r.id));
    }
    if chosen.iter().any(|r| r.mine) {
        // Libéré trop tôt, quelqu'un repartirait de l'ancienne version et ce travail serait perdu.
        let unsent = unsent(&Git::new(&root)?, &remote)?;
        if let Some(r) = chosen.iter().find(|r| r.mine && unsent.contains(&r.path)) {
            return Err(refuse(Kind::Unsent, format!("« {} » a des changements pas encore envoyés. Envoie-les, puis libère-le.", r.path.display()), &r.id));
        }
    }
    let server = format!("--remote={remote}");
    for (done, r) in chosen.iter().enumerate() {
        let id = format!("--id={}", r.id);
        let mut args = vec!["lfs", "unlock", &server, &id];
        if !r.mine {
            args.push("--force");
        }
        if let Err(failed) = context.git(&root, Access::Server, &args) {
            if failed.kind == Kind::Cancelled {
                return Err(failed);
            }
            // Libérée par ailleurs, ou réponse perdue.
            if ask(context, &git, &root, &remote).is_ok_and(|l| l.iter().all(|now| now.id != r.id)) {
                continue;
            }
            let mut failed = explain(failed);
            if done > 0 {
                failed.error.message += &format!(" {done} déjà libéré{} avant.", if done > 1 { "s" } else { "" });
            }
            return Err(failed);
        }
    }
    finish(context, &git, &root, &remote, assets)
}

fn finish(context: &Context, git: &Git, root: &Path, remote: &str, assets: Vec<PathBuf>) -> Result<Reservations, Failure> {
    let list = ask(context, git, root, remote)?;
    protect(context, root, &assets, &list)?;
    Ok(Reservations { list, known: SystemTime::now(), offline: None, assets })
}

/// Fichiers que le serveur a changés depuis la version d'ici. `git` : à la racine du dépôt.
fn outdated(git: &Git, remote: &str) -> Result<HashSet<PathBuf>, Failure> {
    if receive::version(git, "HEAD")?.is_none() {
        return Ok(HashSet::new());
    }
    let server = match git::server(git)? {
        Some(server) => server,
        None => {
            // Branche jamais envoyée : comparée à la principale, d'où elle vient d'ordinaire.
            let found = ["HEAD", "main", "master"].iter().map(|n| receive::version(git, &format!("refs/remotes/{remote}/{n}"))).find_map(|v| v.transpose());
            match found {
                Some(version) => version?,
                None if git.run(&["for-each-ref", "--count=1", &format!("refs/remotes/{remote}")])?.is_empty() => return Ok(HashSet::new()),
                None => {
                    return Err(refuse(Kind::Unsent, "Cette branche n'est pas encore sur le serveur. Envoie-la d'abord, puis réserve.", "aucune version du serveur à comparer"));
                }
            }
        }
    };
    let out = git.run(&["diff", "--name-only", "--no-relative", "--no-ext-diff", "--no-textconv", "--no-renames", "-z", &format!("HEAD...{server}")])?;
    Ok(out.split(|b| *b == 0).filter(|p| !p.is_empty()).filter_map(to_path).collect())
}

/// Fichiers changés ici, dans une version de n'importe quelle branche ou non, que le serveur n'a pas.
/// `git` : à la racine du dépôt.
fn unsent(git: &Git, remote: &str) -> Result<HashSet<PathBuf>, Failure> {
    let mut all: HashSet<PathBuf> = git::changed_files(git)?.into_iter().collect();
    if receive::version(git, "HEAD")?.is_some() {
        let not = format!("--remotes={remote}");
        let out =
            git.run(&["log", "--format=", "--name-only", "--no-relative", "--no-renames", "--no-ext-diff", "--no-show-signature", "-z", "HEAD", "--branches", "--not", &not])?;
        all.extend(out.split(|b| *b == 0).map(|p| p.trim_ascii_start()).filter(|p| !p.is_empty()).filter_map(to_path));
    }
    Ok(all)
}

/// Raisons propres aux réservations.
fn explain(f: Failure) -> Failure {
    let text = f.error.detail.to_lowercase();
    let has = |signs: &[&str]| signs.iter().any(|s| text.contains(s));
    if has(&["push access", "write access", "must have push"]) {
        return refuse(Kind::Denied, "Ton compte peut lire ce projet, mais pas y réserver. Demande les droits d'écriture à son responsable.", f.error.detail);
    }
    if matches!(f.kind, Kind::Other | Kind::Denied) && has(&["not implemented", "501", "locking support", "does not support"]) {
        return refuse(Kind::Other, "Ce serveur ne gère pas les réservations.", f.error.detail);
    }
    f
}

#[cfg(test)]
#[path = "reservations_tests.rs"]
mod tests;
