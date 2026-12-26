//! Vérifier le serveur : apprendre ce qu'il a de nouveau, sans toucher aux fichiers du projet.

use std::fs::File;
use std::path::Path;
use std::time::SystemTime;

use super::git::{self, Git};
use super::operation::{Access, Context, Failure, Operation, Token};
use super::{Overview, overview};

/// Rend l'état à jour ; `None` si le projet n'est pas sous Git.
/// Aucun fichier du projet, aucune version ni étiquette d'ici n'est modifié.
/// `token` est demandé dans le fil de l'opération.
pub fn check(dir: &Path, token: Token, notify: impl Fn() + Send + 'static) -> Result<Operation<Option<Overview>>, Failure> {
    let project = dir.to_path_buf();
    Operation::start(dir, notify, move |context| {
        fetch(context, &project, token)?;
        Ok(overview(&project)?)
    })
}

pub(super) fn fetch(context: &mut Context, dir: &Path, token: Token) -> Result<(), Failure> {
    let git = Git::new(dir)?;
    let Some(remote) = git::remote(&git)? else { return Ok(()) };
    // Adresse finale, une fois appliqués les raccourcis de l'utilisateur.
    let address = git.run(&["remote", "get-url", "--", &remote])?;
    context.sign_in(String::from_utf8_lossy(&address).trim(), token)?;
    // Écrit en entier : la correspondance réglée dans le dépôt pourrait viser les versions d'ici.
    let all = format!("+refs/heads/*:refs/remotes/{remote}/*");
    // `--no-write-fetch-head` : un essai raté viderait ce fichier, dont la date est celle du dernier échange.
    let options = ["fetch", "--progress", "--no-write-fetch-head", "--no-tags", "--no-prune", "--no-recurse-submodules", "--refmap="];
    context.git(dir, Access::Server, &[&options[..], &["--", &remote, &all]].concat())?;
    // Réussi : la date devient celle de cet échange. Sans gravité si elle ne peut pas être écrite.
    if let Some(file) = git::fetch_head(&git)? {
        let _ = File::options().append(true).create(true).open(file).and_then(|f| f.set_modified(SystemTime::now()));
    }
    Ok(())
}

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
