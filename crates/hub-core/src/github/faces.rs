//! Images GitHub des auteurs des versions. GitHub sait à quel compte appartient une adresse, sans qu'on la lui envoie :
//! on lui demande l'auteur d'une version qu'il a déjà. Images et comptes trouvés sont gardés à côté des réglages.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{Github, Kind, Result, failure};
use crate::paths;

/// Après ce temps, l'image est relue : la personne a pu en changer.
const FRESH: Duration = Duration::from_secs(7 * 86_400);
/// Fin des adresses anonymes de GitHub.
const PRIVATE: &str = "@users.noreply.github.com";

/// Vrai si l'adresse suffit à trouver le compte.
pub fn is_private(email: &str) -> bool {
    private_id(email).is_some()
}

/// « 123+zoe@users.noreply.github.com » : le compte 123.
fn private_id(email: &str) -> Option<u64> {
    email.strip_suffix(PRIVATE)?.split_once('+')?.0.parse().ok()
}

impl Github {
    pub(super) fn faces_dir(&self) -> PathBuf {
        self.dir.join("auteurs")
    }

    /// `wanted` : adresse d'un auteur, et l'une de ses versions que le serveur a déjà. Rend l'image de chacun, ou `None`
    /// s'il n'a pas de compte GitHub ou d'image. Échoue sans compte ou sans connexion : à redemander plus tard.
    pub fn faces(&self, project: &Path, wanted: &[(String, String)]) -> Result<Vec<(String, Option<PathBuf>)>> {
        if self.account().is_none() {
            return Err(failure(Kind::SignedOut, "aucun compte"));
        }
        let list = self.faces_dir().join("liste.json");
        let mut known: BTreeMap<String, u64> = std::fs::read(&list).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let before = known.len();
        let mut access: Option<(String, String)> = None;
        for (email, version) in wanted {
            if known.contains_key(email) {
                continue;
            }
            let id = match private_id(email) {
                Some(id) => Some(id),
                None => {
                    if access.is_none() {
                        // Projet hébergé ailleurs : GitHub n'a rien à en dire.
                        let Ok(Some(repository)) = crate::vcs::github_repository(project) else { continue };
                        access = Some((repository, self.token()?));
                    }
                    let Some((repository, token)) = &access else { continue };
                    self.author(repository, version, token)?
                }
            };
            known.extend(id.map(|id| (email.clone(), id)));
        }
        if known.len() != before {
            // Pas gardée : elle sera redemandée au prochain lancement.
            let _ = serde_json::to_vec(&known).map(|text| paths::write_atomic(&list, &text));
        }
        wanted.iter().map(|(email, _)| Ok((email.clone(), known.get(email).map_or(Ok(None), |id| self.face(*id))?))).collect()
    }

    /// Compte qui a écrit cette version. `None` : inconnu de GitHub.
    fn author(&self, repository: &str, version: &str, token: &str) -> Result<Option<u64>> {
        match self.get(&format!("/repos/{repository}/commits?sha={version}&per_page=1"), token) {
            Ok(value) => Ok(value[0]["author"]["id"].as_u64()),
            // Version ou dépôt que ce compte ne voit pas.
            Err(f) if f.kind == Kind::Other => Ok(None),
            Err(f) => Err(f),
        }
    }

    fn face(&self, id: u64) -> Result<Option<PathBuf>> {
        let file = self.faces_dir().join(id.to_string());
        let fresh = file.metadata().and_then(|m| m.modified()).is_ok_and(|d| d.elapsed().is_ok_and(|e| e < FRESH));
        if !fresh {
            match self.image(&format!("{}u/{id}?v=4", self.avatars)) {
                Ok(Some(bytes)) => paths::write_atomic(&file, &bytes).map_err(|e| failure(Kind::Other, format!("image d'un auteur : {e}")))?,
                _ if file.exists() => {}
                Ok(None) => return Ok(None),
                Err(f) => return Err(f),
            }
        }
        Ok(Some(file))
    }
}
