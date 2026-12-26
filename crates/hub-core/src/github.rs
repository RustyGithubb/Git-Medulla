//! Compte GitHub : connexion par un code saisi dans le navigateur, jeton gardé dans le coffre du
//! système, profil et avatar gardés à côté des réglages. Tout bloque : hors du fil de l'interface.

mod faces;
mod online;
pub(crate) mod vault;

use std::fs::{File, TryLockError};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::{Error, paths};
pub use faces::is_private;
pub use online::Online;
use vault::Vault;

/// Identifiant public de l'OAuth App du Hub. Ce n'est pas un secret.
/// Une GitHub App ne verrait que les dépôts où leur propriétaire l'a installée, pas ceux où l'on est contributeur.
const CLIENT_ID: &str = "Ov23liMjxHnIRWFqND03";
/// `workflow` : sans lui, GitHub refuse d'envoyer un projet dont la compilation automatique a changé.
const SCOPE: &str = "repo workflow offline_access";
/// Adresse de GitHub pour Git.
pub(crate) const ORIGIN: &str = "https://github.com";
/// Page où saisir le code.
pub const CODE_PAGE: &str = "https://github.com/login/device";

/// Un jeton est renouvelé un peu avant sa fin, pour ne pas expirer pendant un échange.
const MARGIN: u64 = 5 * 60;
/// La moitié de la vie d'un jeton.
const LONG: u64 = 4 * 3600;
/// Un autre Hub peut tenir le verrou le temps d'une requête, ou tant que le coffre attend son mot de passe.
const LOCK_WAIT: Duration = Duration::from_secs(45);
const MAX_AVATAR: u64 = 5 * 1024 * 1024;
/// Cent dépôts font moins de 1 Mo.
const MAX_ANSWER: u64 = 8 * 1024 * 1024;
const MAX_PAGES: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Cancelled,
    Offline,
    /// Le code n'a pas été saisi à temps.
    CodeExpired,
    /// L'utilisateur a refusé sur GitHub.
    Refused,
    /// Coffre du système absent ou verrouillé.
    Vault,
    /// Pas de compte, ou session à refaire.
    SignedOut,
    /// L'app n'est pas encore déclarée chez GitHub.
    NotConfigured,
    /// Pas un serveur Forgejo, ou il renvoie ailleurs.
    Address,
    /// Certificat HTTPS non reconnu.
    Certificate,
    /// Le jeton n'a pas les droits nécessaires.
    Scope,
    /// Un dépôt porte déjà ce nom.
    Exists,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: Kind,
    pub error: Error,
}

type Result<T> = std::result::Result<T, Failure>;

/// Le détail ne doit jamais contenir la réponse de GitHub : un jeton peut s'y trouver.
fn failure(kind: Kind, detail: impl std::fmt::Display) -> Failure {
    let message = match kind {
        Kind::Cancelled => "Connexion annulée.",
        Kind::Offline => "GitHub est injoignable. Vérifie ta connexion, puis réessaie.",
        Kind::CodeExpired => "Ce code a expiré. Demande un nouveau code.",
        Kind::Refused => "Tu as refusé l'accès sur GitHub. Recommence si c'était une erreur.",
        Kind::Vault => "Le coffre de mots de passe du système est indisponible. Ouvre-le, puis recommence.",
        Kind::SignedOut => "Reconnecte ton compte GitHub.",
        Kind::NotConfigured => "La connexion à GitHub n'est pas encore disponible dans cette version de Git Medulla.",
        Kind::Exists => "Un dépôt porte déjà ce nom sur ton compte GitHub. Choisis un autre nom, ou colle l'adresse du dépôt.",
        Kind::Address | Kind::Certificate | Kind::Scope | Kind::Other => "La connexion à GitHub a échoué. Copie le détail pour chercher la cause.",
    };
    Failure { kind, error: Error::new(message, detail) }
}

/// Compte connecté, sans aucun secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: u64,
    pub login: String,
    /// Nom affiché, facultatif chez GitHub.
    pub name: Option<String>,
}

impl Account {
    pub fn display_name(&self) -> &str {
        self.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&self.login)
    }

    /// Adresse anonyme de GitHub : la vraie n'est pas exposée dans les versions.
    pub fn private_email(&self) -> String {
        format!("{}+{}@users.noreply.github.com", self.id, self.login)
    }
}

/// Dépôt que le compte peut lire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    pub name: String,
    pub owner: String,
    pub private: bool,
    /// Dernier envoi.
    pub updated: Option<SystemTime>,
    /// Adresse HTTPS.
    pub address: String,
}

/// Code à saisir sur `CODE_PAGE`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub text: String,
    pub expires: Instant,
}

#[derive(Serialize, Deserialize)]
struct Tokens {
    /// App qui l'a donné : après un changement d'app, il faut se reconnecter.
    #[serde(default)]
    client: String,
    access: String,
    /// Absents si GitHub donne un jeton sans fin.
    refresh: Option<String>,
    /// Secondes depuis 1970.
    expires: Option<u64>,
}

pub struct Github {
    agent: ureq::Agent,
    /// Adresses, remplacées dans les tests.
    site: String,
    api: String,
    avatars: String,
    client_id: String,
    /// Dossier des réglages du Hub.
    dir: PathBuf,
    vault: Box<dyn Vault>,
}

impl Github {
    pub fn new() -> crate::Result<Github> {
        let file = paths::config_file()?;
        Ok(Github {
            agent: agent(true),
            site: ORIGIN.into(),
            api: "https://api.github.com".into(),
            avatars: "https://avatars.githubusercontent.com/".into(),
            client_id: CLIENT_ID.into(),
            dir: file.parent().unwrap_or(&file).into(),
            vault: vault::system("github"),
        })
    }

    fn profile_file(&self) -> PathBuf {
        self.dir.join("compte.json")
    }

    /// Image du compte, telle que GitHub l'a donnée. Peut être absente.
    pub fn avatar_file(&self) -> PathBuf {
        self.dir.join("avatar-github")
    }

    /// Dernier profil connu, lu sur le disque. `None` : aucun compte.
    pub fn account(&self) -> Option<Account> {
        serde_json::from_slice(&std::fs::read(self.profile_file()).ok()?).ok()
    }

    /// Demande un code, le montre avec `show`, puis attend l'accord de l'utilisateur sur GitHub.
    pub fn connect(&self, cancel: &AtomicBool, show: impl FnOnce(Code)) -> Result<Account> {
        if self.client_id.is_empty() {
            return Err(failure(Kind::NotConfigured, "identifiant de l'app absent"));
        }
        #[derive(Deserialize)]
        struct Start {
            device_code: String,
            user_code: String,
            expires_in: u64,
            interval: Option<u64>,
        }
        // Un coffre absent se découvre avant de déranger l'utilisateur, pas après son accord.
        self.vault.load().map_err(|e| failure(Kind::Vault, e))?;
        check(cancel)?;
        let start = self.post("/login/device/code", &[("client_id", &self.client_id), ("scope", SCOPE)])?;
        if let Some(e) = error_code(&start) {
            // Entre autres `device_flow_disabled`.
            return Err(failure(Kind::Other, format!("demande du code : {e}")));
        }
        let start: Start = serde_json::from_value(start).map_err(|_| failure(Kind::Other, "demande du code : réponse inattendue"))?;
        let expires = Instant::now() + Duration::from_secs(start.expires_in.min(3600));
        show(Code { text: start.user_code, expires });

        let tokens = self.wait(&start.device_code, start.interval.unwrap_or(5), expires, cancel)?;
        // L'accord ne sert qu'une fois : une coupure passagère ne doit pas le perdre.
        let mut tries = 0;
        let (account, avatar) = loop {
            check(cancel)?;
            match self.profile(&tokens.access) {
                Err(e) if e.kind == Kind::Offline && tries < 5 => tries += 1,
                other => break other?,
            }
            std::thread::sleep(Duration::from_millis(200 << tries));
        };
        let _lock = self.lock(cancel)?;
        check(cancel)?;
        // Le compte précédent disparaît d'abord : jamais son nom avec le jeton d'un autre.
        self.forget()?;
        let kept = self.store(&tokens).and_then(|()| self.keep(&account, avatar));
        if let Err(e) = kept {
            let _ = self.vault.delete();
            let _ = self.forget();
            return Err(e);
        }
        // Annulé pendant l'enregistrement : l'écran est déjà revenu en arrière.
        if let Err(e) = check(cancel) {
            let _ = self.vault.delete();
            let _ = self.forget();
            return Err(e);
        }
        Ok(account)
    }

    /// Interroge GitHub au rythme demandé, jusqu'à la réponse de l'utilisateur.
    fn wait(&self, device_code: &str, mut interval: u64, expires: Instant, cancel: &AtomicBool) -> Result<Tokens> {
        let form = [("client_id", self.client_id.as_str()), ("device_code", device_code), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")];
        loop {
            let next = Instant::now() + Duration::from_secs(interval);
            loop {
                check(cancel)?;
                let now = Instant::now();
                if now >= expires {
                    return Err(failure(Kind::CodeExpired, "expired_token"));
                }
                if now >= next {
                    break;
                }
                std::thread::sleep((next - now).min(Duration::from_millis(50)));
            }
            let answer = match self.post("/login/oauth/access_token", &form) {
                Ok(answer) => answer,
                // Une coupure passagère ne fait pas perdre le code.
                Err(e) if e.kind == Kind::Offline => {
                    interval = interval.max(1);
                    continue;
                }
                Err(e) => return Err(e),
            };
            match error_code(&answer) {
                None => return self.tokens(&answer),
                Some("authorization_pending") => {}
                Some("slow_down") => interval = answer["interval"].as_u64().unwrap_or(interval + 5),
                Some("expired_token") => return Err(failure(Kind::CodeExpired, "expired_token")),
                Some("access_denied") => return Err(failure(Kind::Refused, "access_denied")),
                Some(e) => return Err(failure(Kind::Other, format!("attente de l'accord : {e}"))),
            }
        }
    }

    /// Jeton valable, renouvelé si besoin. À ne jamais écrire ni afficher.
    pub fn token(&self) -> Result<String> {
        self.token_lasting(MARGIN)
    }

    /// Pour un long téléchargement : jeton valable encore `LONG` au moins.
    pub fn long_token(&self) -> Result<String> {
        self.token_lasting(LONG)
    }

    fn token_lasting(&self, margin: u64) -> Result<String> {
        // Un jeton de renouvellement ne sert qu'une fois : un seul Hub à la fois, puis relecture.
        let _lock = self.lock(&AtomicBool::new(false))?;
        let saved = self.vault.load().map_err(|e| failure(Kind::Vault, e))?.ok_or_else(|| failure(Kind::SignedOut, "aucun jeton"))?;
        let old: Tokens = serde_json::from_str(&saved).map_err(|_| failure(Kind::SignedOut, "jeton illisible"))?;
        if old.client != self.client_id {
            return Err(failure(Kind::SignedOut, "jeton d'une ancienne app"));
        }
        if old.expires.is_none_or(|end| end > now() + margin) {
            return Ok(old.access);
        }
        let refresh = old.refresh.ok_or_else(|| failure(Kind::SignedOut, "jeton expiré"))?;
        // GitHub annule l'ancien jeton dès sa réponse : s'assurer avant que le coffre accepte d'écrire.
        self.vault.save(&saved).map_err(|e| failure(Kind::Vault, e))?;
        let answer = self.post("/login/oauth/access_token", &[("client_id", &self.client_id), ("grant_type", "refresh_token"), ("refresh_token", &refresh)])?;
        if let Some(e) = error_code(&answer) {
            let kind = if e == "bad_refresh_token" { Kind::SignedOut } else { Kind::Other };
            return Err(failure(kind, format!("renouvellement : {e}")));
        }
        let new = self.tokens(&answer)?;
        self.store(&new).or_else(|_| self.store(&new))?;
        Ok(new.access)
    }

    /// Relit le nom et l'avatar chez GitHub.
    pub fn refresh(&self) -> Result<Account> {
        let (account, avatar) = self.profile(&self.token()?)?;
        let _lock = self.lock(&AtomicBool::new(false))?;
        // Déconnecté entre-temps : ne pas faire revenir le compte.
        if self.account().is_some_and(|a| a.id == account.id) {
            self.keep(&account, avatar)?;
        }
        Ok(account)
    }

    /// Dépôts du compte, de ses organisations et ceux où il est invité ; les plus récents devant.
    /// Vrai si la liste est coupée.
    pub fn repositories(&self, cancel: &AtomicBool) -> Result<(Vec<Repository>, bool)> {
        const PAGE: usize = 100;
        let token = self.token()?;
        let mut all = Vec::new();
        for page in 1..=MAX_PAGES {
            check(cancel)?;
            let value = self.get(&format!("/user/repos?sort=pushed&per_page={PAGE}&page={page}"), &token)?;
            let items: Vec<Item> = serde_json::from_value(value).map_err(|_| failure(Kind::Other, "dépôts : réponse inattendue"))?;
            let last = items.len() < PAGE;
            all.extend(items.into_iter().map(Item::repository));
            if last {
                return Ok((all, false));
            }
        }
        Ok((all, true))
    }

    /// Crée un dépôt privé et vide, au nom du compte.
    pub fn create(&self, name: &str) -> Result<Repository> {
        let token = self.token()?;
        let body = serde_json::json!({ "name": name, "private": true, "auto_init": false }).to_string();
        let request = self.agent.post(format!("{}/user/repos", self.api)).header("Accept", "application/vnd.github+json").header("X-GitHub-Api-Version", "2022-11-28");
        let answer = request.header("Authorization", format!("Bearer {token}")).header("Content-Type", "application/json").send(body);
        // Le nom est vérifié avant : ce refus dit qu'il est déjà pris.
        if answer.as_ref().is_ok_and(|a| a.status().as_u16() == 422) {
            return Err(failure(Kind::Exists, "GitHub : 422"));
        }
        let item: Item = serde_json::from_value(json(answer)?).map_err(|_| failure(Kind::Other, "création : réponse inattendue"))?;
        Ok(item.repository())
    }

    /// Efface le jeton, le profil et l'avatar de cette machine. L'accord donné chez GitHub reste,
    /// jusqu'à ce que l'utilisateur le retire sur `revoke_page`.
    pub fn disconnect(&self) -> Result<()> {
        let _lock = self.lock(&AtomicBool::new(false))?;
        self.vault.delete().map_err(|e| failure(Kind::Vault, e))?;
        self.forget()
    }

    /// Efface le profil, l'avatar, les images des auteurs et les projets en ligne.
    fn forget(&self) -> Result<()> {
        for dir in [self.faces_dir(), self.online_dir()] {
            match std::fs::remove_dir_all(&dir) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(failure(Kind::Other, format!("{} : {e}", dir.display()))),
                _ => {}
            }
        }
        for file in [self.avatar_file(), self.profile_file()] {
            match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(failure(Kind::Other, format!("{} : {e}", file.display()))),
                _ => {}
            }
        }
        Ok(())
    }

    /// Page où retirer l'accord donné au Hub.
    pub fn revoke_page(&self) -> &'static str {
        "https://github.com/settings/applications"
    }

    /// Libéré en quittant la portée, ou à l'arrêt du programme.
    fn lock(&self, cancel: &AtomicBool) -> Result<File> {
        let path = self.dir.join("compte.lock");
        let open = || {
            std::fs::create_dir_all(&self.dir)?;
            File::options().create(true).truncate(false).write(true).open(&path)
        };
        let fail = |e: std::io::Error| failure(Kind::Other, format!("{} : {e}", path.display()));
        let file = open().map_err(fail)?;
        let end = Instant::now() + LOCK_WAIT;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(TryLockError::Error(e)) => return Err(fail(e)),
                Err(TryLockError::WouldBlock) => {}
            }
            check(cancel)?;
            if Instant::now() >= end {
                return Err(failure(Kind::Vault, "une autre opération attend le coffre"));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn tokens(&self, answer: &serde_json::Value) -> Result<Tokens> {
        let text = |name: &str| answer[name].as_str().map(str::to_owned);
        Ok(Tokens {
            client: self.client_id.clone(),
            access: text("access_token").ok_or_else(|| failure(Kind::Other, "réponse sans jeton"))?,
            refresh: text("refresh_token"),
            expires: answer["expires_in"].as_u64().map(|s| now() + s),
        })
    }

    fn store(&self, tokens: &Tokens) -> Result<()> {
        let text = serde_json::to_string(tokens).map_err(|_| failure(Kind::Other, "jeton non enregistrable"))?;
        self.vault.save(&text).map_err(|e| failure(Kind::Vault, e))
    }

    fn keep(&self, account: &Account, avatar: Option<Vec<u8>>) -> Result<()> {
        let fail = |e: std::io::Error| failure(Kind::Other, format!("enregistrement du profil : {e}"));
        if let Some(bytes) = avatar {
            paths::write_atomic(&self.avatar_file(), &bytes).map_err(fail)?;
        }
        let text = serde_json::to_vec_pretty(account).map_err(|e| failure(Kind::Other, e))?;
        paths::write_atomic(&self.profile_file(), &text).map_err(fail)
    }

    /// Profil et image. Sans image, le Hub montre les initiales.
    fn profile(&self, token: &str) -> Result<(Account, Option<Vec<u8>>)> {
        let value = self.get("/user", token)?;
        let account: Account = serde_json::from_value(value.clone()).map_err(|_| failure(Kind::Other, "profil : réponse inattendue"))?;
        Ok((account, value["avatar_url"].as_str().and_then(|url| self.avatar(url))))
    }

    /// Sans le jeton, et seulement depuis le serveur d'images de GitHub.
    fn avatar(&self, url: &str) -> Option<Vec<u8>> {
        self.image(url).ok().flatten()
    }

    /// `None` : pas d'image à cette adresse. Une erreur : serveur injoignable.
    fn image(&self, url: &str) -> Result<Option<Vec<u8>>> {
        if !url.starts_with(&self.avatars) {
            return Ok(None);
        }
        let url = format!("{url}{}s=256", if url.contains('?') { '&' } else { '?' });
        let mut answer = self.agent.get(url).call().map_err(network)?;
        if !answer.status().is_success() {
            return Ok(None);
        }
        answer.body_mut().with_config().limit(MAX_AVATAR).read_to_vec().map(Some).map_err(network)
    }

    fn get(&self, path: &str, token: &str) -> Result<serde_json::Value> {
        let request = self.agent.get(format!("{}{path}", self.api)).header("Accept", "application/vnd.github+json").header("X-GitHub-Api-Version", "2022-11-28");
        json(request.header("Authorization", format!("Bearer {token}")).call())
    }

    fn post(&self, path: &str, form: &[(&str, &str)]) -> Result<serde_json::Value> {
        json(self.agent.post(format!("{}{path}", self.site)).header("Accept", "application/json").send_form(form.iter().copied()))
    }
}

#[derive(Deserialize)]
struct Item {
    name: String,
    owner: Owner,
    private: bool,
    pushed_at: Option<String>,
    clone_url: String,
}

#[derive(Deserialize)]
struct Owner {
    login: String,
}

impl Item {
    fn repository(self) -> Repository {
        Repository { name: self.name, owner: self.owner.login, private: self.private, updated: self.pushed_at.as_deref().and_then(date), address: self.clone_url }
    }
}

/// Nom de dépôt accepté partout, tiré du nom d'un projet : « Forêt d'hiver » donne « Foret-d-hiver ».
pub fn repository_name(project: &str) -> String {
    let mut name = String::new();
    for c in project.chars() {
        let plain = match c {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => "a",
            'À' | 'Á' | 'Â' | 'Ä' | 'Ã' | 'Å' => "A",
            'é' | 'è' | 'ê' | 'ë' => "e",
            'É' | 'È' | 'Ê' | 'Ë' => "E",
            'î' | 'ï' | 'í' | 'ì' => "i",
            'Î' | 'Ï' | 'Í' | 'Ì' => "I",
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' => "o",
            'Ô' | 'Ö' | 'Ó' | 'Ò' | 'Õ' => "O",
            'ù' | 'û' | 'ü' | 'ú' => "u",
            'Ù' | 'Û' | 'Ü' | 'Ú' => "U",
            'ç' => "c",
            'Ç' => "C",
            'ñ' => "n",
            'œ' => "oe",
            'Œ' => "OE",
            'æ' => "ae",
            'Æ' => "AE",
            _ if c.is_ascii_alphanumeric() || matches!(c, '_' | '.') => {
                name.push(c);
                continue;
            }
            _ if name.ends_with('-') || name.is_empty() => continue,
            _ => "-",
        };
        name += plain;
    }
    name.truncate(100);
    name.trim_matches(['-', '.']).to_owned()
}

/// Vrai si GitHub et Forgejo acceptent ce nom.
pub fn is_repository_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    !name.is_empty()
        && name.len() <= 100
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && !name.starts_with(['.', '-'])
        && !name.ends_with('.')
        && !name.contains("..")
        && ![".git", ".wiki", ".atom", ".rss"].iter().any(|end| lower.ends_with(end))
}

pub(crate) fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) { Err(failure(Kind::Cancelled, "annulé")) } else { Ok(()) }
}

fn agent(https_only: bool) -> ureq::Agent {
    settings(https_only).build().into()
}

pub(crate) fn settings(https_only: bool) -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    use ureq::tls::TlsConfig;
    // Windows : TLS et certificats du système.
    #[cfg(windows)]
    let tls = TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    #[cfg(not(windows))]
    let tls = TlsConfig::builder().build();
    ureq::Agent::config_builder()
        .https_only(https_only)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent("Git-Medulla")
        .tls_config(tls)
}

fn json(answer: std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<serde_json::Value> {
    let mut answer = answer.map_err(network)?;
    let status = answer.status().as_u16();
    match status {
        401 => return Err(failure(Kind::SignedOut, "GitHub : 401")),
        500.. => return Err(failure(Kind::Offline, format!("GitHub : {status}"))),
        _ => {}
    }
    let text = answer.body_mut().with_config().limit(MAX_ANSWER).read_to_string().map_err(network)?;
    // Les erreurs de connexion arrivent avec un code 200 ou 400, et un champ « error ».
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|_| failure(Kind::Other, format!("GitHub : {status}, réponse illisible")))?;
    if status >= 400 && error_code(&value).is_none() {
        return Err(failure(Kind::Other, format!("GitHub : {status}")));
    }
    Ok(value)
}

fn network(e: ureq::Error) -> Failure {
    failure(if is_network(&e) { Kind::Offline } else { Kind::Other }, e)
}

pub(crate) fn is_network(e: &ureq::Error) -> bool {
    use ureq::Error as E;
    matches!(e, E::Io(_) | E::Timeout(_) | E::HostNotFound | E::ConnectionFailed | E::ConnectProxyFailed(_))
}

fn error_code(answer: &serde_json::Value) -> Option<&str> {
    answer["error"].as_str()
}

/// « 2026-12-24T18:02:05Z » chez GitHub, « 2026-12-24T19:02:05+01:00 » chez Forgejo.
pub(crate) fn date(text: &str) -> Option<SystemTime> {
    let (day, time) = text.split_once('T')?;
    // Écart avec le temps universel, en minutes.
    let (time, ahead) = match time.strip_suffix('Z') {
        Some(time) => (time, 0),
        None => {
            let (time, zone) = time.split_at_checked(time.len().checked_sub(6)?)?;
            let (h, min) = zone.get(1..)?.split_once(':')?;
            let minutes = h.parse::<i64>().ok().filter(|h| (0..24).contains(h))? * 60 + min.parse::<i64>().ok().filter(|m| (0..60).contains(m))?;
            (
                time,
                if zone.starts_with('+') {
                    minutes
                } else if zone.starts_with('-') {
                    -minutes
                } else {
                    return None;
                },
            )
        }
    };
    let numbers = |t: &str, by: char| t.split(by).map(|n| n.parse::<u64>().ok()).collect::<Option<Vec<_>>>();
    let [y, m, d] = numbers(day, '-')?[..] else { return None };
    let [h, min, s] = numbers(time, ':')?[..] else { return None };
    if !(1970..=9999).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 23 || min > 59 || s > 60 {
        return None;
    }
    // Années comptées à partir de mars : le jour en plus tombe à la fin.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d - 1 - 719_468;
    let minutes = ((days * 24 + h) * 60 + min).checked_add_signed(-ahead)?;
    Some(UNIX_EPOCH + Duration::from_secs(minutes * 60 + s))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests;
