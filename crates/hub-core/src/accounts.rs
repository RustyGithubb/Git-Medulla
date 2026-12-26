//! Quel compte pour quel serveur.

use std::sync::Arc;

use crate::forgejo::Forgejo;
use crate::github::{Github, ORIGIN};
use crate::vcs::Token;

/// Comptes du Hub sur cette machine. `None` : dossier personnel introuvable.
#[derive(Clone, Default)]
pub struct Accounts {
    pub github: Option<Arc<Github>>,
    pub forgejo: Option<Arc<Forgejo>>,
}

impl Accounts {
    pub fn new() -> Accounts {
        Accounts { github: Github::new().ok().map(Arc::new), forgejo: Forgejo::new().ok().map(Arc::new) }
    }

    /// Donne le jeton du serveur auquel Git parle, et de lui seul. Bloque : hors du fil de l'interface.
    /// `long` : il doit tenir le temps d'un gros téléchargement.
    pub fn token(&self, long: bool) -> Token {
        let Accounts { github, forgejo } = self.clone();
        Box::new(move |origin| {
            if origin == ORIGIN {
                let Some(github) = github.filter(|g| g.account().is_some()) else { return Ok(None) };
                return Ok(Some(if long { github.long_token()? } else { github.token()? }));
            }
            Ok(match forgejo {
                Some(f) => f.token(origin)?,
                None => None,
            })
        })
    }
}
