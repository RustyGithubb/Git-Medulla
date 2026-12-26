//! Récupérer : le serveur est vérifié, tout est téléchargé, puis les fichiers sont remplacés d'un trait.
//! Un fichier d'ici n'est jamais remplacé sans copie de secours ; un échec remet tout comme avant.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::clone::{secure_lfs, uses_lfs};
use super::git::{self, Git, Origin, to_path};
use super::operation::{Access, Context, Failure, Kind, Operation, Step, Token};
use super::{Overview, Version, backup, overview, server};
use crate::Error;
use crate::config::Signature;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
}

/// Fichier que la récupération va changer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// Depuis la racine du dépôt.
    pub path: PathBuf,
    pub kind: ChangeKind,
    /// Taille à l'arrivée.
    pub size: Option<u64>,
}

/// Ce que « Récupérer » fera, calculé sans toucher aux fichiers du projet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Version d'ici et version du serveur, telles que montrées.
    from: String,
    server: String,
    /// Nombre de versions à récupérer.
    pub count: usize,
    pub versions: Vec<Version>,
    pub changes: Vec<Change>,
    /// Fichiers d'ici, inconnus des versions, au même nom qu'un fichier qui arrive.
    pub in_the_way: Vec<PathBuf>,
    /// Fichiers changés ici et sur le serveur : à choisir un par un.
    pub conflicts: Vec<Conflict>,
    /// Que le Hub ne sait pas départager : à régler à la main avant de récupérer.
    pub blocked: Vec<PathBuf>,
}

/// Un fichier changé des deux côtés.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// Depuis la racine du dépôt.
    pub path: PathBuf,
    pub mine: Side,
    pub theirs: Side,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Side {
    /// `None` : supprimé de ce côté.
    pub size: Option<u64>,
    pub date: Option<SystemTime>,
    /// Vide pour un changement d'ici pas encore dans une version.
    pub author: String,
    pub message: String,
    /// Texte seulement : lignes absentes de l'autre côté, et la première d'entre elles.
    pub lines: Option<(usize, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Mine,
    Theirs,
}

/// Ce que l'utilisateur a accepté.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Accepted {
    /// Remplacer `Plan::in_the_way`, copiés avant.
    pub replace: bool,
    /// Un choix par fichier de `Plan::conflicts`.
    pub choices: BTreeMap<PathBuf, Choice>,
}

/// Où et comment récupérer.
#[derive(Clone)]
pub struct Place {
    /// Le `.uproject`.
    pub project: PathBuf,
    /// Dossier des copies de secours, commun à tous les projets.
    pub backups: PathBuf,
    /// Auteur, si des versions d'ici et du serveur doivent être réunies.
    pub signature: Signature,
    /// Unreal est-il ouvert sur ce projet ? Relu juste avant de remplacer.
    pub in_use: fn(&Path) -> bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repair {
    /// Copies de fichiers qui ne sont plus tels quels dans le projet, s'il y en a.
    pub copies: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    pub state: Overview,
    /// `None` : rien à récupérer.
    pub plan: Option<Plan>,
    /// Une récupération interrompue vient d'être annulée.
    pub repaired: Option<Repair>,
    /// Unreal est ouvert sur ce projet.
    pub in_use: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Received {
    /// `None` : tout est en place, mais l'état n'a pas pu être relu.
    pub state: Option<Overview>,
    pub versions: usize,
    pub files: usize,
    /// Copies de secours faites, s'il en fallait.
    pub backup: Option<PathBuf>,
}

/// Vérifie le serveur, puis prépare la récupération.
pub fn prepare(place: Place, token: Token, notify: impl Fn() + Send + 'static) -> Result<Operation<Prepared>, Failure> {
    let dir = folder(&place)?;
    Operation::start(&dir.clone(), notify, move |context| ready(context, &place, &dir, token))
}

/// Exécute `plan`, selon ce que l'utilisateur a accepté.
pub fn receive(place: Place, plan: Plan, accepted: Accepted, token: Token, notify: impl Fn() + Send + 'static) -> Result<Operation<Received>, Failure> {
    let dir = folder(&place)?;
    Operation::start(&dir.clone(), notify, move |context| run(context, &place, &dir, &plan, &accepted, token))
}

pub(super) fn folder(place: &Place) -> Result<PathBuf, Failure> {
    place.project.parent().map(Path::to_path_buf).ok_or_else(|| Failure::new(Kind::Other, "projet sans dossier"))
}

pub(super) fn ready(context: &mut Context, place: &Place, dir: &Path, token: Token) -> Result<Prepared, Failure> {
    let git = Git::new(dir)?;
    let root = root(&git)?;
    refuse_unfinished(&git)?;
    lock(context, &git)?;
    let repaired = repair(context, place, &root)?;
    let look = || {
        server::fetch(context, dir, token)?;
        let state = overview(dir)?.unwrap_or_default();
        Ok((plan(&root, &state)?, state))
    };
    match look() {
        Ok((plan, state)) => Ok(Prepared { state, plan, in_use: (place.in_use)(&place.project), repaired }),
        Err(f) => Err(told(f, repaired.and_then(|r| r.copies).as_deref())),
    }
}

/// La remise en ordre a eu lieu, même si la suite échoue ou est annulée : ses copies doivent être dites.
pub(super) fn told(mut f: Failure, copies: Option<&Path>) -> Failure {
    if let Some(dir) = copies {
        if f.kind == Kind::Cancelled {
            f = Failure { kind: Kind::Other, error: Error::new("Vérification arrêtée.", "annulé") };
        }
        f.error.message += &format!(" Une récupération interrompue a été remise en ordre. Copies de secours : {}", dir.display());
    }
    f
}

pub(super) fn plan(root: &Path, state: &Overview) -> Result<Option<Plan>, Failure> {
    let git = Git::new(root)?;
    let Some(server) = git::server(&git)?.filter(|_| state.incoming > 0) else { return Ok(None) };
    let Some(from) = version(&git, "HEAD")? else {
        let e = Error::new("Ce projet n'a encore aucune version ici. Clone le dépôt dans un autre dossier.", "HEAD absent");
        return Err(e.into());
    };
    let mut plan = Plan { from, server, count: state.incoming, ..Default::default() };
    plan.versions = state.versions.iter().filter(|v| v.place == super::Place::Server).cloned().collect();
    // Le serveur partout : aucun autre choix ne change plus de fichiers.
    let (tree, committed) = merged(&git, &plan, &|_| Choice::Theirs)?;
    plan.changes = changes(&git, &plan.from, &tree)?;
    let found = obstacles(&git, root, &plan.changes)?;
    let mut paths: Vec<PathBuf> = found.conflicts.into_iter().chain(committed).collect();
    paths.sort();
    paths.dedup();
    plan.conflicts = sides(&git, root, &plan, paths)?;
    (plan.in_the_way, plan.blocked) = (found.in_the_way, found.blocked);
    Ok(Some(plan))
}

/// Ce qu'il faut montrer de chaque côté pour choisir.
fn sides(git: &Git, root: &Path, plan: &Plan, paths: Vec<PathBuf>) -> Result<Vec<Conflict>, Failure> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let sizes = git::sizes(git, &plan.server)?;
    let mut list = Vec::new();
    for path in paths {
        let disk = root.join(&path).symlink_metadata().ok();
        let mut mine = Side { size: disk.as_ref().map(std::fs::Metadata::len), date: disk.and_then(|m| m.modified().ok()), ..Default::default() };
        let mut theirs = Side { size: sizes.get(&path).copied(), ..Default::default() };
        // Une commande par fichier : au-delà, les détails manquent mais le choix reste possible.
        if list.len() < 200 {
            if let Some(v) = git::last(git, &plan.server, &plan.from, &path)? {
                (theirs.author, theirs.message, theirs.date) = (v.author, v.message, Some(v.date));
            }
            if let Some(v) = git::last(git, &plan.from, &plan.server, &path)? {
                (mine.author, mine.message) = (v.author, v.message);
            }
            if let (Some(a), Some(b)) = (mine.size, theirs.size)
                && a.max(b) < 256 * 1024
            {
                let ours = std::fs::read(root.join(&path)).ok().and_then(|t| String::from_utf8(t).ok());
                let other = git::content(git, &plan.server, &path)?.and_then(|t| String::from_utf8(t).ok());
                if let (Some(a), Some(b)) = (ours, other)
                    && !a.contains('\0')
                    && !b.starts_with("version https://git-lfs")
                {
                    (mine.lines, theirs.lines) = (Some(only_here(&a, &b)), Some(only_here(&b, &a)));
                }
            }
        }
        list.push(Conflict { path, mine, theirs });
    }
    Ok(list)
}

fn only_here(text: &str, other: &str) -> (usize, String) {
    let other: HashSet<&str> = other.lines().collect();
    let mut lines = text.lines().filter(|l| !l.trim().is_empty() && !other.contains(l));
    let first = lines.next().map(|l| l.trim().chars().take(120).collect::<String>());
    first.map_or((0, String::new()), |f| (1 + lines.count(), f))
}

pub(super) fn version(git: &Git, name: &str) -> crate::Result<Option<String>> {
    git::line(git, &["rev-parse", "--verify", "--quiet", &format!("{name}^{{commit}}")])
}

/// Contenu réuni, et les fichiers en désaccord, où `choose` a tranché. N'écrit rien dans les fichiers du projet.
fn merged(git: &Git, plan: &Plan, choose: &dyn Fn(&Path) -> Choice) -> Result<(String, Vec<PathBuf>), Failure> {
    if git.run_or(&["merge-base", "--is-ancestor", &plan.from, &plan.server], 1)?.is_some() {
        return Ok((plan.server.clone(), Vec::new()));
    }
    if git.run_or(&["merge-base", &plan.from, &plan.server], 1)?.is_none() {
        let e = Error::new("Le serveur contient un autre projet, sans rien de commun avec celui-ci. Vérifie son adresse, ou choisis un dépôt vide.", "aucune version commune");
        return Err(e.into());
    }
    // `merge-tree` lance les programmes de fusion que le dépôt désigne, dès la préparation.
    super::operation::refuse_programs(git, Access::Write, false)?;
    if let (tree, None) = merge_tree(git, plan, &[])? {
        return Ok((tree, Vec::new()));
    }
    // Sans suivre les renommages : chaque désaccord porte alors sur un seul nom, à prendre ou à laisser.
    let (tree, conflicts) = merge_tree(git, plan, &["-c", "merge.renames=false", "-c", "merge.directoryRenames=false"])?;
    let Some(conflicts) = conflicts else { return Ok((tree, Vec::new())) };
    let (mine, theirs) = (git::entries(git, &plan.from)?, git::entries(git, &plan.server)?);
    let too_hard = |detail: String| Failure {
        kind: Kind::Other,
        error: Error::new(
            "Un dossier d'ici et un fichier du serveur portent le même nom. Git Medulla ne sait pas les départager : renomme l'un des deux avec un autre outil Git.",
            detail,
        ),
    };
    let gone_mark = format!("0 {}", "0".repeat(tree.len()));
    let (mut gone, mut kept) = (Vec::new(), Vec::new());
    for path in &conflicts {
        let (a, b) = (mine.get(path), theirs.get(path));
        if a.is_none() && b.is_none() {
            return Err(too_hard(path.display().to_string()));
        }
        let (entry, list) = match if choose(path) == Choice::Mine { a } else { b } {
            Some(entry) => (entry.as_str(), &mut kept),
            None => (gone_mark.as_str(), &mut gone),
        };
        list.extend(entry.bytes().chain(*b"\t").chain(git::from_path(path)).chain([0]));
    }
    // Une liste à part : celle du projet n'est pas touchée.
    let index = Index::new(git)?;
    index.run(git, &["read-tree", &tree], &[])?;
    gone.extend(kept);
    index.run(git, &["update-index", "-z", "--index-info"], &gone).map_err(|f| too_hard(f.error.detail))?;
    let tree = index.run(git, &["write-tree"], &[])?;
    Ok((String::from_utf8_lossy(&tree).trim().to_owned(), conflicts))
}

/// Liste de fichiers provisoire de Git, effacée à la fin.
pub(super) struct Index(pub(super) PathBuf);

impl Index {
    pub(super) fn new(git: &Git) -> Result<Index, Failure> {
        let index = Index(std::path::absolute(git::git_path(git, "uehub-index")?).map_err(|e| Failure::from_io(e, "liste provisoire"))?);
        index.clear();
        Ok(index)
    }

    fn clear(&self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(self.0.with_extension("lock"));
    }

    fn run(&self, git: &Git, args: &[&str], input: &[u8]) -> Result<Vec<u8>, Failure> {
        let mut c = git.command(args);
        let mut child = c.env("GIT_INDEX_FILE", &self.0).stdin(std::process::Stdio::piped()).spawn().map_err(git::start_error)?;
        // Ces commandes lisent tout avant de répondre : aucun risque de blocage.
        let written = child.stdin.take().map_or(Ok(()), |mut i| i.write_all(input));
        let out = child.wait_with_output().map_err(git::start_error)?;
        if out.status.success() && written.is_ok() {
            return Ok(out.stdout);
        }
        Err(Failure::new(Kind::Other, format!("git {} : {} : {}", args[0], out.status, String::from_utf8_lossy(&out.stderr).trim())))
    }
}

impl Drop for Index {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Contenu réuni par Git, et les fichiers en désaccord s'il y en a.
fn merge_tree(git: &Git, plan: &Plan, options: &[&str]) -> Result<(String, Option<Vec<PathBuf>>), Failure> {
    let args = ["merge-tree", "--write-tree", "-z", "--name-only", "--no-messages", &plan.from, &plan.server];
    let out = git.command(&[options, &args].concat()).output().map_err(git::start_error)?;
    let mut fields = out.stdout.split(|b| *b == 0).filter(|f| !f.is_empty());
    let tree = fields.next().map(|t| String::from_utf8_lossy(t).into_owned());
    match (out.status.code(), tree) {
        (Some(0), Some(tree)) => Ok((tree, None)),
        (Some(1), Some(tree)) => Ok((tree, Some(fields.filter_map(to_path).collect::<HashSet<_>>().into_iter().collect()))),
        _ => Err(Failure::new(Kind::Other, format!("git merge-tree : {} : {}", out.status, String::from_utf8_lossy(&out.stderr).trim()))),
    }
}

pub(super) fn changes(git: &Git, from: &str, to: &str) -> Result<Vec<Change>, Failure> {
    // Une version donne son message avant : `diff-tree` à deux arguments n'en montre pas.
    let out = git.run(&["diff-tree", "-r", "--name-status", "--no-renames", "--no-ext-diff", "-z", from, to])?;
    let fields: Vec<&[u8]> = out.split(|b| *b == 0).collect();
    let sizes = git::sizes(git, to)?;
    let mut list = Vec::new();
    for [status, path] in fields.as_chunks::<2>().0 {
        let path = to_path(path).ok_or_else(|| Failure::new(Kind::Other, "nom de fichier illisible"))?;
        let kind = match status {
            [b'A'] => ChangeKind::Added,
            [b'D'] => ChangeKind::Deleted,
            _ => ChangeKind::Modified,
        };
        list.push(Change { size: sizes.get(&path).copied(), path, kind });
    }
    Ok(list)
}

/// Fichiers d'ici que des changements écraseraient. Listes triées.
struct Obstacles {
    /// Inconnus des versions.
    in_the_way: Vec<PathBuf>,
    /// Suivis et modifiés.
    conflicts: Vec<PathBuf>,
    /// Dossiers à la place d'un fichier, ou fichiers que Git ne surveille plus.
    blocked: Vec<PathBuf>,
}

fn obstacles(git: &Git, root: &Path, changes: &[Change]) -> Result<Obstacles, Failure> {
    let incoming: HashMap<&Path, ChangeKind> = changes.iter().map(|c| (c.path.as_path(), c.kind)).collect();
    let mut in_the_way = HashSet::new();
    let mut conflicts: HashSet<PathBuf> = git::changed_files(git)?.into_iter().filter(|p| incoming.contains_key(p.as_path())).collect();
    // Supprimé des deux côtés : rien à choisir.
    conflicts.retain(|p| incoming[p.as_path()] != ChangeKind::Deleted || root.join(p).symlink_metadata().is_ok());
    // Fichiers que Git a reçu l'ordre de ne plus surveiller : l'état ne dit rien d'eux.
    let mut blocked: HashSet<PathBuf> = git::unwatched(git)?.into_iter().filter(|p| incoming.contains_key(p.as_path()) && root.join(p).symlink_metadata().is_ok()).collect();
    conflicts.retain(|p| !blocked.contains(p));
    // Sous Windows, « Phare » et « phare » sont le même fichier : un simple changement de casse n'écrase rien.
    let fold = |p: &Path| p.to_string_lossy().to_lowercase();
    let deleted: HashSet<&Path> = changes.iter().filter(|c| c.kind == ChangeKind::Deleted).map(|c| c.path.as_path()).collect();
    let by_name: HashMap<String, &Path> = deleted.iter().map(|p| (fold(p), *p)).collect();
    let leaving = |p: &Path| deleted.contains(p) || by_name.get(&fold(p)).is_some_and(|old| is_same_file(&root.join(old), &root.join(p)));
    // Dans un dossier qui est un lien vers ailleurs, les fichiers ne sont pas ceux du projet : jamais lus ni remplacés.
    let mut beyond = HashSet::new();
    for c in changes {
        if let Some(link) = backup::link_above(root, &c.path) {
            beyond.insert(c.path.as_path());
            conflicts.remove(&c.path);
            blocked.remove(&c.path);
            // Un lien suivi, que le serveur remplace par un vrai dossier : Git s'en charge.
            if !leaving(&link) || conflicts.contains(&link) {
                conflicts.remove(&link);
                blocked.insert(link);
            }
        }
    }
    for c in changes.iter().filter(|c| c.kind == ChangeKind::Added && !beyond.contains(c.path.as_path())) {
        if conflicts.contains(&c.path) && !git.tracks(&c.path)? {
            conflicts.remove(&c.path);
        }
        // Lui-même, ou un fichier là où un dossier doit être créé. Fichiers ignorés compris.
        for p in c.path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
            let Ok(there) = root.join(p).symlink_metadata() else { continue };
            if leaving(p) || conflicts.contains(p) || blocked.contains(p) || (p != c.path && there.is_dir()) {
                continue;
            }
            if there.is_dir() {
                // Un dossier à la place d'un fichier : rien à perdre si tout son contenu part, sinon au cas par cas.
                if !only_deleted(root, p, &deleted) {
                    blocked.insert(p.to_path_buf());
                }
            } else {
                in_the_way.insert(p.to_path_buf());
            }
        }
    }
    // Un dossier d'ici à la place d'un fichier modifié sur le serveur.
    let folders: Vec<PathBuf> = conflicts.iter().filter(|p| root.join(p).symlink_metadata().is_ok_and(|m| m.is_dir())).cloned().collect();
    conflicts.retain(|p| !folders.contains(p));
    blocked.extend(folders);
    let sorted = |set: HashSet<PathBuf>| {
        let mut list: Vec<PathBuf> = set.into_iter().collect();
        list.sort();
        list
    };
    Ok(Obstacles { in_the_way: sorted(in_the_way), conflicts: sorted(conflicts), blocked: sorted(blocked) })
}

/// Premier fichier d'ici que `changes` écraserait.
pub(super) fn first_obstacle(git: &Git, root: &Path, changes: &[Change]) -> Result<Option<PathBuf>, Failure> {
    let found = obstacles(git, root, changes)?;
    Ok([found.in_the_way, found.conflicts, found.blocked].concat().into_iter().next())
}

/// Deux noms du même fichier, sur un disque qui ignore la casse.
fn is_same_file(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| p.symlink_metadata().ok().filter(|m| !m.is_symlink()).and_then(|_| p.canonicalize().ok());
    real(a).is_some_and(|a| real(b) == Some(a))
}

/// `dir`, donné depuis `root`, ne contient que des fichiers de `deleted`.
fn only_deleted(root: &Path, dir: &Path, deleted: &HashSet<&Path>) -> bool {
    let Ok(entries) = std::fs::read_dir(root.join(dir)) else { return false };
    entries.into_iter().all(|e| {
        let Ok(e) = e else { return false };
        let path = dir.join(e.file_name());
        if e.file_type().is_ok_and(|t| t.is_dir()) { only_deleted(root, &path, deleted) } else { deleted.contains(path.as_path()) }
    })
}

/// Un plan accepté, prêt à être exécuté.
struct Work {
    plan: Plan,
    /// Contenu d'arrivée, choix appliqués ; la version du serveur elle-même si rien n'est à réunir.
    tree: String,
    changes: Vec<Change>,
    /// Fichiers d'ici retirés avant que Git écrive les siens.
    aside: Vec<PathBuf>,
    /// Parmi eux, ceux que l'utilisateur garde : remis après.
    mine: Vec<PathBuf>,
}

/// Le plan, refait : le projet a pu changer depuis l'affichage. Refuse s'il n'est plus celui accepté.
fn checked(git: &Git, dir: &Path, root: &Path, shown: &Plan, accepted: &Accepted) -> Result<Work, Failure> {
    refuse_unfinished(git)?;
    let state = overview(dir)?.unwrap_or_default();
    let Some(plan) = plan(root, &state)?.filter(|p| p.from == shown.from && p.server == shown.server) else {
        return Err(Failure::new(Kind::Changed, "version différente de celle montrée"));
    };
    if state.interrupted {
        return Err(Failure::new(Kind::Changed, "récupération interrompue à remettre en ordre"));
    }
    if let Some(first) = plan.blocked.first() {
        let e = Error::new("Des fichiers d'ici doivent d'abord être déplacés ou réglés à la main. Rien n'a été remplacé.", first.display());
        return Err(e.into());
    }
    let undecided = plan.conflicts.iter().filter(|c| !accepted.choices.contains_key(&c.path)).count();
    if undecided > 0 {
        return Err(Failure::new(Kind::Conflict, format!("{undecided} fichiers changés des deux côtés")));
    }
    if !plan.in_the_way.is_empty() && !(accepted.replace && plan.in_the_way == shown.in_the_way) {
        return Err(Failure::new(Kind::Changed, "un fichier d'ici est au même endroit qu'un fichier qui arrive"));
    }
    let keep = |p: &Path| accepted.choices.get(p) == Some(&Choice::Mine);
    let (tree, _) = merged(git, &plan, &|p| if keep(p) { Choice::Mine } else { Choice::Theirs })?;
    let changes = changes(git, &plan.from, &tree)?;
    let found = obstacles(git, root, &changes)?;
    let mine = found.conflicts.iter().filter(|p| keep(p)).cloned().collect();
    Ok(Work { plan, tree, changes, aside: [found.in_the_way, found.conflicts].concat(), mine })
}

/// Un seul Hub à la fois sur ce projet, Git laissé seul par un Hub arrêté compris.
pub(super) fn lock(context: &mut Context, git: &Git) -> Result<(), Failure> {
    let path = git::git_path(git, "uehub-verrou")?;
    let file = std::fs::File::options().create(true).truncate(false).read(true).write(true).open(&path).map_err(|e| Failure::from_io(e, "verrou"))?;
    match file.try_lock() {
        Err(std::fs::TryLockError::WouldBlock) => return Err(Failure::new(Kind::Busy, "projet tenu par un autre Git Medulla")),
        // Disque réseau sans verrou : le Hub reste protégé contre lui-même.
        Ok(()) | Err(std::fs::TryLockError::Error(_)) => context.lock = Some(file),
    }
    Ok(())
}

pub(super) fn run(context: &mut Context, place: &Place, dir: &Path, shown: &Plan, accepted: &Accepted, token: Token) -> Result<Received, Failure> {
    lock(context, &Git::new(dir)?)?;
    bring(context, place, dir, shown, accepted, token)
}

/// `run`, une fois le projet verrouillé.
pub(super) fn bring(context: &mut Context, place: &Place, dir: &Path, shown: &Plan, accepted: &Accepted, token: Token) -> Result<Received, Failure> {
    let git = Git::new(dir)?;
    let root = root(&git)?;
    let work = checked(&git, dir, &root, shown, accepted)?;
    let plan = &work.plan;
    // Avant de télécharger : la signature peut manquer.
    let target = join(context, &root, &work, &place.signature)?;
    secure_lfs(&git, &plan.server)?;
    if uses_lfs(&git, &plan.server)? {
        let remote = git::remote(&git)?.unwrap_or_default();
        let address = git.run(&["remote", "get-url", "--", &remote])?;
        context.sign_in(String::from_utf8_lossy(&address).trim(), token)?;
        context.git(&root, Access::Server, &["lfs", "version"])?;
        context.step(Step::ReceivingAssets);
        context.git(&root, Access::Server, &["lfs", "fetch", &remote, &plan.server])?;
    }
    context.check()?;
    if (place.in_use)(&place.project) {
        return Err(Failure::new(Kind::InUse, "Unreal ouvert"));
    }
    // Un téléchargement peut durer : des fichiers ont pu être enregistrés pendant ce temps.
    let again = checked(&git, dir, &root, plan, accepted)?;
    if again.tree != work.tree {
        return Err(Failure::new(Kind::Changed, "contenu réuni différent"));
    }
    let work = again;
    // Plus d'annulation : la suite est locale et courte, et un arrêt au milieu mélangerait deux versions.
    let cancel = context.finish_anyway();
    context.step(Step::Files);
    let backup = apply(context, &git, &root, place, &work, &target);
    context.resume(cancel);
    let backup = backup?;
    Ok(Received { state: overview(dir).ok().flatten(), versions: work.plan.count, files: work.changes.len(), backup })
}

/// Version d'arrivée : celle du serveur, ou une nouvelle qui la réunit avec celles d'ici.
fn join(context: &Context, root: &Path, work: &Work, by: &Signature) -> Result<String, Failure> {
    if work.tree == work.plan.server {
        return Ok(work.tree.clone());
    }
    record(context, root, &work.tree, &[&work.plan.from, &work.plan.server], "Réunion avec les versions du serveur", by)
}

/// Enregistre une version, sans que rien ne la nomme encore.
pub(super) fn record(context: &Context, root: &Path, tree: &str, parents: &[&str], message: &str, by: &Signature) -> Result<String, Failure> {
    if !by.is_complete() {
        return Err(Failure::new(Kind::Signature, "nom ou e-mail vide"));
    }
    let env = [("GIT_AUTHOR_NAME", &by.name), ("GIT_AUTHOR_EMAIL", &by.email), ("GIT_COMMITTER_NAME", &by.name), ("GIT_COMMITTER_EMAIL", &by.email)];
    let env = env.map(|(k, v)| (k, v.as_str()));
    let mut args = vec!["commit-tree"];
    for p in parents {
        args.extend(["-p", p]);
    }
    args.push(tree);
    let out = context.git_with(root, Access::Server, &args, &env, message.as_bytes().to_vec())?;
    Ok(String::from_utf8_lossy(&out).trim().to_owned())
}

fn apply(context: &Context, git: &Git, root: &Path, place: &Place, work: &Work, target: &str) -> Result<Option<PathBuf>, Failure> {
    // Tout ce qui peut refuser le fait avant le premier changement.
    context.git(root, Access::Write, &["version"])?;
    if git::git_path(git, "index.lock")?.exists() {
        return Err(Failure::new(Kind::Busy, "index.lock présent"));
    }
    let mut backup = None;
    // Les deux côtés de chaque choix, et tout ce qui est retiré. Un fichier supprimé ici n'a rien à copier.
    let conflicts: Vec<PathBuf> = work.plan.conflicts.iter().map(|c| c.path.clone()).collect();
    let mut copied = [&work.aside[..], &conflicts].concat();
    copied.sort();
    copied.dedup();
    let before = stamps(root, &copied);
    let there = |p: &PathBuf| root.join(p).symlink_metadata().is_ok();
    if !copied.is_empty() {
        let files: Vec<PathBuf> = copied.iter().filter(|p| there(p)).cloned().collect();
        let dir = backup::copy(&place.backups, &name(place), root, &files).map_err(|e| Failure::from_io(e, "copie de secours"))?;
        export(context, git, root, &work.plan.server, &conflicts, &dir)?;
        if stamps(root, &copied) != before {
            return Err(Failure::new(Kind::Changed, "fichier modifié pendant sa copie"));
        }
        backup = Some(dir);
    }
    let (files, absent) = work.aside.iter().cloned().partition(there);
    // Laissé si le Hub ou la machine s'arrête au milieu : `repair` saura quoi remettre.
    let marker = marker(git)?;
    let trace = Trace { from: work.plan.from.clone(), target: target.to_owned(), backup, files, absent, mine: work.mine.clone() };
    // Une version que rien ne nomme finirait effacée par le ménage de Git.
    context.git(root, Access::Server, &["update-ref", KEPT, target])?;
    crate::paths::write_atomic(&marker, &trace.to_bytes()).map_err(|e| Failure::from_io(e, "repère de reprise"))?;
    let result = replace(context, root, &trace);
    // Git a pu échouer après avoir tout mis en place : il n'y a rien à annuler.
    if result.is_ok() || version(git, "HEAD").ok().flatten().as_deref() == Some(target) {
        if let Err(mut f) = put_back(root, &trace, |_| Ok(true)) {
            // Le repère reste : la prochaine vérification finira.
            f.error.message = format!("Les nouveautés sont là, mais un fichier que tu gardes n'a pas pu être remis. Réessaie. Sa copie : {}", backup_of(&trace));
            return Err(f);
        }
        let _ = forget(context, root, &marker);
        return Ok(trace.backup);
    }
    let Err(mut failure) = result else { return Ok(trace.backup) };
    match undo(context, git, root, &work.changes, &trace, None) {
        Ok(lost) => {
            let _ = forget(context, root, &marker);
            failure.error.message += &match trace.backup.as_deref().filter(|_| lost) {
                Some(dir) => format!(" Tes fichiers sont comme avant, sauf un, remplacé entre-temps. Sa copie : {}", dir.display()),
                None => " Tes fichiers sont comme avant.".to_owned(),
            };
        }
        Err(e) => {
            failure.error.message += " Le projet est à moitié mis à jour : n'ouvre pas Unreal et réessaie, Git Medulla remettra tout en ordre.";
            failure.error.detail += &format!("\n{}", e.error.detail);
            if let Some(dir) = &trace.backup {
                failure.error.detail += &format!("\nCopies de secours : {}", dir.display());
            }
        }
    }
    Err(failure)
}

fn backup_of(trace: &Trace) -> String {
    trace.backup.as_deref().unwrap_or(Path::new("")).display().to_string()
}

/// Version du serveur de `paths`, écrite à côté des copies de secours : `<copies> (serveur)`.
fn export(context: &Context, git: &Git, root: &Path, server: &str, paths: &[PathBuf], backup: &Path) -> Result<(), Failure> {
    let known = git::entries(git, server)?;
    let mut list = Vec::new();
    for p in paths.iter().filter(|p| known.contains_key(*p)) {
        list.extend(git::from_path(p));
        list.push(0);
    }
    if list.is_empty() {
        return Ok(());
    }
    let index = Index::new(git)?;
    let file = index.0.to_string_lossy().into_owned();
    let env = [("GIT_INDEX_FILE", file.as_str())];
    context.git_with(root, Access::Server, &["read-tree", server], &env, Vec::new())?;
    let prefix = format!("--prefix={} (serveur)/", backup.display());
    context.git_with(root, Access::Write, &["checkout-index", &prefix, "-z", "--stdin"], &env, list).map(|_| ())
}

/// Remet les fichiers que l'utilisateur garde, par-dessus ceux du serveur, si `ours` le permet.
fn put_back(root: &Path, trace: &Trace, mut ours: impl FnMut(&Path) -> Result<bool, Failure>) -> Result<(), Failure> {
    for path in &trace.mine {
        let to = root.join(path);
        let there = to.symlink_metadata().is_ok();
        if there && !ours(path)? {
            continue;
        }
        let done = if there { std::fs::remove_file(&to) } else { Ok(()) };
        let done = done.and_then(|()| match &trace.backup {
            Some(backup) if !trace.absent.contains(path) => to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| backup::copy_one(&backup.join(path), &to)),
            _ => Ok(()),
        });
        done.map_err(|e| Failure::from_io(e, &to.display().to_string()))?;
    }
    Ok(())
}

/// Garde la version d'arrivée tant que le repère existe.
pub(super) const KEPT: &str = "refs/uehub/recuperation";

/// Récupération finie, ou annulée.
pub(super) fn forget(context: &Context, root: &Path, marker: &Path) -> Result<(), Failure> {
    std::fs::remove_file(marker).map_err(|e| Failure::from_io(e, "repère de reprise"))?;
    context.git(root, Access::Server, &["update-ref", "-d", KEPT]).map(|_| ())
}

type Stamp = Option<(u64, Option<SystemTime>)>;

/// Taille et date de chaque fichier.
fn stamps(root: &Path, files: &[PathBuf]) -> Vec<Stamp> {
    files.iter().map(|f| root.join(f).symlink_metadata().ok().map(|m| (m.len(), m.modified().ok()))).collect()
}

/// Ce qu'il faut savoir pour annuler une récupération interrompue.
pub(super) struct Trace {
    from: String,
    target: String,
    backup: Option<PathBuf>,
    /// Fichiers copiés dans `backup`, puis retirés.
    files: Vec<PathBuf>,
    /// Fichiers que l'utilisateur avait déjà supprimés, et que Git va recréer.
    absent: Vec<PathBuf>,
    /// Parmi `files` et `absent`, ceux à remettre comme ils étaient une fois tout en place.
    mine: Vec<PathBuf>,
}

impl Trace {
    /// Changement de branche : aucun fichier d'ici n'est mis de côté.
    pub(super) fn between(from: &str, target: &str) -> Trace {
        Trace { from: from.to_owned(), target: target.to_owned(), backup: None, files: Vec::new(), absent: Vec::new(), mine: Vec::new() }
    }

    /// Arrêtée au milieu, ou juste avant de remettre les fichiers gardés.
    fn stopped_at(&self, head: Option<&str>) -> bool {
        head == Some(&self.from) || (head == Some(&self.target) && !self.mine.is_empty())
    }

    /// Champs séparés par des zéros : un chemin peut contenir tout le reste. Un champ vide sépare les listes.
    pub(super) fn to_bytes(&self) -> Vec<u8> {
        let backup = self.backup.as_deref().map(git::from_path).unwrap_or_default();
        let mut fields = vec![self.from.clone().into_bytes(), self.target.clone().into_bytes(), backup];
        for list in [&self.absent, &self.mine] {
            fields.push(Vec::new());
            fields.extend(list.iter().map(|f| git::from_path(f)));
        }
        fields.splice(3..3, self.files.iter().map(|f| git::from_path(f)));
        fields.join(&0)
    }

    fn read(marker: &Path) -> Option<Trace> {
        let bytes = std::fs::read(marker).ok()?;
        let mut fields = bytes.split(|b| *b == 0);
        let mut text = || Some(String::from_utf8_lossy(fields.next()?).into_owned());
        let (from, target) = (text()?, text()?);
        let known = |v: &str| v.len() >= 40 && v.bytes().all(|b| b.is_ascii_hexdigit());
        if !known(&from) || !known(&target) {
            return None;
        }
        let backup = fields.next().filter(|b| !b.is_empty()).and_then(to_path);
        let mut list = || fields.by_ref().take_while(|f| !f.is_empty()).filter_map(to_path).collect();
        Some(Trace { from, target, backup, files: list(), absent: list(), mine: list() })
    }
}

fn replace(context: &Context, root: &Path, trace: &Trace) -> Result<(), Failure> {
    let target = trace.target.as_str();
    let mut aside = Vec::new();
    for p in trace.files.iter().chain(&trace.absent) {
        aside.extend(git::from_path(p));
        aside.push(0);
    }
    if !aside.is_empty() {
        // Ce que l'utilisateur aurait préparé dans un autre outil pour ces fichiers bloquerait Git.
        let args = ["reset", "--quiet", "--pathspec-from-file=-", "--pathspec-file-nul", "HEAD"];
        context.git_with(root, Access::Write, &args, &[("GIT_LITERAL_PATHSPECS", "1")], aside)?;
    }
    for file in &trace.files {
        std::fs::remove_file(root.join(file)).map_err(|e| Failure::from_io(e, &file.display().to_string()))?;
    }
    // Refuse d'elle-même si un fichier a changé entre-temps, ignoré ou non.
    let args = ["merge", "--ff-only", "--no-overwrite-ignore", "--no-autostash", "--no-stat", "--no-squash", "--no-verify-signatures", "--progress", target];
    context.git(root, Access::Write, &args).map(|_| ())
}

/// Annule ce que Git a écrit pour `trace.target`, et rien d'autre : un fichier qui n'en vient pas est à l'utilisateur.
/// `copies` : où copier d'abord ce dont l'origine n'est pas sûre. Vrai si un fichier retiré n'a pas pu reprendre sa place.
pub(super) fn undo(context: &Context, git: &Git, root: &Path, changes: &[Change], trace: &Trace, copies: Option<&mut Copies>) -> Result<bool, Failure> {
    let undone = undo_written(context, git, root, changes, trace, copies);
    // Même si le reste a échoué : ces fichiers-là n'existent plus que dans leur copie.
    let restored = trace.backup.as_deref().map_or(Ok(false), |dir| restore(dir, root, &trace.files)).map_err(|e| Failure::from_io(e, "remise en place"));
    undone.and(restored)
}

/// Copies faites pendant une remise en ordre.
pub(super) struct Copies<'a> {
    place: &'a Place,
    made: bool,
}

fn undo_written(context: &Context, git: &Git, root: &Path, changes: &[Change], trace: &Trace, copies: Option<&mut Copies>) -> Result<(), Failure> {
    let mut written = git::Written::open(git, &trace.target)?;
    let mut back = Vec::new();
    let mut origins = HashMap::new();
    for c in changes {
        origins.insert(c.path.as_path(), written.origin(root, &c.path)?);
    }
    // Avant le premier changement : un travail fait depuis l'arrêt peut ressembler à une écriture coupée.
    let doubtful: Vec<PathBuf> = changes.iter().filter(|c| origins[c.path.as_path()] == Origin::Partial).map(|c| c.path.clone()).collect();
    if let Some(copies) = copies.filter(|_| !doubtful.is_empty()) {
        backup::copy(&copies.place.backups, &name(copies.place), root, &doubtful).map_err(|e| Failure::from_io(e, "copie de secours"))?;
        copies.made = true;
    }
    let from_git = |p: &Path| origins[p] != Origin::User;
    // Les ajouts d'abord : sous Windows, un simple changement de casse désigne le même fichier.
    for c in changes.iter().filter(|c| c.kind == ChangeKind::Added) {
        let file = root.join(&c.path);
        match file.symlink_metadata() {
            // Sous-module : Git n'a créé qu'un dossier vide.
            Ok(m) if m.is_dir() => _ = std::fs::remove_dir(&file),
            Ok(_) if from_git(&c.path) => std::fs::remove_file(&file).map_err(|e| Failure::from_io(e, &file.display().to_string()))?,
            _ => {}
        }
        // Dossiers créés pour lui : seulement s'ils sont vides.
        for dir in c.path.ancestors().skip(1).filter(|d| !d.as_os_str().is_empty()) {
            if std::fs::remove_dir(root.join(dir)).is_err() {
                break;
            }
        }
    }
    for c in changes.iter().filter(|c| c.kind != ChangeKind::Added) {
        if trace.files.contains(&c.path) || trace.absent.contains(&c.path) {
            // L'utilisateur l'avait changé ou supprimé : l'ancienne version n'a pas à revenir. `restore` fait le reste.
            if from_git(&c.path) && root.join(&c.path).symlink_metadata().is_ok() {
                std::fs::remove_file(root.join(&c.path)).map_err(|e| Failure::from_io(e, &c.path.display().to_string()))?;
            }
            continue;
        }
        // Un fichier de l'utilisateur à la place d'un dossier : Git l'effacerait pour recréer le dossier.
        let blocked = c.path.ancestors().skip(1).filter(|d| !d.as_os_str().is_empty()).any(|d| root.join(d).symlink_metadata().is_ok_and(|m| !m.is_dir()));
        let missing = root.join(&c.path).symlink_metadata().is_err();
        if !blocked && (missing || from_git(&c.path)) {
            back.push(c.path.as_path());
        }
    }
    let list = |paths: &mut dyn Iterator<Item = &Path>| {
        let mut out = Vec::new();
        for p in paths {
            out.extend(git::from_path(p));
            out.push(0);
        }
        out
    };
    // La liste interne de Git peut déjà être celle de la nouvelle version.
    let all = list(&mut changes.iter().map(|c| c.path.as_path()));
    if !all.is_empty() {
        let args = ["reset", "--quiet", "--pathspec-from-file=-", "--pathspec-file-nul", "HEAD"];
        context.git_with(root, Access::Write, &args, &[("GIT_LITERAL_PATHSPECS", "1")], all)?;
    }
    // `.gitattributes` en premier : il décide comment écrire les autres.
    let rules = |p: &&Path| p.file_name().is_some_and(|n| n == ".gitattributes");
    for paths in [list(&mut back.iter().copied().filter(|p| rules(p))), list(&mut back.iter().copied().filter(|p| !rules(p)))] {
        if !paths.is_empty() {
            context.git_with(root, Access::Write, &["checkout-index", "--force", "-u", "-z", "--stdin"], &[], paths)?;
        }
    }
    Ok(())
}

/// Remet les fichiers retirés. Un fichier présent n'est jamais remplacé : vrai s'il y en a un, différent de la copie.
fn restore(backup: &Path, root: &Path, files: &[PathBuf]) -> std::io::Result<bool> {
    let (mut result, mut lost) = (Ok(()), false);
    for file in files {
        let (copy, to) = (backup.join(file), root.join(file));
        let blocked = file.ancestors().skip(1).filter(|d| !d.as_os_str().is_empty()).any(|d| root.join(d).symlink_metadata().is_ok_and(|m| !m.is_dir()));
        if blocked || to.symlink_metadata().is_ok() {
            lost |= !is_same_content(&copy, &to);
            continue;
        }
        let done = to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| backup::copy_one(&copy, &to));
        result = result.and(done);
    }
    result.map(|()| lost)
}

fn is_same_content(a: &Path, b: &Path) -> bool {
    let (Ok(x), Ok(y)) = (a.symlink_metadata(), b.symlink_metadata()) else { return false };
    if x.is_symlink() || y.is_symlink() {
        return std::fs::read_link(a).ok().is_some_and(|to| std::fs::read_link(b).ok() == Some(to));
    }
    x.is_file() && y.is_file() && x.len() == y.len() && std::fs::File::open(b).is_ok_and(|b| git::is_start(a, b).unwrap_or(false))
}

/// `file` n'est que le début de `whole`.
fn is_cut(whole: &Path, file: &Path) -> bool {
    let (Ok(x), Ok(y)) = (whole.symlink_metadata(), file.symlink_metadata()) else { return false };
    x.is_file() && y.is_file() && y.len() < x.len() && std::fs::File::open(whole).is_ok_and(|w| git::is_start(file, w).unwrap_or(false))
}

/// Récupération interrompue par un arrêt : ce que Git avait écrit est annulé.
pub(super) fn repair(context: &mut Context, place: &Place, root: &Path) -> Result<Option<Repair>, Failure> {
    let git = Git::new(root)?;
    let marker = marker(&git)?;
    if !marker.exists() {
        return Ok(None);
    }
    // Terminée juste avant l'arrêt, ou projet repris depuis avec un autre outil.
    let head = version(&git, "HEAD")?;
    let Some(trace) = Trace::read(&marker).filter(|t| t.stopped_at(head.as_deref())) else {
        forget(context, root, &marker)?;
        return Ok(None);
    };
    if (place.in_use)(&place.project) {
        return Err(Failure::new(Kind::InUse, "Unreal ouvert, récupération interrompue à remettre en ordre"));
    }
    let cancel = context.finish_anyway();
    context.step(Step::Files);
    if head.as_ref() == Some(&trace.target) {
        // Tout est en place, sauf les fichiers que l'utilisateur garde. Un fichier retouché depuis est à lui ;
        // le début de sa copie de secours, une remise coupée par l'arrêt.
        let mut written = git::Written::open(&git, &trace.target)?;
        put_back(root, &trace, |p| Ok(written.origin(root, p)? == Origin::Git || trace.backup.as_ref().is_some_and(|b| is_cut(&b.join(p), &root.join(p)))))?;
        forget(context, root, &marker)?;
        context.resume(cancel);
        context.step(Step::Connecting);
        return Ok(Some(Repair { copies: trace.backup }));
    }
    // Verrou laissé par le Git du Hub, qui ne tourne plus. Récent, il peut venir d'un autre programme.
    let lock = git::git_path(&git, "index.lock")?;
    let since = |f: &Path| f.metadata().ok()?.modified().ok();
    if let Some(date) = since(&lock) {
        let from_hub = since(&marker).is_some_and(|start| date + Duration::from_secs(1) >= start);
        if !from_hub || SystemTime::now().duration_since(date).is_ok_and(|d| d < Duration::from_secs(120)) {
            return Err(Failure::new(Kind::Busy, "index.lock présent"));
        }
        std::fs::remove_file(&lock).map_err(|e| Failure::from_io(e, "index.lock"))?;
    }
    let all_copies = place.backups.join(name(place));
    if version(&git, &trace.target)?.is_none() {
        // Impossible de savoir ce que Git avait écrit : rien n'est touché, et le projet n'est plus retenu.
        if let Some(dir) = &trace.backup {
            restore(dir, root, &trace.files).map_err(|e| Failure::from_io(e, "remise en place"))?;
        }
        forget(context, root, &marker)?;
        let message = format!(
            "Une récupération interrompue n'a pas pu être annulée : regarde les changements du projet avant de l'ouvrir. Copies de secours éventuelles : {}",
            all_copies.display()
        );
        return Err(Error::new(message, format!("{} : version absente du dépôt", trace.target)).into());
    }
    let changes = changes(&git, &trace.from, &trace.target)?;
    let mut copies = Copies { place, made: false };
    let lost = undo(context, &git, root, &changes, &trace, Some(&mut copies))?;
    forget(context, root, &marker)?;
    context.resume(cancel);
    context.step(Step::Connecting);
    Ok(Some(Repair { copies: (lost || copies.made).then_some(all_copies) }))
}

/// Une récupération s'est arrêtée au milieu, et rien n'a été remis en ordre depuis.
pub(super) fn interrupted(git: &Git) -> crate::Result<bool> {
    let Some(trace) = Trace::read(&marker(git)?) else { return Ok(false) };
    Ok(trace.stopped_at(version(git, "HEAD")?.as_deref()))
}

/// Projet à moitié mis à jour, à ne pas ouvrir avant que `prepare` l'ait remis en ordre.
pub fn is_interrupted(dir: &Path) -> bool {
    Git::new(dir).and_then(|git| interrupted(&git)).unwrap_or(false)
}

pub(super) fn marker(git: &Git) -> crate::Result<PathBuf> {
    git::git_path(git, "uehub-recuperation")
}

pub(super) fn name(place: &Place) -> String {
    place.project.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

pub(super) fn root(git: &Git) -> Result<PathBuf, Failure> {
    Ok(git::root(git)?)
}

/// Opération commencée dans un autre outil : la terminer ou l'annuler n'est pas au Hub d'en décider.
pub(super) fn refuse_unfinished(git: &Git) -> Result<(), Failure> {
    for name in ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "rebase-merge", "rebase-apply"] {
        if git::git_path(git, name)?.exists() {
            let e = Error::new("Une opération commencée dans un autre outil n'est pas finie. Termine-la ou annule-la là-bas, puis réessaie.", format!("{name} présent"));
            return Err(e.into());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "receive_tests.rs"]
pub(super) mod tests;
