//! Cloner : tout arrive dans un dossier provisoire, renommé à la fin. Un échec ou une annulation ne laisse rien.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use super::git::Git;
use super::operation::{Access, Context, Failure, Kind, Operation, Step, Token};
use crate::Error;

/// Adresse acceptée : HTTPS ou SSH, sans mot de passe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address(String);

impl Address {
    pub fn parse(text: &str) -> crate::Result<Address> {
        let text = text.trim();
        let refused = || Error::new("Seules les adresses HTTPS et SSH sont acceptées.", "adresse refusée");
        let secret = || Error::new("Cette adresse contient un identifiant. Copie l'adresse simple du dépôt, puis réessaie.", "identifiant dans l'adresse");
        // `?private_token=…`
        if text.contains(['?', '#']) {
            return Err(secret());
        }
        if text.is_empty() || text.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(refused());
        }
        let host = if let Some(rest) = text.strip_prefix("https://") {
            let host = rest.split('/').next().unwrap_or_default();
            if host.contains('@') {
                // Elle resterait écrite dans le projet.
                return Err(secret());
            }
            (rest.len() > host.len() + 1).then_some(host)
        } else if let Some(rest) = text.strip_prefix("ssh://") {
            let host = rest.split('/').next().unwrap_or_default();
            if host.rsplit_once('@').is_some_and(|(user, _)| user.contains(':')) {
                return Err(secret());
            }
            (rest.len() > host.len() + 1).then(|| host.rsplit('@').next().unwrap_or_default())
        } else if !text.contains("://") && !text.contains("::") {
            // git@github.com:nom/depot.git ; une seule lettre serait un disque Windows.
            if text.split_once(':').is_some_and(|(h, path)| !h.contains('@') && path.contains('@')) {
                return Err(secret());
            }
            text.split_once(':').filter(|(h, path)| h.len() > 1 && !h.contains(['/', '\\']) && !path.is_empty()).map(|(h, _)| h.rsplit('@').next().unwrap_or_default())
        } else {
            None
        };
        // Un nom qui commence par « - » serait lu comme une option par ssh.
        match host {
            Some(h) if !h.is_empty() && !h.starts_with('-') && !text.starts_with('-') => Ok(Address(text.to_owned())),
            _ => Err(refused()),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Nom de dossier proposé.
    pub fn name(&self) -> &str {
        let path = self.0.trim_end_matches('/');
        let name = path.rsplit(['/', ':']).next().unwrap_or_default();
        name.strip_suffix(".git").unwrap_or(name)
    }
}

/// Serveur d'une adresse HTTPS, écrit d'une seule façon : « https://nas.exemple:8443 ».
/// `None` : autre protocole, identifiant dans l'adresse, ou nom étrange. Un compte n'est confié qu'à ce texte exact.
pub fn origin(address: &str) -> Option<String> {
    let (host, _) = address.strip_prefix("https://")?.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let (name, port) = match host.strip_prefix('[') {
        Some(rest) => {
            let (ip, port) = rest.split_once(']')?;
            ip.parse::<std::net::Ipv6Addr>().ok()?;
            (format!("[{ip}]"), port)
        }
        None => {
            let (name, port) = host.split_at(host.find(':').unwrap_or(host.len()));
            let plain = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'));
            if !plain || name.starts_with(['.', '-']) {
                return None;
            }
            (name.to_owned(), port)
        }
    };
    let port = match port.strip_prefix(':') {
        None if port.is_empty() => None,
        Some(p) if p.bytes().all(|b| b.is_ascii_digit()) => Some(p.parse::<u16>().ok()?).filter(|p| *p != 443),
        _ => return None,
    };
    Some(port.map_or_else(|| format!("https://{name}"), |p| format!("https://{name}:{p}")))
}

/// Nom de fichier ou de dossier accepté partout. Règles de Windows : le projet doit pouvoir y être cloné aussi.
pub(crate) fn is_name(name: &str) -> bool {
    const RESERVED: [&str; 4] = ["con", "prn", "aux", "nul"];
    let stem = name.split('.').next().unwrap_or_default().to_lowercase();
    let port = |p| stem.strip_prefix(p).is_some_and(|n: &str| n.len() == 1 && n.bytes().all(|b| b.is_ascii_digit()));
    !(name.is_empty()
        || name.chars().any(|c| c.is_control() || r#"/\:*?"<>|"#.contains(c))
        || name.starts_with(['.', ' ', '-'])
        || name.ends_with(['.', ' '])
        || name.len() > 100
        || RESERVED.contains(&stem.as_str())
        || port("com")
        || port("lpt"))
}

/// Dossier du futur projet, s'il est libre. Rien n'est créé.
pub fn destination(parent: &Path, name: &str) -> crate::Result<PathBuf> {
    if !is_name(name) {
        return Err(Error::new("Ce nom de dossier n'est pas possible. Choisis des lettres, des chiffres et des tirets.", name));
    }
    if !parent.is_absolute() || !parent.is_dir() {
        return Err(Error::new("Ce dossier n'existe pas. Choisis-en un autre.", parent.display()));
    }
    let dir = parent.join(name);
    if !is_free(&dir).map_err(|e| Error::new("Ce dossier est illisible. Choisis-en un autre.", format!("{} : {e}", dir.display())))? {
        return Err(Error::new("Ce dossier existe déjà et n'est pas vide. Rien n'y sera écrit : choisis un autre nom ou un autre dossier.", dir.display()));
    }
    Ok(dir)
}

fn is_free(dir: &Path) -> io::Result<bool> {
    match std::fs::symlink_metadata(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e),
        Ok(m) if m.is_dir() => Ok(std::fs::read_dir(dir)?.next().is_none()),
        Ok(_) => Ok(false),
    }
}

/// Clone `address` dans `target`, donné par `destination`.
/// `token` est demandé dans le fil de l'opération.
/// `resume` garde les gros fichiers déjà reçus après une coupure, pour l'essai suivant.
pub fn clone(address: &Address, target: &Path, token: Token, resume: &Resume, notify: impl Fn() + Send + 'static) -> Result<Operation<PathBuf>, Failure> {
    let (address, dir, resume) = (address.clone(), target.to_path_buf(), resume.clone());
    Operation::start_new(target, notify, move |context| {
        context.sign_in(address.as_str(), token)?;
        run(context, address.as_str(), &dir, &resume)?;
        Ok(dir)
    })
}

/// Gros fichiers reçus par un clonage coupé. Effacés avec lui, ou quand le Hub se ferme.
#[derive(Clone, Default)]
pub struct Resume(Arc<Mutex<Option<Kept>>>);

struct Kept {
    address: String,
    /// Contient `lfs`, tel que rangé par Git LFS.
    folder: tempfile::TempDir,
}

impl Resume {
    /// Vrai si le prochain essai reprendra ce qui est déjà arrivé.
    pub fn is_some(&self) -> bool {
        self.get().is_some()
    }

    pub fn clear(&self) {
        self.get().take();
    }

    fn get(&self) -> std::sync::MutexGuard<'_, Option<Kept>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn keep(&self, address: &str, folder: tempfile::TempDir, dir: &Path) -> bool {
        let lfs = dir.join(".git/lfs");
        let any = lfs.join("objects").read_dir().is_ok_and(|mut d| d.next().is_some()) || lfs.join("incomplete").read_dir().is_ok_and(|mut d| d.next().is_some());
        if !any || std::fs::rename(&lfs, folder.path().join("lfs")).is_err() || std::fs::remove_dir_all(dir).is_err() {
            return false;
        }
        *self.get() = Some(Kept { address: address.to_owned(), folder });
        true
    }

    /// Remet en place ce qui était arrivé. Git LFS vérifie l'empreinte de chaque fichier avant de s'en servir.
    fn restore(&self, address: &str, dir: &Path) {
        if let Some(kept) = self.get().take()
            && kept.address == address
        {
            let _ = std::fs::rename(kept.folder.path().join("lfs"), dir.join(".git/lfs"));
        }
    }
}

fn disk(target: &Path, e: io::Error) -> Failure {
    Failure::from_io(e, &target.display().to_string())
}

fn run(context: &Context, address: &str, target: &Path, resume: &Resume) -> Result<(), Failure> {
    let (Some(parent), Some(name)) = (target.parent(), target.file_name()) else {
        return Err(Failure::new(Kind::Other, "dossier sans nom"));
    };
    // À côté de la destination : le renommage final ne change pas de disque.
    let temporary = tempfile::Builder::new().prefix(super::TEMPORARY).tempdir_in(parent).map_err(|e| disk(target, e))?;
    // Un niveau de plus : le dossier provisoire est privé, le projet ne doit pas l'être.
    let dir = temporary.path().join(name);
    let kept = resume.is_some();
    let result = fill(context, address, &dir, target, resume);
    // Déjà gardé avant cet essai, et remis en place : à garder encore, quelle que soit la panne.
    let restored = kept && !resume.is_some();
    if let Err(f) = &result
        && (f.kind == Kind::Offline || restored && f.kind != Kind::Cancelled)
        // Un dossier à lui : l'autre est effacé juste après.
        && let Ok(folder) = tempfile::Builder::new().prefix(super::TEMPORARY).tempdir_in(parent)
        && resume.keep(address, folder, &dir)
    {
        let mut f = f.clone();
        f.error.message += " Les gros fichiers déjà arrivés sont gardés : recommence pour continuer.";
        return Err(f);
    }
    // Le ménage aussi peut échouer, par exemple si un antivirus tient un fichier.
    let place = temporary.path().to_path_buf();
    let cleaned = temporary.close();
    result.map_err(|mut f| {
        match cleaned {
            Ok(()) => f.error.message += " Aucun fichier n'est resté.",
            Err(e) => {
                f.error.message += " Un dossier provisoire est resté, tu peux le supprimer : voir le détail.";
                f.error.detail += &format!("\n{} : {e}", place.display());
            }
        }
        f
    })
}

fn fill(context: &Context, address: &str, dir: &Path, target: &Path, resume: &Resume) -> Result<(), Failure> {
    let path = dir.to_str().ok_or_else(|| Failure::new(Kind::Other, "chemin illisible"))?;
    let above = dir.parent().unwrap_or(dir);
    // Windows : gardé dans le projet, pour les autres outils.
    let long: &[&str] = if cfg!(windows) { &["--config=core.longpaths=true"] } else { &[] };
    let options = ["clone", "--progress", "--no-checkout", "--no-recurse-submodules", "--origin=origin", "--template="];
    context.git(above, Access::Outside, &[&options[..], long, &["--", address, path]].concat())?;
    let git = Git::new(dir)?;
    // Dépôt encore vide : rien à mettre en place.
    if git.run_or(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"], 1)?.is_some() {
        secure_lfs(&git, "HEAD")?;
        if uses_lfs(&git, "HEAD")? {
            // Vérifié avant : sans lui, les assets arriveraient vides.
            context.git(dir, Access::Server, &["lfs", "version"])?;
            context.step(Step::ReceivingAssets);
            resume.restore(address, dir);
            context.git(dir, Access::Server, &["lfs", "fetch", "origin", "HEAD"])?;
            // Pour les autres outils : sans ces réglages, un envoi fait ailleurs enregistrerait les assets sans LFS.
            // Dossier précisé, sinon des crochets communs à tous les projets seraient modifiés.
            let hooks = format!("core.hooksPath={path}/.git/hooks");
            git.run(&["-c", &hooks, "lfs", "install", "--local", "--force"])?;
        }
        context.step(Step::Files);
        context.git(dir, Access::Write, &["checkout", "--progress", "--force"])?;
    } else if !git.run(&["for-each-ref", "--count=1", "refs/remotes"])?.is_empty() {
        let e = Error::new(
            "Le serveur n'indique pas la version principale de ce dépôt. Choisis-la dans les réglages du dépôt, sur son site, puis réessaie.",
            "HEAD absent, refs/remotes présent",
        );
        return Err(e.into());
    }
    if !is_free(target).map_err(|e| disk(target, e))? {
        return Err(Failure::new(Kind::Other, format!("{} : le dossier n'est plus libre", target.display())));
    }
    // N'efface qu'un dossier vide ; Windows ne sait pas renommer par-dessus.
    match std::fs::remove_dir(target) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(disk(target, e)),
        _ => {}
    }
    std::fs::rename(dir, target).map_err(|e| disk(target, e))
}

/// `.lfsconfig` choisit le serveur des gros fichiers : la règle HTTPS ou SSH vaut aussi pour lui.
pub(super) fn secure_lfs(git: &Git, version: &str) -> Result<(), Failure> {
    secure_lfs_here(git)?;
    if git.run(&["ls-tree", "--name-only", version, "--", ":(top).lfsconfig"])?.is_empty() {
        return Ok(());
    }
    refuse_plain(git, &["--blob", &format!("{version}:.lfsconfig")])
}

/// Celui du dossier de travail, que Git LFS lit en premier, même jamais enregistré.
pub(super) fn secure_lfs_here(git: &Git) -> Result<(), Failure> {
    let file = super::git::root(git)?.join(".lfsconfig");
    if !file.exists() {
        return Ok(());
    }
    refuse_plain(git, &["--file", file.to_str().ok_or_else(|| Failure::new(Kind::Other, "chemin illisible"))?])
}

fn refuse_plain(git: &Git, from: &[&str]) -> Result<(), Failure> {
    let out = git.run_or(&[&["config"], from, &["--null", "--get-regexp", "url$"]].concat(), 1)?.unwrap_or_default();
    for entry in String::from_utf8_lossy(&out).split('\0').filter(|e| !e.is_empty()) {
        let address = entry.split_once('\n').map_or("", |(_, v)| v).to_lowercase();
        if address.contains("://") && !address.starts_with("https://") && !address.starts_with("ssh://") {
            let e = Error::new("Ce projet range ses gros fichiers sur un serveur non protégé. Seules les adresses HTTPS et SSH sont acceptées.", ".lfsconfig : adresse refusée");
            return Err(e.into());
        }
    }
    Ok(())
}

/// Un `.gitattributes` de la version à installer confie-t-il des fichiers à LFS ?
pub(super) fn uses_lfs(git: &Git, version: &str) -> crate::Result<bool> {
    let args = ["grep", "--quiet", "--fixed-strings", "-e", "filter=lfs", version, "--", ".gitattributes", "**/.gitattributes"];
    Ok(git.run_or(&args, 1)?.is_some())
}

#[cfg(test)]
#[path = "clone_tests.rs"]
mod tests;
