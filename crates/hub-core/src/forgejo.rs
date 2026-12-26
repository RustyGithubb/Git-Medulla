//! Compte sur un serveur Forgejo choisi par l'utilisateur : adresse et jeton d'application créé là-bas.
//! Le jeton est gardé dans le coffre du système, à part de celui de GitHub. Tout bloque : hors du fil de l'interface.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::github::vault::{self, Vault};
use crate::github::{Account, Failure, Kind, Repository, check, date, is_network};
use crate::vcs::origin;
use crate::{Error, paths};

type Result<T> = std::result::Result<T, Failure>;

/// Droits à cocher en créant le jeton, sous leur nom dans Forgejo. Vérifié sur la version 15 :
/// le second sert à créer un dépôt.
pub const RIGHTS: [&str; 2] = ["write:repository", "write:user"];

const MAX_AVATAR: u64 = 5 * 1024 * 1024;
const MAX_ANSWER: u64 = 8 * 1024 * 1024;
const PAGE: usize = 50;
const MAX_PAGES: usize = 40;

/// Le détail ne doit jamais contenir la réponse du serveur, ni le jeton.
fn failure(kind: Kind, detail: impl std::fmt::Display) -> Failure {
    let message = match kind {
        Kind::Cancelled => "Opération annulée.",
        Kind::Offline => "Ton serveur est injoignable. Vérifie qu'il est allumé et que tu es sur son réseau, puis réessaie.",
        Kind::Vault => "Le coffre de mots de passe du système est indisponible. Ouvre-le, puis recommence.",
        Kind::SignedOut => "Ton serveur refuse ce jeton. Crée-en un nouveau, puis reconnecte-toi.",
        Kind::Address => "Cette adresse ne mène pas à un serveur Forgejo. Copie celle de sa page d'accueil, qui commence par https://.",
        Kind::Certificate => "Le certificat de ce serveur n'est pas reconnu : le Hub ne lui confie pas ton jeton.",
        Kind::Scope => "Ce jeton n'a pas les droits nécessaires. Crée-en un avec l'écriture sur « repository » et « user ».",
        Kind::Exists => "Un dépôt porte déjà ce nom sur ton serveur. Choisis un autre nom, ou colle l'adresse du dépôt.",
        Kind::Refused | Kind::CodeExpired | Kind::NotConfigured | Kind::Other => "Ton serveur a répondu de façon inattendue. Copie le détail pour chercher la cause.",
    };
    Failure { kind, error: Error::new(message, detail) }
}

/// Compte connecté, sans aucun secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    /// « https://nas.exemple:8443 », sans barre finale.
    pub origin: String,
    pub account: Account,
}

impl Server {
    /// Page où créer et retirer un jeton.
    pub fn tokens_page(&self) -> String {
        tokens_page(&self.origin)
    }

    /// Nom de la machine et port, pour l'affichage.
    pub fn host(&self) -> &str {
        self.origin.trim_start_matches("https://")
    }
}

pub fn tokens_page(origin: &str) -> String {
    format!("{origin}/user/settings/applications")
}

/// Adresse saisie, ramenée à celle du serveur. `None` : pas en HTTPS, ou illisible.
/// Un chemin est retiré : l'adresse d'une page du serveur convient aussi.
pub fn address(text: &str) -> Option<String> {
    let text = text.trim();
    let text = if text.contains("://") { text.to_owned() } else { format!("https://{text}") };
    origin(&format!("{}/", text.trim_end_matches('/')))
}

/// Jeton et serveur rangés ensemble : jamais l'un avec l'autre d'un autre compte.
#[derive(Serialize, Deserialize)]
struct Secret {
    origin: String,
    token: String,
}

pub struct Forgejo {
    agent: ureq::Agent,
    /// Dossier des réglages du Hub.
    dir: PathBuf,
    vault: Box<dyn Vault>,
}

impl Forgejo {
    pub fn new() -> crate::Result<Forgejo> {
        let file = paths::config_file()?;
        Ok(Forgejo { agent: agent(), dir: file.parent().unwrap_or(&file).into(), vault: Box::new(vault::System("forgejo")) })
    }

    fn profile_file(&self) -> PathBuf {
        self.dir.join("serveur.json")
    }

    /// Image du compte. Peut être absente.
    pub fn avatar_file(&self) -> PathBuf {
        self.dir.join("avatar-serveur")
    }

    /// Dernier profil connu, lu sur le disque. `None` : aucun compte.
    pub fn server(&self) -> Option<Server> {
        serde_json::from_slice(&std::fs::read(self.profile_file()).ok()?).ok()
    }

    /// Vérifie l'adresse et le jeton, puis les garde. `origin` vient de `address`.
    pub fn connect(&self, origin: &str, token: &str) -> Result<Server> {
        let token = token.trim();
        if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(failure(Kind::SignedOut, "jeton vide ou illisible"));
        }
        // Sans le jeton d'abord : il ne part pas vers n'importe quel site.
        let known = match self.call(self.agent.get(format!("{origin}/api/v1/version")).call()) {
            Ok(answer) => answer["version"].is_string(),
            // Serveur fermé aux visiteurs : seule sa page de santé répond.
            Err(e) if e.kind == Kind::Scope => self.call(self.agent.get(format!("{origin}/api/healthz")).call())?["checks"]["database:ping"].is_array(),
            Err(e) => return Err(e),
        };
        if !known {
            return Err(failure(Kind::Address, "version absente"));
        }
        let (account, avatar) = self.profile(origin, token)?;
        let server = Server { origin: origin.to_owned(), account };
        let secret = serde_json::to_string(&Secret { origin: origin.to_owned(), token: token.to_owned() }).map_err(|_| failure(Kind::Other, "jeton non enregistrable"))?;
        self.forget()?;
        if let Err(e) = self.vault.save(&secret).map_err(|e| failure(Kind::Vault, e)).and_then(|()| self.keep(&server, avatar)) {
            let _ = self.vault.delete();
            let _ = self.forget();
            return Err(e);
        }
        Ok(server)
    }

    /// Jeton du compte, à ne jamais écrire ni afficher. `None` : `origin` n'est pas le serveur connecté.
    pub fn token(&self, origin: &str) -> Result<Option<String>> {
        if self.server().is_none_or(|s| s.origin != origin) {
            return Ok(None);
        }
        let saved = self.vault.load().map_err(|e| failure(Kind::Vault, e))?.ok_or_else(|| failure(Kind::SignedOut, "aucun jeton"))?;
        let secret: Secret = serde_json::from_str(&saved).map_err(|_| failure(Kind::SignedOut, "jeton illisible"))?;
        if secret.origin != origin {
            return Err(failure(Kind::SignedOut, "jeton d'un autre serveur"));
        }
        Ok(Some(secret.token))
    }

    fn signed(&self) -> Result<(String, String)> {
        let server = self.server().ok_or_else(|| failure(Kind::SignedOut, "aucun compte"))?;
        let token = self.token(&server.origin)?.ok_or_else(|| failure(Kind::SignedOut, "compte changé entre-temps"))?;
        Ok((server.origin, token))
    }

    /// Relit le nom et l'avatar.
    pub fn refresh(&self) -> Result<Server> {
        let (origin, token) = self.signed()?;
        let (account, avatar) = self.profile(&origin, &token)?;
        let server = Server { origin, account };
        // Déconnecté entre-temps : ne pas faire revenir le compte.
        if self.server().is_some_and(|s| s.origin == server.origin && s.account.id == server.account.id) {
            self.keep(&server, avatar)?;
        }
        Ok(server)
    }

    /// Dépôts que le compte peut lire, les plus récents devant. Vrai si la liste est coupée.
    pub fn repositories(&self, cancel: &AtomicBool) -> Result<(Vec<Repository>, bool)> {
        let (origin, token) = self.signed()?;
        let mut all: Vec<Repository> = Vec::new();
        let mut cut = true;
        for page in 1..=MAX_PAGES {
            check(cancel).map_err(|_| failure(Kind::Cancelled, "annulé"))?;
            let list = self.get(&origin, &format!("/user/repos?limit={PAGE}&page={page}"), &token)?;
            let list: Vec<Item> = serde_json::from_value(list).map_err(|_| failure(Kind::Other, "dépôts : réponse inattendue"))?;
            // Le serveur peut donner moins que demandé par page : seule une page vide dit la fin.
            if list.is_empty() {
                cut = false;
                break;
            }
            all.extend(list.into_iter().map(|i| i.repository(&origin)));
        }
        all.sort_by_key(|r| std::cmp::Reverse(r.updated));
        Ok((all, cut))
    }

    /// Crée un dépôt privé et vide, au nom du compte.
    pub fn create(&self, name: &str) -> Result<Repository> {
        let (origin, token) = self.signed()?;
        let body = serde_json::json!({ "name": name, "private": true, "auto_init": false });
        let request = self.agent.post(format!("{origin}/api/v1/user/repos")).header("Authorization", format!("Bearer {token}")).header("Content-Type", "application/json");
        let item: Item = serde_json::from_value(self.call(request.send(body.to_string()))?).map_err(|_| failure(Kind::Other, "création : réponse inattendue"))?;
        Ok(item.repository(&origin))
    }

    /// Efface le jeton, le profil et l'avatar de cette machine. Le jeton existe encore sur le serveur,
    /// jusqu'à ce que l'utilisateur le retire sur `tokens_page`.
    pub fn disconnect(&self) -> Result<()> {
        self.vault.delete().map_err(|e| failure(Kind::Vault, e))?;
        self.forget()
    }

    fn forget(&self) -> Result<()> {
        for file in [self.avatar_file(), self.profile_file()] {
            match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(failure(Kind::Other, format!("{} : {e}", file.display()))),
                _ => {}
            }
        }
        Ok(())
    }

    fn keep(&self, server: &Server, avatar: Option<Vec<u8>>) -> Result<()> {
        let fail = |e: std::io::Error| failure(Kind::Other, format!("enregistrement du profil : {e}"));
        if let Some(bytes) = avatar {
            paths::write_atomic(&self.avatar_file(), &bytes).map_err(fail)?;
        }
        let text = serde_json::to_vec_pretty(server).map_err(|e| failure(Kind::Other, e))?;
        paths::write_atomic(&self.profile_file(), &text).map_err(fail)
    }

    fn profile(&self, origin: &str, token: &str) -> Result<(Account, Option<Vec<u8>>)> {
        let value = self.get(origin, "/user", token)?;
        let text = |name: &str| value[name].as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
        let (Some(id), Some(login)) = (value["id"].as_u64(), text("login")) else {
            return Err(failure(Kind::Other, "profil : réponse inattendue"));
        };
        // Sans le jeton, et seulement depuis ce serveur.
        let avatar = value["avatar_url"].as_str().filter(|url| crate::vcs::origin(url).as_deref() == Some(origin)).and_then(|url| {
            let mut answer = self.agent.get(url).call().ok().filter(|a| a.status().is_success())?;
            answer.body_mut().with_config().limit(MAX_AVATAR).read_to_vec().ok()
        });
        Ok((Account { id, login, name: text("full_name") }, avatar))
    }

    fn get(&self, origin: &str, path: &str, token: &str) -> Result<serde_json::Value> {
        self.call(self.agent.get(format!("{origin}/api/v1{path}")).header("Authorization", format!("Bearer {token}")).call())
    }

    fn call(&self, answer: std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<serde_json::Value> {
        let network = |e: ureq::Error| {
            let text = e.to_string();
            let kind = match e {
                _ if text.to_lowercase().contains("certificate") => Kind::Certificate,
                e if is_network(&e) => Kind::Offline,
                _ => Kind::Other,
            };
            failure(kind, text)
        };
        let mut answer = answer.map_err(network)?;
        let status = answer.status().as_u16();
        let kind = match status {
            200..300 => None,
            // Redirection : jamais suivie, le jeton partirait ailleurs.
            300..=399 | 404 | 405 => Some(Kind::Address),
            401 => Some(Kind::SignedOut),
            403 => Some(Kind::Scope),
            409 => Some(Kind::Exists),
            500.. => Some(Kind::Offline),
            _ => Some(Kind::Other),
        };
        if let Some(kind) = kind {
            return Err(failure(kind, format!("serveur : {status}")));
        }
        let text = answer.body_mut().with_config().limit(MAX_ANSWER).read_to_string().map_err(network)?;
        serde_json::from_str(&text).map_err(|_| failure(Kind::Address, "réponse illisible"))
    }
}

#[derive(Deserialize)]
struct Item {
    name: String,
    owner: Owner,
    private: bool,
    updated_at: Option<String>,
    clone_url: String,
}

#[derive(Deserialize)]
struct Owner {
    login: String,
}

impl Item {
    fn repository(self, origin: &str) -> Repository {
        // Un serveur mal réglé annonce une autre adresse que la sienne : le compte n'y servirait pas.
        let address = match self.clone_url.split_once("://").and_then(|(_, rest)| rest.split_once('/')) {
            Some((_, path)) => format!("{origin}/{path}"),
            None => self.clone_url,
        };
        let updated: Option<SystemTime> = self.updated_at.as_deref().and_then(date);
        Repository { name: self.name, owner: self.owner.login, private: self.private, updated, address }
    }
}

fn agent() -> ureq::Agent {
    crate::github::settings(true).max_redirects(0).max_redirects_will_error(false).build().into()
}

#[cfg(test)]
mod tests;
