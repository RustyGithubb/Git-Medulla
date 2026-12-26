//! Branches d'un projet : les lister, en créer une, passer sur une autre.
//! Créer ne touche à aucun fichier. Changer remplace des fichiers : refusé s'il y a le moindre changement ici,
//! et remis en ordre par `prepare` après un arrêt au milieu, comme une récupération.

use std::path::{Path, PathBuf};

use super::clone::{secure_lfs, uses_lfs};
use super::git::{self, Git};
use super::operation::{Access, Context, Failure, Kind, Operation, Step, Token};
use super::receive::{self, KEPT, Place, Trace};
use super::{Overview, overview};
use crate::Error;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    /// Existe sur cette machine. Sinon, seulement sur le serveur.
    pub here: bool,
    pub server: bool,
    pub current: bool,
}

/// La branche ouverte d'abord, puis les plus récentes. Celles du serveur datent du dernier échange.
pub(super) fn list(git: &Git) -> crate::Result<Vec<Branch>> {
    let current = current(git)?;
    let server = git::remote(git)?.map(|r| format!("refs/remotes/{r}/"));
    let mut args = vec!["for-each-ref", "--sort=-committerdate", "--format=%(refname)", "refs/heads/"];
    args.extend(server.as_deref());
    let out = git.run(&args)?;
    let mut all: Vec<Branch> = Vec::new();
    for line in String::from_utf8_lossy(&out).lines() {
        let (name, here) = match (line.strip_prefix("refs/heads/"), server.as_deref().and_then(|s| line.strip_prefix(s))) {
            (Some(name), _) => (name, true),
            (_, Some(name)) => (name, false),
            _ => continue,
        };
        // `HEAD` du serveur n'est qu'un renvoi ; un tiret serait lu par Git comme une option.
        if name == "HEAD" || name.starts_with('-') {
            continue;
        }
        match all.iter_mut().find(|b| b.name == name) {
            Some(b) => (b.here, b.server) = (b.here || here, b.server || !here),
            None => all.push(Branch { name: name.to_owned(), here, server: !here, current: false }),
        }
    }
    all.iter_mut().for_each(|b| b.current = b.here && current.as_deref() == Some(&b.name));
    all.sort_by_key(|b| !b.current);
    Ok(all)
}

/// `None` : une version précise est ouverte, sans branche.
pub(super) fn current(git: &Git) -> crate::Result<Option<String>> {
    git::line(git, &["symbolic-ref", "--quiet", "--short", "HEAD"])
}

fn refuse(message: impl Into<String>, detail: impl std::fmt::Display) -> Failure {
    Error::new(message, detail).into()
}

/// Crée une branche à partir de la version ouverte et passe dessus. Les changements en cours la suivent.
pub fn create_branch(place: Place, name: String, notify: impl Fn() + Send + 'static) -> Result<Operation<Option<Overview>>, Failure> {
    let dir = receive::folder(&place)?;
    Operation::start(&dir.clone(), notify, move |context| create(context, &dir, &name))
}

/// Passe sur une branche d'ici ou du serveur, telle que connue au dernier échange.
pub fn switch_branch(place: Place, name: String, token: Token, notify: impl Fn() + Send + 'static) -> Result<Operation<Option<Overview>>, Failure> {
    let dir = receive::folder(&place)?;
    Operation::start(&dir.clone(), notify, move |context| switch(context, &place, &dir, &name, token))
}

/// Projet libre de toute opération commencée.
fn ready<'a>(context: &mut Context, dir: &'a Path) -> Result<Git<'a>, Failure> {
    let git = Git::new(dir)?;
    receive::refuse_unfinished(&git)?;
    receive::lock(context, &git)?;
    if receive::interrupted(&git)? {
        return Err(refuse("Une récupération s'est arrêtée au milieu. Clique d'abord sur Récupérer.", "repère de reprise présent"));
    }
    Ok(git)
}

fn create(context: &mut Context, dir: &Path, name: &str) -> Result<Option<Overview>, Failure> {
    let git = ready(context, dir)?;
    // Un nom de branche n'a pas d'espace.
    let name = name.split_whitespace().collect::<Vec<_>>().join("-");
    let full = format!("refs/heads/{name}");
    if name.is_empty() || name.starts_with('-') || name == "HEAD" || git.run_or(&["check-ref-format", &full], 1)?.is_none() {
        return Err(refuse("Ce nom n'est pas possible. Choisis des lettres, des chiffres et des tirets.", name));
    }
    let Some(from) = receive::version(&git, "HEAD")? else {
        return Err(refuse("Ce projet n'a encore aucune version. Envoie une première version, puis crée une branche.", "HEAD absent"));
    };
    // Sans la casse : sous Windows, « Port » et « port » seraient le même fichier. « a » et « a/b » s'excluent aussi.
    let fold = name.to_lowercase();
    let taken = |other: &str| other == fold || other.starts_with(&format!("{fold}/")) || fold.starts_with(&format!("{other}/"));
    if let Some(b) = list(&git)?.into_iter().find(|b| taken(&b.name.to_lowercase())) {
        return Err(refuse(format!("La branche « {} » existe déjà. Choisis un autre nom.", b.name), full));
    }
    let root = receive::root(&git)?;
    let cancel = context.finish_anyway();
    // Refusé par Git si la branche vient d'apparaître. Aucun fichier n'est lu ni écrit.
    let done = context
        .git(&root, Access::Server, &["update-ref", "-m", "Git Medulla", &full, &from, &"0".repeat(from.len())])
        .and_then(|_| context.git(&root, Access::Server, &["symbolic-ref", "-m", "Git Medulla", "HEAD", &full]));
    context.resume(cancel);
    done?;
    Ok(overview(dir)?)
}

/// Où aller, vérifié : rien d'ici ne serait perdu.
struct Way {
    from: String,
    to: String,
    here: bool,
    changes: Vec<receive::Change>,
}

fn look(git: &Git, root: &Path, name: &str) -> Result<Option<Way>, Failure> {
    let all = list(git)?;
    let Some(branch) = all.iter().find(|b| b.name == name) else {
        return Err(refuse(format!("La branche « {name} » n'existe plus."), "référence absente"));
    };
    if branch.current {
        return Ok(None);
    }
    let Some(from) = receive::version(git, "HEAD")? else {
        return Err(refuse("Ce projet n'a encore aucune version. Envoie une première version avant de changer de branche.", "HEAD absent"));
    };
    if current(git)?.is_none() && git.run(&["for-each-ref", "--count=1", "--contains", &from, "refs/heads/", "refs/remotes/"])?.is_empty() {
        return Err(refuse("La version ouverte n'est dans aucune branche : crée d'abord une branche pour la garder.", from));
    }
    // Tout le dépôt : il peut contenir d'autres dossiers que le projet.
    if overview(root)?.is_some_and(|o| o.changed > 0) {
        return Err(refuse("Tu as des changements en cours. Envoie-les d'abord, ou crée une nouvelle branche : ils la suivront.", "copie de travail modifiée"));
    }
    let source = if branch.here { format!("refs/heads/{name}") } else { format!("refs/remotes/{}/{name}", git::remote(git)?.unwrap_or_default()) };
    let Some(to) = receive::version(git, &source)? else {
        return Err(refuse(format!("La branche « {name} » n'existe plus."), source));
    };
    let changes = receive::changes(git, &from, &to)?;
    // Fichiers ignorés par Git, dossiers et liens : l'état n'en dit rien.
    if let Some(first) = receive::first_obstacle(git, root, &changes)? {
        return Err(refuse(format!("« {} » serait remplacé, et il n'est dans aucune version. Déplace-le, puis réessaie.", first.display()), first.display()));
    }
    Ok(Some(Way { from, to, here: branch.here, changes }))
}

fn switch(context: &mut Context, place: &Place, dir: &Path, name: &str, token: Token) -> Result<Option<Overview>, Failure> {
    let git = ready(context, dir)?;
    let root = receive::root(&git)?;
    let Some(way) = look(&git, &root, name)? else { return Ok(overview(dir)?) };
    secure_lfs(&git, &way.to)?;
    let remote = git::remote(&git)?;
    if let Some(remote) = &remote
        && uses_lfs(&git, &way.to)?
    {
        let address = git.run(&["remote", "get-url", "--", remote])?;
        context.sign_in(String::from_utf8_lossy(&address).trim(), token)?;
        context.git(&root, Access::Server, &["lfs", "version"])?;
        context.step(Step::ReceivingAssets);
        context.git(&root, Access::Server, &["lfs", "fetch", remote, &way.to])?;
    }
    context.check()?;
    if (place.in_use)(&place.project) {
        return Err(Failure::new(Kind::InUse, "Unreal ouvert"));
    }
    // Un téléchargement peut durer : le projet a pu changer.
    let again = look(&git, &root, name)?.filter(|w| w.from == way.from && w.to == way.to && w.here == way.here);
    let Some(way) = again else { return Err(Failure::new(Kind::Changed, "branche différente de celle demandée")) };
    context.git(&root, Access::Write, &["version"])?;
    if git::git_path(&git, "index.lock")?.exists() {
        return Err(Failure::new(Kind::Busy, "index.lock présent"));
    }
    // Plus d'annulation : un arrêt au milieu mélangerait deux branches.
    let cancel = context.finish_anyway();
    context.step(Step::Files);
    let done = go(context, &git, &root, name, remote.as_deref(), &way);
    context.resume(cancel);
    done?;
    Ok(overview(dir)?)
}

fn go(context: &Context, git: &Git, root: &Path, name: &str, remote: Option<&str>, way: &Way) -> Result<(), Failure> {
    let marker = receive::marker(git)?;
    let trace = Trace::between(&way.from, &way.to);
    let marked = way.from != way.to;
    if marked {
        context.git(root, Access::Server, &["update-ref", KEPT, &way.to])?;
        crate::paths::write_atomic(&marker, &trace.to_bytes()).map_err(|e| Failure::from_io(e, "repère de reprise"))?;
    }
    let before = git::line(git, &["symbolic-ref", "--quiet", "HEAD"])?;
    let source = format!("refs/remotes/{}/{name}", remote.unwrap_or_default());
    let mut args = vec!["switch", "--no-overwrite-ignore", "--no-guess", "--no-recurse-submodules", "--progress"];
    if way.here {
        args.push(name)
    } else {
        args.extend(["--track", "--create", name, &source])
    }
    let result = context.git(root, Access::Write, &args);
    let arrived = result.is_ok() || current(git).ok().flatten().as_deref() == Some(name);
    if !marked {
        return if arrived { Ok(()) } else { result.map(|_| ()) };
    }
    let mut failure = match (arrived, result) {
        (true, _) => {
            // Git annonce une réussite même quand un fichier tenu par un autre programme n'a pas pu être remplacé.
            let Some(stuck) = stuck(git, root, way)? else {
                let _ = receive::forget(context, root, &marker);
                return Ok(());
            };
            match before {
                Some(old) => context.git(root, Access::Server, &["symbolic-ref", "-m", "Git Medulla", "HEAD", &old])?,
                None => context.git(root, Access::Server, &["update-ref", "--no-deref", "-m", "Git Medulla", "HEAD", &way.from])?,
            };
            let message = format!("« {} » n'a pas pu être remplacé : un autre programme l'utilise, ou il est protégé en écriture.", stuck.display());
            refuse(message, stuck.display())
        }
        (_, Err(f)) => f,
        (_, Ok(_)) => return Ok(()),
    };
    match receive::undo(context, git, root, &way.changes, &trace, None) {
        Ok(_) => {
            let _ = receive::forget(context, root, &marker);
            failure.error.message += " Le projet est resté sur sa branche, comme avant.";
        }
        Err(e) => {
            failure.error.message += " Le projet est entre deux branches : n'ouvre pas Unreal et clique sur Récupérer, Git Medulla remettra tout en ordre.";
            failure.error.detail += &format!("\n{}", e.error.detail);
        }
    }
    Err(failure)
}

/// Premier fichier resté sur l'ancienne branche.
fn stuck(git: &Git, root: &Path, way: &Way) -> Result<Option<PathBuf>, Failure> {
    let changed = git::changed_files(git)?;
    if changed.is_empty() {
        return Ok(None);
    }
    let expected: std::collections::HashSet<&Path> = way.changes.iter().map(|c| c.path.as_path()).collect();
    // Un fichier écrit par Git peut paraître modifié, à cause de ses fins de ligne : lui est bien en place.
    let mut written = git::Written::open(git, &way.to)?;
    for path in changed.into_iter().filter(|p| expected.contains(p.as_path())) {
        if written.origin(root, &path)? != git::Origin::Git {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

#[cfg(test)]
#[path = "branches_tests.rs"]
mod tests;
