//! Envoyer : le serveur est vérifié, ses nouveautés récupérées, puis les fichiers choisis deviennent une version envoyée.
//! Rien n'est jamais forcé. Un échec après l'enregistrement laisse la version ici, prête à être renvoyée.

use std::path::{Path, PathBuf};

use super::clone::{secure_lfs, uses_lfs};
use super::git::{self, Git};
use super::operation::{Access, Context, Failure, Kind, Operation, Step, Token};
use super::receive::{self, Accepted, ChangeKind, Index, Place, Plan, Repair};
use super::{Overview, overview, server};
use crate::Error;

/// Au-delà, GitHub refuse un fichier hors LFS, et il resterait dans l'historique.
pub const HEAVY: u64 = 100 * 1024 * 1024;

/// Fichier changé ici, à envoyer ou non.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    /// Depuis la racine du dépôt.
    pub path: PathBuf,
    pub kind: ChangeKind,
    pub size: Option<u64>,
    /// Trop lourd pour le serveur, et pas confié à LFS.
    pub heavy: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    pub state: Overview,
    pub files: Vec<Outgoing>,
    /// Nouveautés à récupérer avant d'envoyer.
    pub plan: Option<Plan>,
    pub in_use: bool,
    pub repaired: Option<Repair>,
    /// Le serveur n'a pas répondu : la liste reste juste, l'envoi attendra.
    pub unreachable: Option<Failure>,
}

/// Ce que l'utilisateur a choisi d'envoyer. Sans fichier : seulement les versions déjà prêtes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Order {
    pub files: Vec<PathBuf>,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub state: Option<Overview>,
    pub files: usize,
    /// Versions du serveur récupérées en chemin.
    pub received: usize,
}

/// Liste les changements, puis vérifie le serveur.
pub fn changes(place: Place, token: Token, notify: impl Fn() + Send + 'static) -> Result<Operation<Ready>, Failure> {
    let dir = receive::folder(&place)?;
    Operation::start(&dir.clone(), notify, move |context| look(context, &place, &dir, token))
}

pub fn send(place: Place, order: Order, token: Token, notify: impl Fn() + Send + 'static) -> Result<Operation<Sent>, Failure> {
    let dir = receive::folder(&place)?;
    Operation::start(&dir.clone(), notify, move |context| run(context, &place, &dir, &order, token))
}

pub(super) fn look(context: &mut Context, place: &Place, dir: &Path, token: Token) -> Result<Ready, Failure> {
    let git = Git::new(dir)?;
    let root = receive::root(&git)?;
    receive::refuse_unfinished(&git)?;
    receive::lock(context, &git)?;
    let repaired = receive::repair(context, place, &root)?;
    let copies = repaired.clone().and_then(|r| r.copies);
    let list = || -> Result<Ready, Failure> {
        let files = outgoing(&git, &root)?;
        let unreachable = match server::fetch(context, dir, token) {
            Err(f) if f.kind == Kind::Cancelled => return Err(f),
            result => result.err(),
        };
        let state = overview(dir)?.unwrap_or_default();
        let plan = if unreachable.is_none() { receive::plan(&root, &state)? } else { None };
        Ok(Ready { state, files, plan, in_use: (place.in_use)(&place.project), repaired, unreachable })
    };
    list().map_err(|f| receive::told(f, copies.as_deref()))
}

pub(super) fn outgoing(git: &Git, root: &Path) -> Result<Vec<Outgoing>, Failure> {
    let mut list = Vec::new();
    for (path, known) in git::pending(git, root)? {
        let there = root.join(&path).symlink_metadata().ok();
        let kind = match (known, there.is_some()) {
            (true, true) => ChangeKind::Modified,
            (true, false) => ChangeKind::Deleted,
            (false, true) => ChangeKind::Added,
            (false, false) => continue,
        };
        let size = there.map(|m| m.len());
        let heavy = size.is_some_and(|s| s > HEAVY) && !git::is_lfs(root, &path)?;
        list.push(Outgoing { path, kind, size, heavy });
    }
    Ok(list)
}

fn refuse(message: &str, detail: impl std::fmt::Display) -> Failure {
    Error::new(message, detail).into()
}

pub(super) fn run(context: &mut Context, place: &Place, dir: &Path, order: &Order, token: Token) -> Result<Sent, Failure> {
    let git = Git::new(dir)?;
    let root = receive::root(&git)?;
    receive::refuse_unfinished(&git)?;
    receive::lock(context, &git)?;
    receive::repair(context, place, &root)?;
    let Some(branch) = git::line(&git, &["symbolic-ref", "--quiet", "HEAD"])? else {
        return Err(refuse("Ce projet montre une ancienne version, choisie dans un autre outil. Reviens à la dernière avant d'envoyer.", "HEAD détaché"));
    };
    let Some(remote) = git::remote(&git)? else {
        return Err(refuse("Ce projet n'a pas encore de serveur. Ajoute son adresse dans « Vérifier la configuration ».", "aucun serveur"));
    };
    // Tout ce qui peut refuser passe avant le réseau.
    if !order.files.is_empty() {
        if order.message.trim().is_empty() {
            return Err(refuse("Écris un message pour envoyer.", "message vide"));
        }
        if !place.signature.is_complete() {
            return Err(Failure::new(Kind::Signature, "nom ou e-mail vide"));
        }
        checked(&git, &root, order)?;
    }
    context.stage(1);
    context.step(Step::Connecting);
    server::fetch(context, dir, token)?;
    let state = overview(dir)?.unwrap_or_default();
    let mut received = 0;
    if let Some(plan) = receive::plan(&root, &state)? {
        if !plan.conflicts.is_empty() || !plan.in_the_way.is_empty() || !plan.blocked.is_empty() {
            return Err(Failure::new(Kind::Conflict, "nouveautés à récupérer d'abord"));
        }
        context.stage(2);
        // Le compte est déjà connu de l'opération.
        received = receive::bring(context, place, dir, &plan, &Accepted::default(), Box::new(|_| Ok(None)))?.versions;
    }
    context.stage(3);
    context.step(Step::Preparing);
    if !order.files.is_empty() {
        // Récupérer a pu durer : la liste est relue.
        checked(&git, &root, order)?;
        save(context, &git, &root, place, order)?;
    }
    if receive::version(&git, "HEAD")?.is_none() {
        return Err(refuse("Ce projet n'a encore aucune version à envoyer.", "HEAD absent"));
    }
    push(context, &git, &root, &remote, &branch).map_err(|mut f| {
        f.error.message += " Ta version est prête sur cette machine : renvoie-la quand tu veux.";
        f
    })?;
    Ok(Sent { state: overview(dir).ok().flatten(), files: order.files.len(), received })
}

/// Les fichiers choisis sont-ils toujours à envoyer, et envoyables ?
fn checked(git: &Git, root: &Path, order: &Order) -> Result<(), Failure> {
    let list = outgoing(git, root)?;
    for path in &order.files {
        match list.iter().find(|f| f.path == *path) {
            None => return Err(Failure::new(Kind::Changed, format!("{} : plus aucun changement", path.display()))),
            Some(f) if f.heavy => {
                let message = format!("{} est trop lourd pour le serveur sans Git LFS. Décoche-le, ou fais-le suivre par LFS.", path.display());
                return Err(refuse(&message, format!("{} octets", f.size.unwrap_or_default())));
            }
            Some(_) => {}
        }
    }
    // Il décide comment les autres sont enregistrés : sans lui, un asset pourrait partir sans LFS, ou l'inverse.
    let rules = |p: &Path| p.file_name().is_some_and(|n| n == ".gitattributes");
    if let Some(f) = list.iter().find(|f| rules(&f.path) && !order.files.contains(&f.path)) {
        return Err(refuse("Coche aussi .gitattributes : il dit au serveur comment ranger les autres fichiers.", f.path.display()));
    }
    Ok(())
}

/// Enregistre les fichiers choisis dans une version. Les fichiers du projet ne changent pas, et ce que
/// l'utilisateur aurait préparé dans un autre outil pour les autres fichiers reste tel quel.
pub(super) fn save(context: &mut Context, git: &Git, root: &Path, place: &Place, order: &Order) -> Result<String, Failure> {
    if git::git_path(git, "index.lock")?.exists() {
        return Err(Failure::new(Kind::Busy, "index.lock présent"));
    }
    let from = receive::version(git, "HEAD")?;
    let index = Index::new(git)?;
    let file = index.0.to_string_lossy().into_owned();
    let env = [("GIT_INDEX_FILE", file.as_str())];
    context.git_with(root, Access::Server, &["read-tree", from.as_deref().unwrap_or("--empty")], &env, Vec::new())?;
    let mut list = Vec::new();
    for path in &order.files {
        list.extend(git::from_path(path));
        list.push(0);
    }
    context.git_with(root, Access::Write, &["update-index", "--add", "--remove", "--replace", "-z", "--stdin"], &env, list.clone())?;
    let tree = context.git_with(root, Access::Server, &["write-tree"], &env, Vec::new())?;
    let tree = String::from_utf8_lossy(&tree).trim().to_owned();
    if from.is_some() && git::line(git, &["rev-parse", "--verify", "--quiet", "HEAD^{tree}"])?.as_ref() == Some(&tree) {
        return Err(Failure::new(Kind::Changed, "les fichiers choisis sont revenus à leur dernière version"));
    }
    let parents: Vec<&str> = from.as_deref().into_iter().collect();
    let new = receive::record(context, root, &tree, &parents, order.message.trim(), &place.signature)?;
    // Les deux vont ensemble : une annulation entre eux montrerait de faux changements.
    let cancel = context.finish_anyway();
    // Refuse si une autre version est arrivée entre-temps.
    let old = from.unwrap_or_else(|| "0".repeat(new.len()));
    let done = context.git(root, Access::Server, &["update-ref", "-m", "Git Medulla", "HEAD", &new, &old]).and_then(|_| {
        let args = ["reset", "--quiet", "--pathspec-from-file=-", "--pathspec-file-nul", "HEAD"];
        context.git_with(root, Access::Write, &args, &[("GIT_LITERAL_PATHSPECS", "1")], list)
    });
    context.resume(cancel);
    done.map(|_| new)
}

fn push(context: &Context, git: &Git, root: &Path, remote: &str, branch: &str) -> Result<(), Failure> {
    let short = branch.trim_start_matches("refs/heads/");
    let setting = |name: &str| git::line(git, &["config", "--get", &format!("branch.{short}.{name}")]);
    let linked = setting("remote")?.as_deref() == Some(remote);
    let to = setting("merge")?.filter(|m| linked && m.starts_with("refs/heads/"));
    secure_lfs(git, "HEAD")?;
    if uses_lfs(git, "HEAD")? {
        context.git(root, Access::Server, &["lfs", "version"])?;
        context.step(Step::SendingAssets);
        // Le crochet de LFS n'est pas lancé : ses fichiers partent d'abord, par un appel explicite.
        context.git(root, Access::Server, &["lfs", "push", remote, "HEAD"])?;
    }
    context.step(Step::Sending);
    let what = format!("HEAD:{}", to.as_deref().unwrap_or(branch));
    let mut args = vec!["push", "--progress", "--no-follow-tags", "--recurse-submodules=no"];
    if to.is_none() {
        args.push("--set-upstream");
    }
    args.extend(["--", remote, &what]);
    context.git(root, Access::Server, &args).map_err(explain)?;
    Ok(())
}

/// Refus du serveur que Git ne distingue pas des autres.
fn explain(f: Failure) -> Failure {
    let text = f.error.detail.to_lowercase();
    let has = |signs: &[&str]| signs.iter().any(|s| text.contains(s));
    if has(&["protected branch", "gh006", "gh013"]) {
        let e = Error::new("Le serveur interdit d'envoyer directement dans ce projet. Demande à son responsable.", f.error.detail);
        return Failure { kind: Kind::Denied, error: e };
    }
    if has(&["non-fast-forward", "fetch first", "failed to update ref", "cannot lock ref"]) {
        let e = Error::new("Le serveur a changé pendant l'envoi. Rien n'a été forcé et tes fichiers sont intacts.", f.error.detail);
        return Failure { kind: Kind::Changed, error: e };
    }
    f
}

#[cfg(test)]
#[path = "send_tests.rs"]
mod tests;
