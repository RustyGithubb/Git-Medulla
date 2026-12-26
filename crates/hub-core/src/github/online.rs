//! Projets Unreal du compte qui ne sont pas sur cette machine, et leur image. Seule la liste des fichiers d'un dépôt
//! est lue, jamais le dépôt entier. Elle est gardée à côté des réglages : un dépôt inchangé n'est pas redemandé.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{Github, Kind, MAX_ANSWER, Repository, Result, check, failure, json, network};
use crate::paths;
use crate::projects::{Project, is_ignored, metadata};

/// Dépôts lus en même temps.
const WORKERS: usize = 6;
const MAX_IMAGE: u64 = 32 * 1024 * 1024;
/// À augmenter quand `find` cherche autrement : les dépôts inchangés sont alors relus.
const RULES: u32 = 2;
/// Une référence de Git LFS est un petit texte.
const LFS: &[u8] = b"version https://git-lfs";
const MAX_REFERENCE: usize = 1024;

/// Projet Unreal d'un dépôt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Online {
    pub name: String,
    pub repository: Repository,
    /// Octets à télécharger. `None` : ses gros fichiers sont rangés à part, leur poids n'est pas connu.
    pub size: Option<u64>,
    /// Images possibles, la meilleure d'abord.
    pictures: Vec<String>,
}

impl Online {
    /// Sans image.
    pub fn new(name: String, repository: Repository, size: Option<u64>) -> Online {
        Online { name, repository, size, pictures: Vec::new() }
    }
}

/// Ce qu'on sait d'un dépôt.
#[derive(Serialize, Deserialize)]
struct Known {
    /// Dernier envoi, en secondes depuis 1970.
    pushed: u64,
    /// Les `RULES` de cette lecture.
    #[serde(default)]
    rules: u32,
    /// `None` : pas un projet Unreal.
    project: Option<Found>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Found {
    /// Chemin du `.uproject` dans le dépôt.
    file: String,
    size: Option<u64>,
    /// Identifiants Git des images.
    pictures: Vec<String>,
}

#[derive(Deserialize)]
struct Tree {
    tree: Vec<Entry>,
    /// Trop de fichiers : la liste est coupée.
    #[serde(default)]
    truncated: bool,
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    #[serde(rename = "type")]
    kind: String,
    sha: String,
    #[serde(default)]
    size: u64,
}

#[derive(Deserialize)]
struct Batch {
    objects: Vec<Object>,
}

#[derive(Deserialize)]
struct Object {
    actions: Option<Actions>,
}

#[derive(Deserialize)]
struct Actions {
    download: Download,
}

#[derive(Deserialize)]
struct Download {
    href: String,
    #[serde(default)]
    header: BTreeMap<String, String>,
}

impl Github {
    pub(super) fn online_dir(&self) -> PathBuf {
        self.dir.join("en-ligne")
    }

    /// Projets Unreal des dépôts du compte, les plus récents devant, sans ceux de `here` : les dossiers des projets de
    /// cette machine. Un dépôt illisible est passé, et sera relu la prochaine fois.
    pub fn online(&self, here: &[PathBuf], cancel: &AtomicBool) -> Result<Vec<Online>> {
        let account = self.account().ok_or_else(|| failure(Kind::SignedOut, "aucun compte"))?;
        let (repositories, _) = self.repositories(cancel)?;
        let token = self.token()?;
        let list = self.online_dir().join("liste.json");
        let mut old: BTreeMap<String, Known> = std::fs::read(&list).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut known = BTreeMap::new();
        let mut todo = Vec::new();
        for r in &repositories {
            // Sans envoi, il est vide.
            let Some(pushed) = pushed(r) else { continue };
            match old.remove(&full(r)) {
                Some(k) => {
                    if k.pushed != pushed || k.rules != RULES {
                        todo.push((full(r), pushed));
                    }
                    // Changé, l'ancien sert tant que le nouveau n'est pas lu.
                    known.insert(full(r), k);
                }
                None => todo.push((full(r), pushed)),
            }
        }
        let (known, stopped) = self.read_all(todo, known, &token, cancel);
        self.keep_list(account.id, &list, &known)?;
        if let Some(f) = stopped {
            return Err(f);
        }
        let here: HashSet<String> = here.iter().filter_map(|dir| crate::vcs::github_repository(dir).ok()?).map(|r| r.to_lowercase()).collect();
        let found = repositories.into_iter().filter_map(|r| {
            let found = known.get(&full(&r))?.project.clone()?;
            let name = Path::new(&found.file).file_stem()?.to_string_lossy().into_owned();
            (!here.contains(&full(&r).to_lowercase())).then_some(Online { name, repository: r, size: found.size, pictures: found.pictures })
        });
        Ok(found.collect())
    }

    /// Lit les dépôts nouveaux ou changés. Une erreur qui les toucherait tous arrête la suite ; le reste est gardé.
    fn read_all(&self, todo: Vec<(String, u64)>, known: BTreeMap<String, Known>, token: &str, cancel: &AtomicBool) -> (BTreeMap<String, Known>, Option<super::Failure>) {
        let (next, known, stopped) = (AtomicUsize::new(0), Mutex::new(known), Mutex::new(None));
        std::thread::scope(|s| {
            for _ in 0..WORKERS.min(todo.len()) {
                s.spawn(|| {
                    while let Some((repository, pushed)) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
                        if stopped.lock().unwrap().is_some() {
                            return;
                        }
                        match check(cancel).and_then(|()| self.project_of(repository, token)) {
                            Ok(project) => _ = known.lock().unwrap().insert(repository.clone(), Known { pushed: *pushed, rules: RULES, project }),
                            Err(f) if f.kind == Kind::Other => {}
                            Err(f) => *stopped.lock().unwrap() = Some(f),
                        }
                    }
                });
            }
        });
        (known.into_inner().unwrap(), stopped.into_inner().unwrap())
    }

    /// Enregistre la liste et retire les images qui ne servent plus. Rien si le compte a changé entre-temps.
    fn keep_list(&self, account: u64, list: &Path, known: &BTreeMap<String, Known>) -> Result<()> {
        let _lock = self.lock(&AtomicBool::new(false))?;
        if self.account().is_none_or(|a| a.id != account) {
            return Err(failure(Kind::SignedOut, "compte changé"));
        }
        // Pas enregistrée : elle sera relue au prochain lancement.
        let _ = serde_json::to_vec(known).map(|text| paths::write_atomic(list, &text));
        let used: HashSet<&str> = known.values().filter_map(|k| k.project.as_ref()).flat_map(|p| p.pictures.iter().map(String::as_str)).collect();
        for entry in std::fs::read_dir(self.online_dir().join("images")).into_iter().flatten().flatten() {
            if !entry.file_name().to_str().is_some_and(|n| used.contains(n)) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        Ok(())
    }

    fn project_of(&self, repository: &str, token: &str) -> Result<Option<Found>> {
        let Some(tree) = self.tree(repository, true, token)? else { return Ok(None) };
        let found = find(&tree.tree);
        if found.is_none() && tree.truncated {
            // Coupée avant le projet, qui est souvent à la racine.
            return Ok(self.tree(repository, false, token)?.and_then(|t| find(&t.tree)).map(|f| Found { size: None, ..f }));
        }
        Ok(found.map(|f| if tree.truncated { Found { size: None, ..f } } else { f }))
    }

    /// Fichiers de la branche principale. `None` : dépôt vide.
    fn tree(&self, repository: &str, whole: bool, token: &str) -> Result<Option<Tree>> {
        let url = format!("{}/repos/{repository}/git/trees/HEAD{}", self.api, if whole { "?recursive=1" } else { "" });
        let answer = allowed(self.api(&url, token).header("Accept", "application/vnd.github+json").call())?;
        match answer.status().as_u16() {
            409 => Ok(None),
            // L'accès peut être donné plus tard : à redemander.
            s @ (403 | 404 | 451) => Err(failure(Kind::Other, format!("fichiers : {s}"))),
            _ => serde_json::from_value(json(Ok(answer))?).map(Some).map_err(|_| failure(Kind::Other, "fichiers : réponse inattendue")),
        }
    }

    fn api(&self, url: &str, token: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
        self.agent.get(url).header("X-GitHub-Api-Version", "2022-11-28").header("Authorization", format!("Bearer {token}"))
    }

    /// Fichier de l'image du projet, téléchargée au premier appel. `None` : il n'en a pas.
    pub fn picture(&self, project: &Online) -> Result<Option<PathBuf>> {
        let account = self.account().ok_or_else(|| failure(Kind::SignedOut, "aucun compte"))?;
        let dir = self.online_dir().join("images");
        let mut token = None;
        for sha in &project.pictures {
            let file = dir.join(sha);
            match file.metadata() {
                // Vide : on sait déjà que cette image n'est pas récupérable.
                Ok(m) if m.len() == 0 => continue,
                Ok(_) => return Ok(Some(file)),
                Err(_) => {}
            }
            let token = match &token {
                Some(t) => t,
                None => token.insert(self.token()?),
            };
            let bytes = match self.blob(&full(&project.repository), sha, token) {
                Ok(bytes) => bytes.unwrap_or_default(),
                Err(f) if f.kind == Kind::Other => continue,
                Err(f) => return Err(f),
            };
            let _lock = self.lock(&AtomicBool::new(false))?;
            if self.account().is_none_or(|a| a.id != account.id) {
                return Err(failure(Kind::SignedOut, "compte changé"));
            }
            paths::write_atomic(&file, &bytes).map_err(|e| failure(Kind::Other, format!("image d'un projet : {e}")))?;
            if !bytes.is_empty() {
                return Ok(Some(file));
            }
        }
        Ok(None)
    }

    /// `None` : cette image ne sera jamais récupérable.
    fn blob(&self, repository: &str, sha: &str, token: &str) -> Result<Option<Vec<u8>>> {
        let request = self.api(&format!("{}/repos/{repository}/git/blobs/{sha}", self.api), token);
        let Some(bytes) = body(request.header("Accept", "application/vnd.github.raw+json").call(), MAX_IMAGE)? else { return Ok(None) };
        match reference(&bytes) {
            Some((oid, size)) => self.large(repository, &oid, size, token),
            None => Ok(Some(bytes)),
        }
    }

    /// Fichier rangé par Git LFS : GitHub dit où le prendre.
    fn large(&self, repository: &str, oid: &str, size: u64, token: &str) -> Result<Option<Vec<u8>>> {
        if size > MAX_IMAGE {
            return Ok(None);
        }
        const TYPE: &str = "application/vnd.git-lfs+json";
        let ask = serde_json::json!({ "operation": "download", "transfers": ["basic"], "objects": [{ "oid": oid, "size": size }] }).to_string();
        let request = self.agent.post(format!("{}/{repository}.git/info/lfs/objects/batch", self.site)).header("Accept", TYPE).header("Content-Type", TYPE);
        let answer = request.header("Authorization", format!("Basic {}", base64(format!("x-access-token:{token}").as_bytes()))).send(ask);
        let Some(text) = body(answer, MAX_ANSWER)? else { return Err(failure(Kind::Other, "gros fichiers : absents")) };
        let batch: Batch = serde_json::from_slice(&text).map_err(|_| failure(Kind::Other, "gros fichiers : réponse inattendue"))?;
        let Some(download) = batch.objects.into_iter().next().and_then(|o| o.actions).map(|a| a.download) else {
            return Err(failure(Kind::Other, "gros fichiers : refusé"));
        };
        // Un autre serveur : il reçoit ce que GitHub a prévu pour lui, jamais notre jeton.
        let request = download.header.iter().fold(self.agent.get(&download.href), |r, (name, value)| r.header(name, value));
        // L'adresse signée ne doit pas finir dans un message.
        let bytes = body(request.call(), MAX_IMAGE).map_err(|f| failure(f.kind, "gros fichier : téléchargement impossible"))?;
        match bytes {
            Some(bytes) if hex(&Sha256::digest(&bytes)) == oid => Ok(Some(bytes)),
            _ => Err(failure(Kind::Other, "gros fichier : absent ou abîmé")),
        }
    }
}

fn full(r: &Repository) -> String {
    format!("{}/{}", r.owner, r.name)
}

fn pushed(r: &Repository) -> Option<u64> {
    r.updated?.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
}

type Answer = std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>;

/// Trop de demandes : une erreur qui arrête tout, car la suite échouerait aussi.
fn allowed(answer: Answer) -> Result<ureq::http::Response<ureq::Body>> {
    let mut answer = answer.map_err(network)?;
    let status = answer.status().as_u16();
    if !matches!(status, 403 | 429) {
        return Ok(answer);
    }
    let head = answer.headers();
    let marked = status == 429 || head.contains_key("retry-after") || head.get("x-ratelimit-remaining").is_some_and(|n| n == "0");
    if marked || answer.body_mut().with_config().limit(MAX_ANSWER).read_to_string().is_ok_and(|t| t.to_lowercase().contains("rate limit")) {
        return Err(failure(Kind::Offline, format!("GitHub : {status}, trop de demandes")));
    }
    Ok(answer)
}

/// Contenu d'une réponse. `None` : absente.
fn body(answer: Answer, limit: u64) -> Result<Option<Vec<u8>>> {
    let mut answer = allowed(answer)?;
    match answer.status().as_u16() {
        500.. => Err(failure(Kind::Offline, format!("GitHub : {}", answer.status().as_u16()))),
        200..300 => answer.body_mut().with_config().limit(limit).read_to_vec().map(Some).map_err(network),
        404 => Ok(None),
        s => Err(failure(Kind::Other, format!("GitHub : {s}"))),
    }
}

/// Projet le plus proche de la racine, son poids et ses images.
fn find(tree: &[Entry]) -> Option<Found> {
    let files = || tree.iter().filter(|e| e.kind == "blob");
    // Les sources du moteur contiennent des modèles de projets.
    if files().any(|e| e.path.to_lowercase().ends_with("engine/build/build.version")) {
        return None;
    }
    let depth = |e: &&Entry| (e.path.matches('/').count(), e.path.clone());
    let kept = |e: &&Entry| {
        let dir = e.path.rsplit_once('/').map_or("", |(dir, _)| dir);
        e.path.to_lowercase().ends_with(".uproject") && !dir.split('/').any(|part| is_ignored(part.as_ref()))
    };
    let file = &files().filter(kept).min_by_key(depth)?.path;
    let project = Project { name: String::new(), file: file.into(), engine_association: None, problem: None };
    // Unreal ne regarde pas les majuscules.
    let by_path: BTreeMap<String, &str> = files().filter(|e| e.size <= MAX_IMAGE).map(|e| (e.path.to_lowercase(), e.sha.as_str())).collect();
    let pictures = metadata::thumbnails(&project, None).into_iter().filter_map(|p| {
        let sha = by_path.get(&p.to_string_lossy().replace('\\', "/").to_lowercase())?;
        // Il sert de nom de fichier.
        (sha.len() >= 40 && sha.bytes().all(|b| b.is_ascii_hexdigit())).then(|| (*sha).to_owned())
    });
    let asset = |e: &Entry| [".uasset", ".umap"].iter().any(|end| e.path.to_lowercase().ends_with(end));
    // Un contenu Unreal si petit n'est qu'une référence de Git LFS.
    let apart = files().any(|e| asset(e) && (1..200).contains(&e.size));
    Some(Found { file: file.clone(), size: (!apart).then(|| files().map(|e| e.size).sum()), pictures: pictures.collect() })
}

/// Empreinte et poids du vrai fichier, si celui-ci n'en est que la référence.
fn reference(bytes: &[u8]) -> Option<(String, u64)> {
    if bytes.len() > MAX_REFERENCE || !bytes.starts_with(LFS) {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let line = |name: &str| text.lines().find_map(|l| l.strip_prefix(name));
    let oid = line("oid sha256:")?;
    (oid.len() == 64 && oid.bytes().all(|b| b.is_ascii_hexdigit())).then_some((oid.to_lowercase(), line("size ")?.parse().ok()?))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for part in bytes.chunks(3) {
        let n = part.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - part.len()));
        for i in 0..4 {
            out.push(if i <= part.len() { SIGNS[(n >> (18 - 6 * i) & 63) as usize].into() } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(files: &[(&str, u64)]) -> Vec<Entry> {
        files.iter().enumerate().map(|(n, (path, size))| Entry { path: (*path).into(), kind: "blob".into(), sha: format!("{n:040x}"), size: *size }).collect()
    }

    #[test]
    fn projet_trouve_dans_un_depot() {
        let found = find(&tree(&[
            ("Jeu/Plugins/Outil/Exemple.uproject", 9),
            ("Jeu/Intermediate/A.uproject", 9),
            ("Jeu/Jeu.uproject", 100),
            ("Jeu/Jeu.png", 5000),
            ("Jeu/content/splash/Splash.bmp", 6000),
            ("Lisez-moi.md", 1),
        ]))
        .unwrap();
        assert_eq!(found.file, "Jeu/Jeu.uproject");
        // L'écran de lancement d'abord, malgré ses minuscules.
        assert_eq!(found.pictures, [format!("{:040x}", 4), format!("{:040x}", 3)]);
        assert_eq!(found.size, Some(11_119));
        assert_eq!(find(&tree(&[("A.uproject", 9), ("Content/Carte.umap", 131)])).unwrap().size, None, "gros fichiers à part");
        let bare = find(&tree(&[("A.uproject", 9), ("Content/SM_Tour.uasset", 5000), ("Docs/Screenshot.png", 50_000)])).unwrap();
        assert!(bare.pictures.is_empty(), "ni une image quelconque, ni un objet");
        assert!(find(&tree(&[("Cargo.toml", 9), ("src/main.rs", 9)])).is_none());
        assert!(find(&tree(&[("Templates/T/T.uproject", 9), ("Engine/Build/Build.version", 9)])).is_none(), "le moteur");
    }

    #[test]
    fn texte_en_base64() {
        for (text, code) in [("", ""), ("a", "YQ=="), ("ab", "YWI="), ("abc", "YWJj"), ("x-access-token:é", "eC1hY2Nlc3MtdG9rZW46w6k=")] {
            assert_eq!(base64(text.as_bytes()), code);
        }
    }
}
