//! Appels à la commande `git`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

use super::{Overview, Place, Status, Version};
use crate::{Error, Result};

/// Réglages imposés à chaque appel :
/// - Windows : chemins de plus de 260 caractères, courants dans un projet Unreal ;
/// - `core.fsmonitor` peut lancer un programme choisi par le dépôt ;
/// - les filtres de LFS écrivent dans `.git/lfs`, même pour une simple lecture d'état. Sans eux,
///   Git croit modifiés des fichiers LFS qui ne le sont pas : `is_same_lfs` fait le tri.
const CONFIG: [&str; 6] = ["core.longpaths=true", "core.fsmonitor=false", "filter.lfs.clean=", "filter.lfs.smudge=", "filter.lfs.process=", "filter.lfs.required=false"];

/// Un dossier de travail, et ce qu'il faut neutraliser pour y lancer Git.
pub(super) struct Git<'a> {
    dir: &'a Path,
    /// Réglages `filter.*` écrits dans le dépôt lui-même : ce sont des programmes, qu'un projet reçu
    /// en archive pourrait faire lancer. Ceux de l'utilisateur, hors du dépôt, restent actifs.
    filters: Vec<String>,
    /// Dossier à ne pas franchir en cherchant le dépôt.
    ceiling: Option<PathBuf>,
}

impl<'a> Git<'a> {
    pub(super) fn new(dir: &'a Path) -> Result<Git<'a>> {
        Git::read(Git { dir, filters: Vec::new(), ceiling: None })
    }

    /// Dans un dossier sans dépôt : celui qui l'entoure, s'il y en a un, n'est pas concerné.
    pub(super) fn outside(dir: &'a Path) -> Result<Git<'a>> {
        Git::read(Git { dir, filters: Vec::new(), ceiling: dir.parent().map(Path::to_path_buf) })
    }

    fn read(mut git: Git<'a>) -> Result<Git<'a>> {
        // Sortie : portée, NUL, clé, saut de ligne, valeur, NUL. Code 1 : aucun filtre.
        let out = git.run_or(&["config", "--show-scope", "--null", "--get-regexp", r"^filter\."], 1)?.unwrap_or_default();
        let fields: Vec<&[u8]> = out.split(|b| *b == 0).collect();
        for [scope, entry] in fields.as_chunks::<2>().0 {
            if matches!(*scope, b"local" | b"worktree") {
                let key = entry.split(|b| *b == b'\n').next().unwrap_or_default();
                git.filters.push(String::from_utf8(key.to_vec()).map_err(|e| failure(format!("nom de filtre illisible : {e}")))?);
            }
        }
        Ok(git)
    }

    pub(super) fn command(&self, args: &[&str]) -> Command {
        let mut c = command(self.dir, args);
        if let Some(dir) = &self.ceiling {
            c.env("GIT_CEILING_DIRECTORIES", dir);
        }
        // Par l'environnement : avec `-c`, un nom de filtre contenant « = » passerait au travers.
        c.env("GIT_CONFIG_COUNT", self.filters.len().to_string());
        for (i, key) in self.filters.iter().enumerate() {
            c.env(format!("GIT_CONFIG_KEY_{i}"), key).env(format!("GIT_CONFIG_VALUE_{i}"), if key.ends_with(".required") { "false" } else { "" });
        }
        c
    }

    /// Avec un chemin, qui peut ne pas être du texte.
    pub(super) fn tracks(&self, path: &Path) -> Result<bool> {
        let mut c = self.command(&["--literal-pathspecs", "ls-files", "-z", "--"]);
        let out = c.arg(path).output().map_err(start_error)?;
        if out.status.success() { Ok(!out.stdout.is_empty()) } else { Err(failure(format!("git ls-files : {}", out.status))) }
    }

    pub(super) fn run(&self, args: &[&str]) -> Result<Vec<u8>> {
        Ok(self.run_or(args, 0)?.unwrap_or_default())
    }

    /// `None` si Git répond par le code `empty`, qui veut dire « rien » pour cette commande.
    pub(super) fn run_or(&self, args: &[&str], empty: i32) -> Result<Option<Vec<u8>>> {
        let out = self.command(args).output().map_err(start_error)?;
        match out.status.code() {
            Some(0) => Ok(Some(out.stdout)),
            Some(code) if code == empty => Ok(None),
            _ => Err(failure(format!("git {} : {} : {}", args[0], out.status, String::from_utf8_lossy(&out.stderr).trim()))),
        }
    }
}

fn command(dir: &Path, args: &[&str]) -> Command {
    let mut c = Command::new("git");
    c.arg("--no-optional-locks");
    for value in CONFIG {
        c.args(["-c", value]);
    }
    c.args(args).current_dir(dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // Aucune écriture, aucune question, aucun réseau (même pour compléter un clone partiel).
    c.envs([("GIT_OPTIONAL_LOCKS", "0"), ("GIT_TERMINAL_PROMPT", "0"), ("GIT_NO_LAZY_FETCH", "1"), ("GIT_ALLOW_PROTOCOL", "none")]);
    // Hub lancé depuis un outil Git : ces variables désigneraient un autre dépôt.
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY", "GIT_PREFIX"] {
        c.env_remove(name);
    }
    #[cfg(windows)]
    {
        // Sans fenêtre de terminal.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut c, CREATE_NO_WINDOW);
    }
    c
}

pub(super) fn start_error(e: io::Error) -> Error {
    if e.kind() == io::ErrorKind::NotFound {
        Error::new("Git est introuvable. Installe Git, puis relance Git Medulla.", e)
    } else {
        Error::new("Git n'a pas pu démarrer. Vérifie son installation.", e)
    }
}

fn failure(detail: impl std::fmt::Display) -> Error {
    Error::new("Git n'a pas pu lire ce dépôt. Copie le détail pour chercher la cause.", detail)
}

/// `None` : le dossier est ignoré par le dépôt qui le contient, donc sans Git de fait.
pub(super) fn status(dir: &Path) -> Result<Option<Status>> {
    let git = Git::new(dir)?;
    if !dir.join(".git").exists() && git.run_or(&["check-ignore", "--", "."], 1)?.is_some() && git.run(&["ls-files", "-z", "--", "."])?.is_empty() {
        return Ok(None);
    }
    let parsed = read(&git, false)?;
    let name = remote(&git)?;
    let server = if name.is_some() { server(&git)? } else { None };
    Ok(Some(Status {
        changed: changes(&git, &parsed, false)? > 0,
        unsent: match &name {
            Some(name) if parsed.has_commit => any(&git, &unknown(name, parsed.detached))?,
            _ => false,
        },
        incoming: match &server {
            Some(server) => any(&git, &news(server, parsed.has_commit))?,
            None => false,
        },
        remote: name.is_some(),
        compared: server.is_some(),
        fetched: if name.is_some() { fetched(&git)? } else { None },
    }))
}

/// Versions d'ici que le serveur `name` n'avait pas au dernier échange.
pub(super) fn unknown(name: &str, detached: bool) -> Vec<String> {
    let mut range = vec!["HEAD".to_owned(), "--not".into(), format!("--remotes={name}")];
    if detached {
        // Version précise récupérée par son étiquette.
        range.push("--tags".into());
    }
    range
}

/// Versions du serveur absentes d'ici.
pub(super) fn news(server: &str, has_commit: bool) -> Vec<String> {
    let mut range = vec![server.to_owned()];
    if has_commit {
        range.extend(["--not".into(), "HEAD".into()]);
    }
    range
}

fn any(git: &Git, range: &[String]) -> Result<bool> {
    let mut args = vec!["rev-list", "--max-count=1"];
    args.extend(range.iter().map(String::as_str));
    Ok(!git.run(&args)?.is_empty())
}

/// Date du fichier que Git réécrit à chaque récupération.
fn fetched(git: &Git) -> Result<Option<SystemTime>> {
    Ok(fetch_head(git)?.and_then(|f| f.metadata().ok()?.modified().ok()))
}

pub(super) fn fetch_head(git: &Git) -> Result<Option<PathBuf>> {
    Ok(Some(git_path(git, "FETCH_HEAD")?))
}

/// Fichier interne du dépôt.
pub(super) fn git_path(git: &Git, name: &str) -> Result<PathBuf> {
    let out = git.run(&["rev-parse", "--git-path", name])?;
    to_path(out.strip_suffix(b"\n").unwrap_or(&out)).map(|p| git.dir.join(p)).ok_or_else(|| failure("chemin du dépôt illisible"))
}

/// Racine de la copie de travail.
pub(super) fn root(git: &Git) -> Result<PathBuf> {
    let out = git.run(&["rev-parse", "--show-toplevel"])?;
    // Seul le saut de ligne final n'appartient pas au chemin.
    to_path(out.strip_suffix(b"\n").unwrap_or(&out)).ok_or_else(|| failure("racine du dépôt illisible"))
}

/// Fichiers modifiés, ajoutés ou supprimés, depuis la racine. `git` doit être à la racine.
pub(super) fn changed_files(git: &Git) -> Result<Vec<PathBuf>> {
    let mut parsed = read(git, true)?;
    let mut objects = Objects::open(git)?;
    for s in std::mem::take(&mut parsed.suspects) {
        if objects.differs(git.dir, &s)? {
            parsed.paths.push(s.path);
        }
    }
    Ok(parsed.paths)
}

/// Changements à envoyer, depuis la racine, triés ; vrai si le fichier est dans la dernière version.
/// Les sous-modules n'en font pas partie.
pub(super) fn pending(git: &Git, root: &Path) -> Result<BTreeMap<PathBuf, bool>> {
    let args = ["status", "--porcelain=v2", "--no-renames", "--untracked-files=all", "--ignore-submodules=all", "-z", "--", "."];
    let out = git.run(&args)?;
    let mut objects = Objects::open(git)?;
    let mut all = BTreeMap::new();
    for entry in out.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        let odd = || failure("réponse de git status inattendue");
        if let Some(path) = entry.strip_prefix(b"? ") {
            // Finit par « / » : un autre dépôt, que Git n'enregistrerait pas.
            if !path.ends_with(b"/") {
                all.entry(to_path(path).ok_or_else(odd)?).or_insert(false);
            }
            continue;
        }
        // 1 XY sous-module mH mI mW hH hI chemin
        let fields: Vec<&[u8]> = entry.splitn(9, |b| *b == b' ').collect();
        let [b"1", xy, sub, _, mode_index, mode_disk, head, object, path] = fields[..] else { return Err(odd()) };
        let path = to_path(path).ok_or_else(odd)?;
        if sub.starts_with(b"S") {
            continue;
        }
        if xy == b".M" && mode_index == mode_disk {
            let s = Suspect { object: String::from_utf8_lossy(object).into_owned(), path: path.clone() };
            if !objects.differs(root, &s)? {
                continue;
            }
        }
        all.insert(path, head.iter().any(|b| *b != b'0'));
    }
    Ok(all)
}

/// Voir `vcs::unsent_files`.
pub(super) fn unsent_files(dir: &Path, folder: &str) -> Result<HashSet<PathBuf>> {
    let git = Git::new(dir)?;
    let mut found = git.run(&["ls-files", "--others", "-z", "--", folder])?;
    match server(&git)? {
        Some(server) => found.extend(git.run(&["diff", "--name-only", "--no-ext-diff", "--no-textconv", "--no-renames", "--relative", "-z", &server, "--", folder])?),
        // Rien sur le serveur : tout reste à envoyer.
        None => found.extend(git.run(&["ls-files", "-z", "--", folder])?),
    }
    Ok(found.split(|b| *b == 0).filter_map(to_path).filter_map(|p| Some(p.strip_prefix(folder).ok()?.to_owned())).collect())
}

/// Voir `vcs::changed_on_server`.
pub(super) fn changed_on_server(dir: &Path, file: &Path) -> Result<bool> {
    let git = Git::new(dir)?;
    let (Some(server), Some(file)) = (server(&git)?, file.strip_prefix(dir).ok().and_then(Path::to_str)) else { return Ok(false) };
    if line(&git, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?.is_none() {
        return Ok(false);
    }
    // Nom pris tel quel : `*` ou `[` n'y cherchent rien d'autre.
    let file = format!(":(literal){file}");
    Ok(!git.run(&["diff", "--name-only", "--no-ext-diff", "--no-textconv", "--no-renames", "-z", &format!("HEAD...{server}"), "--", &file])?.is_empty())
}

/// Fichiers de la dernière version que `wanted` retient, enregistrés sans LFS. Triés.
pub(super) fn without_lfs(git: &Git, wanted: impl Fn(&Path) -> bool) -> Result<Vec<PathBuf>> {
    if line(git, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?.is_none() {
        return Ok(Vec::new());
    }
    let mut objects = Objects::open(git)?;
    let mut list = Vec::new();
    for (path, entry) in entries(git, "HEAD")?.into_iter().filter(|(p, e)| wanted(p) && e.starts_with("100")) {
        let object = entry.split_once(' ').map_or("", |(_, o)| o);
        if objects.pointer(object).map_err(|e| failure(format!("git cat-file : {e}")))?.is_none() {
            list.push(path);
        }
    }
    list.sort();
    Ok(list)
}

/// Ce fichier est-il confié à LFS par les `.gitattributes` présents ?
pub(super) fn is_lfs(root: &Path, path: &Path) -> Result<bool> {
    let git = Git::new(root)?;
    let mut c = git.command(&["check-attr", "-z", "filter", "--"]);
    let out = c.arg(path).output().map_err(start_error)?;
    if out.status.success() { Ok(out.stdout.split(|b| *b == 0).nth(2) == Some(b"lfs")) } else { Err(failure(format!("git check-attr : {}", out.status))) }
}

/// Fichiers suivis mais que Git ne compare plus au disque.
pub(super) fn unwatched(git: &Git) -> Result<Vec<PathBuf>> {
    let out = git.run(&["ls-files", "-v", "-z"])?;
    // Une lettre, une espace, le chemin. Minuscule ou S : ignoré à la demande de l'utilisateur.
    let hidden = |e: &&[u8]| e.first().is_some_and(|t| t.is_ascii_lowercase() || *t == b'S');
    Ok(out.split(|b| *b == 0).filter(hidden).filter_map(|e| to_path(e.get(2..)?)).collect())
}

/// Taille de chaque fichier d'une version ; pour LFS, celle du vrai fichier.
pub(super) fn sizes(git: &Git, version: &str) -> Result<HashMap<PathBuf, u64>> {
    let out = git.run(&["ls-tree", "-r", "-l", "-z", version])?;
    let mut objects = Objects::open(git)?;
    let mut all = HashMap::new();
    for entry in out.split(|b| *b == 0) {
        // mode, sorte, identifiant, taille, tabulation, chemin
        let Some(tab) = entry.iter().position(|b| *b == b'\t') else { continue };
        let head = String::from_utf8_lossy(&entry[..tab]);
        let fields: Vec<&str> = head.split_whitespace().collect();
        let ([_, "blob", object, size], Some(path)) = (&fields[..], to_path(&entry[tab + 1..])) else { continue };
        let mut size: u64 = size.parse().unwrap_or(0);
        if (100..200).contains(&size)
            && let Some(p) = objects.pointer(object).map_err(|e| failure(format!("git cat-file : {e}")))?
        {
            size = p.size;
        }
        all.insert(path, size);
    }
    Ok(all)
}

/// Chemin → « mode identifiant » de chaque fichier d'une version.
pub(super) fn entries(git: &Git, version: &str) -> Result<HashMap<PathBuf, String>> {
    let out = git.run(&["ls-tree", "-r", "-z", version])?;
    let mut all = HashMap::new();
    for entry in out.split(|b| *b == 0) {
        let Some(tab) = entry.iter().position(|b| *b == b'\t') else { continue };
        let head = String::from_utf8_lossy(&entry[..tab]);
        if let ([mode, _, object], Some(path)) = (&head.split(' ').collect::<Vec<_>>()[..], to_path(&entry[tab + 1..])) {
            all.insert(path, format!("{mode} {object}"));
        }
    }
    Ok(all)
}

/// Dernière version de `of`, absente de `not`, qui change `path`.
pub(super) fn last(git: &Git, of: &str, not: &str, path: &Path) -> Result<Option<Version>> {
    let mut c = git.command(&["--literal-pathspecs", "log", "-z", "--no-show-signature", "--encoding=UTF-8", FORMAT, "--max-count=1", of, "--not", not, "--"]);
    let out = c.arg(path).output().map_err(start_error)?;
    if out.status.success() { Ok(versions(&out.stdout, Place::Both).pop()) } else { Err(failure(format!("git log : {}", out.status))) }
}

/// Contenu enregistré de `path` : pour LFS, le pointeur. `None` : absent de cette version.
pub(super) fn content(git: &Git, version: &str, path: &Path) -> Result<Option<Vec<u8>>> {
    let entries = entries(git, version)?;
    let Some((_, object)) = entries.get(path).and_then(|e| e.split_once(' ')) else { return Ok(None) };
    Objects::open(git)?.blob(object).map(Some).map_err(|e| failure(format!("git cat-file : {e}")))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Origin {
    /// Exactement celui de la version.
    Git,
    /// Son début, ou d'autres fins de ligne : écriture coupée, ou travail qui y ressemble.
    Partial,
    /// Tout le reste.
    User,
}

/// Reconnaît les fichiers que Git a écrits, en tout ou en partie, en mettant en place une version.
pub(super) struct Written {
    objects: Objects,
    /// Chemin → identifiant du contenu.
    entries: HashMap<PathBuf, String>,
    /// Gros fichiers déjà téléchargés.
    assets: PathBuf,
}

impl Written {
    pub(super) fn open(git: &Git, version: &str) -> Result<Written> {
        let out = git.run(&["ls-tree", "-r", "-z", version])?;
        let mut entries = HashMap::new();
        for entry in out.split(|b| *b == 0) {
            let Some(tab) = entry.iter().position(|b| *b == b'\t') else { continue };
            let head = String::from_utf8_lossy(&entry[..tab]);
            if let ([_, "blob", object], Some(path)) = (&head.split(' ').collect::<Vec<_>>()[..], to_path(&entry[tab + 1..])) {
                entries.insert(path, (*object).to_owned());
            }
        }
        Ok(Written { objects: Objects::open(git)?, entries, assets: git_path(git, "lfs/objects")? })
    }

    /// D'où vient le fichier présent à cet endroit ?
    pub(super) fn origin(&mut self, root: &Path, path: &Path) -> Result<Origin> {
        let Some(object) = self.entries.get(path) else { return Ok(Origin::User) };
        let wanted = self.objects.blob(object).map_err(|e| failure(format!("git cat-file : {e}")))?;
        let file = root.join(path);
        let Ok(kind) = file.symlink_metadata() else { return Ok(Origin::User) };
        if kind.is_symlink() {
            let same = std::fs::read_link(&file).is_ok_and(|to| from_path(&to) == wanted);
            return Ok(if same { Origin::Git } else { Origin::User });
        }
        if !kind.is_file() {
            return Ok(Origin::User);
        }
        if let Some(p) = Pointer::parse(&wanted)
            && p.sha256.len() == 64
            && p.sha256.is_ascii()
        {
            let asset = self.assets.join(&p.sha256[..2]).join(&p.sha256[2..4]).join(&p.sha256);
            if is_same_lfs(&file, &p).unwrap_or(false) {
                return Ok(Origin::Git);
            }
            if std::fs::File::open(asset).is_ok_and(|a| is_start(&file, a).unwrap_or(false)) {
                return Ok(Origin::Partial);
            }
        }
        // Un fichier plus gros que le contenu attendu, fins de ligne comprises, n'en est pas le début.
        if kind.len() > 2 * wanted.len() as u64 {
            return Ok(Origin::User);
        }
        let Ok(there) = std::fs::read(&file) else { return Ok(Origin::User) };
        if there == wanted {
            return Ok(Origin::Git);
        }
        // Sous Windows, Git peut écrire les textes avec d'autres fins de ligne.
        let plain = |c: &[u8]| c.iter().copied().filter(|b| *b != b'\r').collect::<Vec<u8>>();
        let start = wanted.starts_with(&there) || (!wanted.contains(&0) && plain(&wanted).starts_with(&plain(&there)));
        Ok(if start { Origin::Partial } else { Origin::User })
    }
}

/// Le contenu de `file` est-il le début de `whole` ?
pub(super) fn is_start(file: &Path, whole: std::fs::File) -> io::Result<bool> {
    let mut left = std::fs::metadata(file)?.len();
    if left > whole.metadata()?.len() {
        return Ok(false);
    }
    let (mut a, mut b) = (BufReader::new(std::fs::File::open(file)?), BufReader::new(whole));
    let (mut x, mut y) = (vec![0; 1 << 16], vec![0; 1 << 16]);
    while left > 0 {
        let n = left.min(x.len() as u64) as usize;
        a.read_exact(&mut x[..n])?;
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
        left -= n as u64;
    }
    Ok(true)
}

/// `all` : chaque fichier nouveau est listé, au lieu du seul dossier qui le contient.
fn read(git: &Git, all: bool) -> Result<Parsed> {
    let untracked = if all { "--untracked-files=all" } else { "--untracked-files=normal" };
    // `dirty` : Git n'entre pas dans les sous-modules, où ses protections ne suivraient pas.
    let args = ["status", "--porcelain=v2", "--branch", "--no-ahead-behind", untracked, "--ignore-submodules=dirty", "-z", "--", "."];
    parse(&git.run(&args)?).ok_or_else(|| failure("réponse de git status inattendue"))
}

/// Nombre de fichiers changés ; sans `all`, s'arrête au premier.
fn changes(git: &Git, parsed: &Parsed, all: bool) -> Result<usize> {
    let mut n = parsed.changed;
    if n > 0 && !all {
        return Ok(n);
    }
    let root = root(git)?;
    n += really_changed(git, &root, &parsed.suspects, all)?;
    if n > 0 && !all || !root.join(".gitmodules").exists() {
        return Ok(n);
    }
    // Sous-modules : chacun est lu comme un dépôt à part.
    let list = git.run(&["ls-files", "--stage", "--full-name", "-z", "--", "."])?;
    for entry in list.split(|b| *b == 0).filter(|e| e.starts_with(b"160000 ")) {
        // mode identifiant étape, tabulation, chemin
        let path = entry.iter().position(|b| *b == b'\t').and_then(|t| to_path(&entry[t + 1..])).ok_or_else(|| failure("sous-module illisible"))?;
        // Déjà compté : il pointe sur une autre version.
        if parsed.modules.contains(&path) {
            continue;
        }
        let dir = root.join(path);
        // Pas encore récupéré : rien à lire.
        if dir.join(".git").exists() {
            let sub = Git::new(&dir)?;
            if changes(&sub, &read(&sub, false)?, false)? > 0 {
                n += 1;
                if !all {
                    return Ok(n);
                }
            }
        }
    }
    Ok(n)
}

/// Versions lues au plus, de chaque côté.
const LISTED: usize = 30;

/// Comptes exacts et dernières versions. `None` : comme pour `status`.
pub(super) fn overview(dir: &Path) -> Result<Option<Overview>> {
    let Some(status) = status(dir)? else { return Ok(None) };
    let git = Git::new(dir)?;
    let parsed = read(&git, true)?;
    let mut o = Overview {
        changed: changes(&git, &parsed, true)?,
        remote: status.remote,
        compared: status.compared,
        fetched: status.fetched,
        interrupted: super::receive::interrupted(&git)?,
        branches: super::branches::list(&git)?,
        ..Default::default()
    };
    let name = remote(&git)?;
    if let Some(name) = &name {
        let address = git.run(&["remote", "get-url", "--", name])?;
        o.origin = super::origin(String::from_utf8_lossy(&address).trim());
        o.empty_server = git.run(&["for-each-ref", "--count=1", &format!("refs/remotes/{name}")])?.is_empty();
        if let Some(server) = server(&git)? {
            let range = news(&server, parsed.has_commit);
            o.incoming = count(&git, &range)?;
            o.versions = log(&git, &range, Place::Server)?;
        }
    }
    if parsed.has_commit {
        let mut local = Vec::new();
        if let Some(name) = &name {
            let range = unknown(name, parsed.detached);
            o.unsent = count(&git, &range)?;
            local = log(&git, &range, Place::Local)?;
        }
        for v in log(&git, &["HEAD".to_owned()], Place::Both)? {
            let place = if local.iter().any(|l| l.id == v.id) { Place::Local } else { Place::Both };
            o.versions.push(Version { place, ..v });
        }
    }
    Ok(Some(o))
}

/// « propriétaire/dépôt », si le serveur du projet est GitHub.
pub(super) fn github_repository(dir: &Path) -> Result<Option<String>> {
    let git = Git::new(dir)?;
    let Some(name) = remote(&git)? else { return Ok(None) };
    let address = git.run(&["remote", "get-url", "--", &name])?;
    Ok(on_github(String::from_utf8_lossy(&address).trim()))
}

fn on_github(address: &str) -> Option<String> {
    // Un nom d'utilisateur peut précéder le serveur, et les majuscules de celui-ci ne comptent pas.
    let (start, path) = match address.split_once("://") {
        Some((scheme, rest)) if ["https", "ssh"].iter().any(|s| scheme.eq_ignore_ascii_case(s)) => rest.split_once('/')?,
        Some(_) => return None,
        None => address.split_once(':').filter(|(start, _)| start.contains('@'))?,
    };
    if !start.rsplit('@').next()?.eq_ignore_ascii_case("github.com") {
        return None;
    }
    let path = path.trim_end_matches('/');
    let (owner, name) = path.strip_suffix(".git").unwrap_or(path).split_once('/')?;
    // Ce texte entre dans l'adresse d'une demande.
    let plain = |t: &str| !t.is_empty() && !t.starts_with('.') && t.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    (plain(owner) && plain(name)).then(|| format!("{owner}/{name}"))
}

fn count(git: &Git, range: &[String]) -> Result<usize> {
    let mut args = vec!["rev-list", "--count"];
    args.extend(range.iter().map(String::as_str));
    let out = git.run(&args)?;
    std::str::from_utf8(&out).ok().and_then(|n| n.trim().parse().ok()).ok_or_else(|| failure("réponse de git rev-list inattendue"))
}

fn log(git: &Git, range: &[String], place: Place) -> Result<Vec<Version>> {
    let max = format!("--max-count={LISTED}");
    // Vérifier une signature lancerait un programme que le dépôt peut choisir.
    let mut args = vec!["log", "-z", "--no-show-signature", "--encoding=UTF-8", FORMAT, &max];
    args.extend(range.iter().map(String::as_str));
    args.push("--");
    Ok(versions(&git.run(&args)?, place))
}

const FORMAT: &str = "--format=tformat:%H%x00%an%x00%ae%x00%at%x00%s";

fn versions(out: &[u8], place: Place) -> Vec<Version> {
    let fields: Vec<&[u8]> = out.split(|b| *b == 0).collect();
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let version = |[id, author, email, date, message]: &[&[u8]; 5]| {
        // Une date d'avant 1970 est ramenée à 1970.
        let date = text(date).parse::<i64>().map_or(0, |s| s.max(0) as u64);
        Version { id: text(id), author: text(author), email: text(email), message: text(message), date: SystemTime::UNIX_EPOCH + Duration::from_secs(date), place }
    };
    fields.as_chunks::<5>().0.iter().map(version).collect()
}

pub(super) fn line(git: &Git, args: &[&str]) -> Result<Option<String>> {
    let out = git.run_or(args, 1)?.unwrap_or_default();
    Ok(String::from_utf8(out).ok().map(|s| s.trim_end().to_owned()).filter(|s| !s.is_empty()))
}

/// Serveur de la copie de travail : celui de la branche suivie, sinon `origin`, sinon le premier.
pub(super) fn remote(git: &Git) -> Result<Option<String>> {
    let out = git.run(&["remote"])?;
    let names: Vec<&str> = std::str::from_utf8(&out).map_err(|e| failure(format!("nom de serveur illisible : {e}")))?.lines().collect();
    let mut chosen = None;
    if let Some(branch) = line(git, &["symbolic-ref", "--quiet", "--short", "HEAD"])? {
        // Peut aussi être une adresse ou « . » : seul un serveur déclaré est retenu.
        chosen = line(git, &["config", "--get", &format!("branch.{branch}.remote")])?.filter(|r| names.contains(&r.as_str()));
    }
    Ok(chosen.or_else(|| names.iter().find(|n| **n == "origin").or(names.first()).map(|n| (*n).to_owned())))
}

/// Ce que le serveur a pour la copie de travail, d'après le dernier échange.
pub(super) fn server(git: &Git) -> Result<Option<String>> {
    let Some(branch) = line(git, &["symbolic-ref", "--quiet", "HEAD"])? else { return Ok(None) };
    let upstream = line(git, &["for-each-ref", "--format=%(upstream)", &branch])?.filter(|u| u.starts_with("refs/remotes/"));
    let name = match upstream {
        Some(name) => name,
        // Jamais reliée au serveur : celle du même nom.
        None => match remote(git)? {
            Some(r) => format!("refs/remotes/{r}/{}", branch.trim_start_matches("refs/heads/")),
            None => return Ok(None),
        },
    };
    line(git, &["rev-parse", "--verify", "--quiet", &format!("{name}^{{commit}}")])
}

#[derive(Debug, Default, PartialEq)]
struct Parsed {
    /// Changements certains.
    changed: usize,
    /// Sous-modules parmi eux.
    modules: Vec<PathBuf>,
    /// Chemin de chaque changement certain.
    paths: Vec<PathBuf>,
    /// Contenus que Git croit modifiés, à vérifier pour LFS.
    suspects: Vec<Suspect>,
    /// Aucune branche : une version précise a été choisie.
    detached: bool,
    has_commit: bool,
}

#[derive(Debug, PartialEq)]
struct Suspect {
    /// Identifiant du contenu enregistré.
    object: String,
    /// Chemin depuis la racine du dépôt.
    path: PathBuf,
}

/// Lit la réponse de `git status --porcelain=v2 --branch -z`. `None` : format inattendu.
fn parse(out: &[u8]) -> Option<Parsed> {
    let mut parsed = Parsed::default();
    let mut entries = out.split(|b| *b == 0).filter(|e| !e.is_empty());
    while let Some(entry) = entries.next() {
        match entry[0] {
            b'#' => {
                let line = std::str::from_utf8(entry).ok()?;
                if let Some(oid) = line.strip_prefix("# branch.oid ") {
                    parsed.has_commit = oid != "(initial)";
                } else if line == "# branch.head (detached)" {
                    parsed.detached = true;
                }
            }
            b'1' => {
                // 1 XY sous-module mH mI mW hH hI chemin
                let fields: Vec<&[u8]> = entry.splitn(9, |b| *b == b' ').collect();
                let [_, xy, sub, _, mode_index, mode_disk, _, object, path] = fields[..] else { return None };
                if xy == b".M" && sub == b"N..." && mode_index == mode_disk {
                    parsed.suspects.push(Suspect { object: std::str::from_utf8(object).ok()?.to_owned(), path: to_path(path)? });
                } else {
                    parsed.changed += 1;
                    parsed.paths.push(to_path(path)?);
                    if sub.starts_with(b"S") {
                        parsed.modules.push(to_path(path)?);
                    }
                }
            }
            b'2' => {
                // Renommé : l'ancien chemin suit.
                let old = entries.next()?;
                let path = entry.splitn(10, |b| *b == b' ').nth(9)?;
                parsed.paths.extend([to_path(old)?, to_path(path)?]);
                parsed.changed += 1;
            }
            b'u' | b'?' => {
                let path = entry.splitn(if entry[0] == b'u' { 11 } else { 2 }, |b| *b == b' ').last()?;
                parsed.paths.push(to_path(path)?);
                parsed.changed += 1;
            }
            _ => return None,
        }
    }
    Some(parsed)
}

#[cfg(unix)]
pub(super) fn from_path(path: &Path) -> Vec<u8> {
    std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec()
}

#[cfg(not(unix))]
pub(super) fn from_path(path: &Path) -> Vec<u8> {
    path.to_string_lossy().replace('\\', "/").into_bytes()
}

#[cfg(unix)]
pub(super) fn to_path(bytes: &[u8]) -> Option<PathBuf> {
    Some(std::os::unix::ffi::OsStrExt::from_bytes(bytes)).map(|s: &OsStr| s.into())
}

#[cfg(not(unix))]
pub(super) fn to_path(bytes: &[u8]) -> Option<PathBuf> {
    Some(OsStr::new(std::str::from_utf8(bytes).ok()?).into())
}

/// Nombre de fichiers dont le contenu a réellement changé ; sans `all`, s'arrête au premier.
fn really_changed(git: &Git, root: &Path, suspects: &[Suspect], all: bool) -> Result<usize> {
    if suspects.is_empty() {
        return Ok(0);
    }
    let mut n = 0;
    let mut objects = Objects::open(git)?;
    for s in suspects {
        if objects.differs(root, s)? {
            n += 1;
            if !all {
                break;
            }
        }
    }
    Ok(n)
}

/// Ce que Git enregistre à la place d'un fichier LFS.
#[derive(Debug, PartialEq)]
struct Pointer {
    sha256: String,
    size: u64,
}

impl Pointer {
    fn parse(text: &[u8]) -> Option<Pointer> {
        let text = std::str::from_utf8(text).ok()?;
        text.strip_prefix("version https://git-lfs.github.com/spec/v1\n")?;
        let field = |name: &str| text.lines().find_map(|l| l.strip_prefix(name));
        Some(Pointer { sha256: field("oid sha256:")?.to_owned(), size: field("size ")?.parse().ok()? })
    }
}

/// Le fichier est-il celui que décrit le pointeur ? La taille d'abord : elle suffit presque toujours.
fn is_same_lfs(file: &Path, pointer: &Pointer) -> io::Result<bool> {
    let mut file = std::fs::File::open(file)?;
    if file.metadata()?.len() != pointer.size {
        return Ok(false);
    }
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()) == pointer.sha256)
}

/// `git cat-file --batch` : un seul processus pour lire plusieurs contenus.
struct Objects {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Objects {
    fn open(git: &Git) -> Result<Objects> {
        let mut child = git.command(&["cat-file", "--batch"]).stdin(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(start_error)?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else { return Err(failure("git cat-file : tube absent")) };
        Ok(Objects { child, input, output: BufReader::new(output) })
    }

    /// Le fichier diffère-t-il vraiment du contenu enregistré ?
    fn differs(&mut self, root: &Path, s: &Suspect) -> Result<bool> {
        let pointer = self.pointer(&s.object).map_err(|e| failure(format!("git cat-file : {e}")))?;
        // Fichier illisible, par exemple tenu par Unreal : il compte comme modifié, comme pour Git.
        Ok(!pointer.is_some_and(|p| is_same_lfs(&root.join(&s.path), &p).unwrap_or(false)))
    }

    fn blob(&mut self, object: &str) -> io::Result<Vec<u8>> {
        let size = self.ask(object)?;
        let mut content = vec![0; size as usize + 1];
        self.output.read_exact(&mut content)?;
        content.pop();
        Ok(content)
    }

    /// Taille du contenu, qui suit dans `output` avec un saut de ligne.
    fn ask(&mut self, object: &str) -> io::Result<u64> {
        writeln!(self.input, "{object}")?;
        self.input.flush()?;
        // « <identifiant> blob <taille> »
        let mut header = String::new();
        self.output.read_line(&mut header)?;
        header.trim_end().rsplit(' ').next().and_then(|n| n.parse().ok()).ok_or_else(|| io::Error::other(format!("réponse inattendue : {header:?}")))
    }

    /// `None` : ce contenu n'est pas un pointeur LFS, le fichier a donc vraiment changé.
    fn pointer(&mut self, object: &str) -> io::Result<Option<Pointer>> {
        // Un pointeur fait moins de 1024 octets, d'après la spécification de LFS.
        const MAX: u64 = 1024;
        let size = self.ask(object)?;
        if size >= MAX {
            // Lu jusqu'au bout : une autre demande peut suivre.
            io::copy(&mut self.output.by_ref().take(size + 1), &mut io::sink())?;
            return Ok(None);
        }
        let mut content = vec![0; size as usize + 1];
        self.output.read_exact(&mut content)?;
        Ok(Pointer::parse(&content))
    }
}

impl Drop for Objects {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depot_sur_github() {
        for a in [
            "https://github.com/zoe/Jeu.git",
            "https://github.com/zoe/Jeu",
            "git@github.com:zoe/Jeu.git",
            "ssh://git@github.com/zoe/Jeu.git/",
            "https://zoe@GitHub.com/zoe/Jeu.git",
        ] {
            assert_eq!(on_github(a).as_deref(), Some("zoe/Jeu"), "{a}");
        }
        for a in [
            "https://github.com.mechant.example/zoe/Jeu",
            "https://nas.example/zoe/Jeu",
            "https://github.com@nas.example/zoe/Jeu",
            "http://github.com/zoe/Jeu",
            "https://github.com/zoe",
            "https://github.com/zoe/../user",
            "https://github.com/zoe/Jeu?a",
        ] {
            assert_eq!(on_github(a), None, "{a}");
        }
    }

    #[test]
    fn reponse_de_git_status() {
        let out =
            b"# branch.oid abc\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -3\x001 .M N... 100644 100644 100644 aa bb Content/For\xc3\xaat d'hiver.uasset\0";
        assert_eq!(
            parse(out),
            Some(Parsed {
                changed: 0,
                paths: vec![],
                modules: vec![],
                suspects: vec![Suspect { object: "bb".into(), path: "Content/Forêt d'hiver.uasset".into() }],
                detached: false,
                has_commit: true
            })
        );
        for entry in ["1 .D N... 100644 100644 000000 aa bb a", "1 .M N... 100644 100644 100755 aa bb a", "2 R. N... 100644 100644 100644 aa bb R100 b\0a", "? neuf"] {
            assert!(parse(entry.as_bytes()).unwrap().changed > 0, "{entry}");
        }
        assert_eq!(parse(b"# branch.oid (initial)\0").unwrap(), Parsed::default());
        assert_eq!(parse(b"bizarre"), None);
    }
}
