//! Appels à la commande `git`.

use std::ffi::OsStr;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::SystemTime;

use sha2::{Digest, Sha256};

use super::Status;
use crate::{Error, Result};

/// Réglages imposés à chaque appel :
/// - `core.fsmonitor` peut lancer un programme choisi par le dépôt ;
/// - les filtres de LFS écrivent dans `.git/lfs`, même pour une simple lecture d'état. Sans eux,
///   Git croit modifiés des fichiers LFS qui ne le sont pas : `is_same_lfs` fait le tri.
const CONFIG: [&str; 5] = ["core.fsmonitor=false", "filter.lfs.clean=", "filter.lfs.smudge=", "filter.lfs.process=", "filter.lfs.required=false"];

/// Un dossier de travail, et ce qu'il faut neutraliser pour y lancer Git.
pub(super) struct Git<'a> {
    dir: &'a Path,
    /// Réglages `filter.*` écrits dans le dépôt lui-même : ce sont des programmes, qu'un projet reçu
    /// en archive pourrait faire lancer. Ceux de l'utilisateur, hors du dépôt, restent actifs.
    filters: Vec<String>,
}

impl<'a> Git<'a> {
    pub(super) fn new(dir: &'a Path) -> Result<Git<'a>> {
        let mut git = Git { dir, filters: Vec::new() };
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
        // Par l'environnement : avec `-c`, un nom de filtre contenant « = » passerait au travers.
        c.env("GIT_CONFIG_COUNT", self.filters.len().to_string());
        for (i, key) in self.filters.iter().enumerate() {
            c.env(format!("GIT_CONFIG_KEY_{i}"), key).env(format!("GIT_CONFIG_VALUE_{i}"), if key.ends_with(".required") { "false" } else { "" });
        }
        c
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
        Error::new("Git est introuvable. Installe Git, puis relance le Hub.", e)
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
    let parsed = read(&git)?;
    let remote = !git.run(&["remote"])?.is_empty();
    // Des versions absentes de tout ce qu'on connaît du serveur, quelle que soit la branche suivie.
    let mut unknown = vec!["rev-list", "--max-count=1", "HEAD", "--not", "--remotes"];
    if parsed.detached {
        // Version précise récupérée par son étiquette.
        unknown.push("--tags");
    }
    Ok(Some(Status {
        changed: is_changed(&git, &parsed)?,
        unsent: remote && parsed.has_commit && !git.run(&unknown)?.is_empty(),
        // La branche suivie peut être locale : elle ne dit alors rien du serveur.
        incoming: parsed.behind && git.run(&["rev-parse", "--symbolic-full-name", "@{upstream}"])?.starts_with(b"refs/remotes/"),
        remote,
        fetched: if remote { fetched(&git)? } else { None },
    }))
}

/// Date du fichier que Git réécrit à chaque récupération.
fn fetched(git: &Git) -> Result<Option<SystemTime>> {
    let out = git.run(&["rev-parse", "--git-path", "FETCH_HEAD"])?;
    let file = to_path(out.strip_suffix(b"\n").unwrap_or(&out)).map(|p| git.dir.join(p));
    Ok(file.and_then(|f| f.metadata().ok()?.modified().ok()))
}

fn read(git: &Git) -> Result<Parsed> {
    // `dirty` : Git n'entre pas dans les sous-modules, où ses protections ne suivraient pas.
    let args = ["status", "--porcelain=v2", "--branch", "--ahead-behind", "--untracked-files=normal", "--ignore-submodules=dirty", "-z", "--", "."];
    parse(&git.run(&args)?).ok_or_else(|| failure("réponse de git status inattendue"))
}

fn is_changed(git: &Git, parsed: &Parsed) -> Result<bool> {
    if parsed.changed {
        return Ok(true);
    }
    let out = git.run(&["rev-parse", "--show-toplevel"])?;
    // Seul le saut de ligne final n'appartient pas au chemin.
    let root = to_path(out.strip_suffix(b"\n").unwrap_or(&out)).ok_or_else(|| failure("racine du dépôt illisible"))?;
    if any_really_changed(git, &root, &parsed.suspects)? {
        return Ok(true);
    }
    if !root.join(".gitmodules").exists() {
        return Ok(false);
    }
    // Sous-modules : chacun est lu comme un dépôt à part.
    let list = git.run(&["ls-files", "--stage", "--full-name", "-z", "--", "."])?;
    for entry in list.split(|b| *b == 0).filter(|e| e.starts_with(b"160000 ")) {
        // mode identifiant étape, tabulation, chemin
        let path = entry.iter().position(|b| *b == b'\t').and_then(|t| to_path(&entry[t + 1..])).ok_or_else(|| failure("sous-module illisible"))?;
        let dir = root.join(path);
        // Pas encore récupéré : rien à lire.
        if dir.join(".git").exists() {
            let sub = Git::new(&dir)?;
            if is_changed(&sub, &read(&sub)?)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

#[derive(Debug, Default, PartialEq)]
struct Parsed {
    /// Au moins un changement certain.
    changed: bool,
    /// Contenus que Git croit modifiés, à vérifier pour LFS.
    suspects: Vec<Suspect>,
    /// En retard sur la branche suivie.
    behind: bool,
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
                } else if let Some(ab) = line.strip_prefix("# branch.ab ") {
                    parsed.behind = ab.split_once(" -")?.1 != "0";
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
                    parsed.changed = true;
                }
            }
            b'2' => {
                // Renommé : l'ancien chemin suit.
                entries.next()?;
                parsed.changed = true;
            }
            b'u' | b'?' => parsed.changed = true,
            _ => return None,
        }
    }
    Some(parsed)
}

#[cfg(unix)]
fn to_path(bytes: &[u8]) -> Option<PathBuf> {
    Some(std::os::unix::ffi::OsStrExt::from_bytes(bytes)).map(|s: &OsStr| s.into())
}

#[cfg(not(unix))]
fn to_path(bytes: &[u8]) -> Option<PathBuf> {
    Some(OsStr::new(std::str::from_utf8(bytes).ok()?).into())
}

/// Vrai dès qu'un fichier a réellement changé.
fn any_really_changed(git: &Git, root: &Path, suspects: &[Suspect]) -> Result<bool> {
    if suspects.is_empty() {
        return Ok(false);
    }
    let mut objects = Objects::open(git)?;
    for s in suspects {
        let pointer = objects.pointer(&s.object).map_err(|e| failure(format!("git cat-file : {e}")))?;
        // Fichier illisible, par exemple tenu par Unreal : il compte comme modifié, comme pour Git.
        if !pointer.is_some_and(|p| is_same_lfs(&root.join(&s.path), &p).unwrap_or(false)) {
            return Ok(true);
        }
    }
    Ok(false)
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

    /// `None` : ce contenu n'est pas un pointeur LFS, le fichier a donc vraiment changé. L'appelant
    /// s'arrête là : le reste d'un gros contenu n'est pas lu.
    fn pointer(&mut self, object: &str) -> io::Result<Option<Pointer>> {
        // Un pointeur fait moins de 1024 octets, d'après la spécification de LFS.
        const MAX: u64 = 1024;
        writeln!(self.input, "{object}")?;
        self.input.flush()?;
        // « <identifiant> blob <taille> », le contenu, puis un saut de ligne.
        let mut header = String::new();
        self.output.read_line(&mut header)?;
        let size: u64 = header.trim_end().rsplit(' ').next().and_then(|n| n.parse().ok()).ok_or_else(|| io::Error::other(format!("réponse inattendue : {header:?}")))?;
        if size >= MAX {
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
    fn reponse_de_git_status() {
        let out =
            b"# branch.oid abc\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -3\x001 .M N... 100644 100644 100644 aa bb Content/For\xc3\xaat d'hiver.uasset\0";
        assert_eq!(
            parse(out),
            Some(Parsed {
                changed: false,
                suspects: vec![Suspect { object: "bb".into(), path: "Content/Forêt d'hiver.uasset".into() }],
                behind: true,
                detached: false,
                has_commit: true
            })
        );
        for entry in ["1 .D N... 100644 100644 000000 aa bb a", "1 .M N... 100644 100644 100755 aa bb a", "2 R. N... 100644 100644 100644 aa bb R100 b\0a", "? neuf"] {
            assert!(parse(entry.as_bytes()).unwrap().changed, "{entry}");
        }
        assert_eq!(parse(b"# branch.oid (initial)\0").unwrap(), Parsed::default());
        assert_eq!(parse(b"bizarre"), None);
    }
}
