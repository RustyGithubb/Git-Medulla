//! Mettre un projet sous Git, et vérifier la configuration d'un projet qui y est déjà.
//! Un fichier existant n'est jamais remplacé : des lignes lui sont ajoutées, après accord et copie de secours.

use std::path::{Path, PathBuf};

use super::clone::Address;
use super::git::{self, Git};
use super::operation::{Access, Context, Failure, Kind, Operation, Step};
use super::receive::{self, ChangeKind, Place};
use super::send::{self, HEAVY, Order};
use super::{Overview, backup, overview};
use crate::Error;
use crate::projects::Kind as Engine;

/// Dossiers et fichiers qu'Unreal ou les outils recréent.
const IGNORED: [&str; 11] = ["Binaries/", "DerivedDataCache/", "Intermediate/", "Saved/", ".vs/", ".idea/", "*.sln", "*.slnx", "*.suo", "*.VC.db", ".DS_Store"];

/// La même chose pour Unity. Ses dossiers ne le sont qu'à la racine du projet : `Assets` peut avoir un `Library`.
const UNITY_IGNORED: [&str; 16] = [
    "/Library/",
    "/Temp/",
    "/[Oo]bj/",
    "/Logs/",
    "/UserSettings/",
    "/Build/",
    "/Builds/",
    "/MemoryCaptures/",
    "/Recordings/",
    ".vs/",
    ".idea/",
    "*.csproj",
    "*.sln",
    "*.slnx",
    "*.suo",
    ".DS_Store",
];

/// Scènes et prefabs d'Unity : du texte, donc sans LFS, mais réservables en équipe. Pas `.asset` : l'éditeur récrit
/// lui-même ceux de `ProjectSettings`, qu'une réservation mettrait en lecture seule.
const UNITY_SHARED: [&str; 2] = ["unity", "prefab"];

/// Assets d'Unreal : réservables en équipe.
const ASSETS: [&str; 2] = ["uasset", "umap"];

/// Autres fichiers lourds, impossibles à réunir ligne à ligne.
pub(crate) const BINARIES: [&str; 40] = [
    "fbx", "abc", "blend", "max", "ma", "mb", "spp", "sbs", "sbsar", "ztl", "png", "jpg", "jpeg", "tga", "tif", "tiff", "exr", "hdr", "psd", "psb", "bmp", "dds", "ico", "wav",
    "mp3", "ogg", "flac", "aif", "mp4", "mov", "avi", "wmv", "webm", "bk2", "ttf", "otf", "pdf", "zip", "7z", "rar",
];

/// Fichier de réglages à créer ou à compléter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Addition {
    pub name: &'static str,
    /// Déjà présent : seulement complété.
    pub exists: bool,
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Check {
    /// Le projet est déjà sous Git.
    pub repo: bool,
    /// Git LFS est installé.
    pub lfs: bool,
    /// Adresse du serveur, sans identifiant.
    pub remote: Option<String>,
    pub additions: Vec<Addition>,
    /// Première version : nombre de fichiers et poids. Projet neuf seulement.
    pub files: usize,
    pub weight: u64,
    /// Trop lourds pour un serveur, et non confiés à LFS.
    pub heavy: Vec<(PathBuf, u64)>,
    /// Assets déjà enregistrés sans LFS.
    pub outside: Vec<PathBuf>,
    /// Dossiers qui sont d'autres dépôts : leur contenu ne sera pas enregistré.
    pub nested: Vec<PathBuf>,
}

impl Check {
    pub fn in_order(&self) -> bool {
        self.repo && self.lfs && self.remote.is_some() && self.additions.is_empty() && self.heavy.is_empty() && self.outside.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Setup {
    /// En équipe : les assets du moteur sont marqués réservables.
    pub team: bool,
    /// Dépôt vide sur le serveur.
    pub address: Option<Address>,
    /// Ce qui a été montré et accepté.
    pub additions: Vec<Addition>,
    /// Message de la première version. Projet neuf seulement.
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    pub state: Option<Overview>,
    /// Fichiers de la première version ; 0 pour un projet qui était déjà sous Git.
    pub files: usize,
    pub backup: Option<PathBuf>,
}

/// Les mêmes lignes, avec les assets du moteur réservables. `project` : son fichier.
pub fn for_team(project: &Path, additions: &[Addition]) -> Vec<Addition> {
    let mut list = additions.to_vec();
    for line in list.iter_mut().filter(|a| a.name == ".gitattributes").flat_map(|a| &mut a.lines) {
        if ASSETS.iter().any(|e| line.split(' ').next().is_some_and(|p| covers(p, e))) {
            *line += " lockable";
        }
    }
    if Engine::of(project) == Engine::Unity {
        list.iter_mut().filter(|a| a.name == ".gitattributes").for_each(|a| a.lines.extend(shared()));
    }
    list
}

fn shared() -> impl Iterator<Item = String> {
    UNITY_SHARED.iter().map(|e| format!("*.{} lockable", any_case(e)))
}

/// Compare le projet à ce qu'il devrait avoir. N'écrit rien dedans.
pub fn inspect(place: &Place, team: bool) -> Result<Check, Failure> {
    let dir = receive::folder(place)?;
    let repo = is_repo(&dir)?;
    let engine = Engine::of(&place.project);
    let mut check = Check { repo, ..Default::default() };
    if !repo {
        check.additions = additions(&dir, &dir, engine, team)?;
        // Un dépôt d'essai, ailleurs : la liste est celle que Git aura vraiment.
        let trial = tempfile::tempdir().map_err(|e| Failure::from_io(e, "dossier d'essai"))?;
        let trial = Trial::new(&dir, trial, &check.additions)?;
        check.lfs = has_lfs(&dir)?;
        for path in trial.files(&["ls-files", "--others", "--exclude-standard", "-z"])? {
            let full = dir.join(&path);
            let Ok(size) = full.symlink_metadata() else { continue };
            // Un autre dépôt, que Git n'enregistrerait pas.
            if size.is_dir() {
                check.nested.push(path);
                continue;
            }
            (check.files, check.weight) = (check.files + 1, check.weight + size.len());
            if size.len() > HEAVY && !trial.is_lfs(&path)? {
                check.heavy.push((path, size.len()));
            }
        }
        return Ok(check);
    }
    let git = Git::new(&dir)?;
    let root = receive::root(&git)?;
    // Sans moteur, un dépôt garde ses propres règles.
    check.lfs = engine == Engine::Plain || has_lfs(&root)?;
    check.additions = additions(&root, &dir, engine, team)?;
    if let Some(name) = git::remote(&git)? {
        let address = git.run(&["remote", "get-url", "--", &name])?;
        check.remote = Some(super::redact::redact(String::from_utf8_lossy(&address).trim(), &[]));
    }
    if engine != Engine::Plain {
        check.outside = git::without_lfs(&git, |p| extension(p).is_some_and(|e| ASSETS.contains(&e.as_str()) || BINARIES.contains(&e.as_str())))?;
    }
    for (path, _) in git::pending(&git, &root)? {
        if let Ok(m) = root.join(&path).symlink_metadata()
            && m.len() > HEAVY
            && !git::is_lfs(&root, &path)?
        {
            check.heavy.push((path, m.len()));
        }
    }
    Ok(check)
}

fn is_repo(dir: &Path) -> Result<bool, Failure> {
    Ok(super::status(dir)?.is_some())
}

fn has_lfs(dir: &Path) -> Result<bool, Failure> {
    let out = Git::outside(dir)?.command(&["lfs", "version"]).output().map_err(git::start_error)?;
    Ok(out.status.success())
}

fn extension(path: &Path) -> Option<String> {
    Some(path.extension()?.to_str()?.to_lowercase())
}

/// Dépôt provisoire hors du projet, qui en regarde les fichiers.
struct Trial<'a> {
    dir: &'a Path,
    git: tempfile::TempDir,
}

impl<'a> Trial<'a> {
    fn new(dir: &'a Path, folder: tempfile::TempDir, additions: &[Addition]) -> Result<Trial<'a>, Failure> {
        Git::outside(folder.path())?.run(&["init", "--quiet", "--bare", "--template=", "."])?;
        let trial = Trial { dir, git: folder };
        for a in additions {
            let file = trial.git.path().join("info").join(if a.name == ".gitignore" { "exclude" } else { "attributes" });
            crate::paths::write_atomic(&file, a.lines.join("\n").as_bytes()).map_err(|e| Failure::from_io(e, "dossier d'essai"))?;
        }
        Ok(trial)
    }

    fn run(&self, args: &[&str], path: Option<&Path>) -> Result<Vec<u8>, Failure> {
        let git = Git::outside(self.git.path())?;
        let mut c = git.command(&[&["-c", "core.bare=false"], args].concat());
        c.current_dir(self.dir).env("GIT_DIR", self.git.path()).env("GIT_WORK_TREE", self.dir);
        let out = c.args(path).output().map_err(git::start_error)?;
        if out.status.success() { Ok(out.stdout) } else { Err(Failure::new(Kind::Other, format!("git {} : {}", args[0], String::from_utf8_lossy(&out.stderr).trim()))) }
    }

    fn files(&self, args: &[&str]) -> Result<Vec<PathBuf>, Failure> {
        Ok(self.run(args, None)?.split(|b| *b == 0).filter(|f| !f.is_empty()).filter_map(git::to_path).collect())
    }

    fn is_lfs(&self, path: &Path) -> Result<bool, Failure> {
        let out = self.run(&["check-attr", "-z", "filter", "--"], Some(path))?;
        Ok(out.split(|b| *b == 0).nth(2) == Some(b"lfs"))
    }
}

/// Lignes qui manquent à `.gitignore` et `.gitattributes`. `root` : racine du dépôt ; `dir` : dossier du projet.
fn additions(root: &Path, dir: &Path, engine: Engine, team: bool) -> Result<Vec<Addition>, Failure> {
    let (ignored, assets): (&[&str], &[&str]) = match engine {
        Engine::Unreal => (&IGNORED, &ASSETS),
        Engine::Unity => (&UNITY_IGNORED, &[]),
        Engine::Plain => return Ok(Vec::new()),
    };
    // Le projet peut n'être qu'un dossier du dépôt.
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let inside = real(dir).strip_prefix(real(root)).map(|p| p.iter().map(|part| format!("{}/", part.to_string_lossy())).collect::<String>()).unwrap_or_default();
    // Un nom de dossier n'est pas un motif.
    let prefix: String = inside.chars().flat_map(|c| matches!(c, '\\' | '*' | '?' | '[' | ']').then_some('\\').into_iter().chain([c])).collect();
    let mut list = Vec::new();
    let read = |name: &str| match std::fs::read(root.join(name)) {
        // Un lien pourrait mener à un fichier privé, dont le contenu partirait avec le projet.
        _ if root.join(name).symlink_metadata().is_ok_and(|m| !m.is_file()) => {
            Err(Error::new(format!("{name} n'est pas un vrai fichier, mais un lien ou un dossier. Git Medulla n'y touche pas."), root.join(name).display()).into())
        }
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Failure::from_io(e, name)),
    };
    let text = read(".gitignore")?;
    let known: Vec<String> = text.iter().flat_map(|t| t.lines()).map(bare).collect();
    // Règles valables dans tous les dossiers, et celles du projet quand il n'est qu'un dossier du dépôt.
    let mut inner: Vec<String> = text.iter().flat_map(|t| t.lines()).filter(|l| !l.trim().trim_end_matches('/').contains('/')).map(bare).collect();
    if !inside.is_empty() {
        inner.extend(std::fs::read(dir.join(".gitignore")).iter().flat_map(|b| String::from_utf8_lossy(b).lines().map(bare).collect::<Vec<_>>()));
    }
    // « /Binaries/ » à la racine du dépôt ne dit rien d'un projet rangé plus bas.
    let reaches = |l: &str| inside.is_empty() || l.starts_with('/');
    let placed = |l: &str| l.strip_prefix('/').filter(|_| !inside.is_empty()).map_or_else(|| l.to_owned(), |l| format!("/{prefix}{l}"));
    let lines: Vec<String> = ignored.iter().filter(|l| !inner.contains(&bare(l)) && !(reaches(l) && known.contains(&bare(&placed(l))))).map(|l| placed(l)).collect();
    if !lines.is_empty() {
        list.push(Addition { name: ".gitignore", exists: text.is_some(), lines });
    }
    let text = read(".gitattributes")?;
    let rules: Vec<&str> = text.iter().flat_map(|t| t.lines()).filter(|l| l.split_whitespace().any(|w| w == "filter=lfs")).filter_map(|l| l.split_whitespace().next()).collect();
    let mut lines = Vec::new();
    for ext in assets.iter().chain(&BINARIES) {
        // Majuscules et minuscules : Linux les distingue, et `.FBX` partirait sans LFS.
        if ![ext.to_string(), ext.to_uppercase()].iter().all(|e| rules.iter().any(|r| covers(r, e))) {
            let lock = if team && assets.contains(ext) { " lockable" } else { "" };
            lines.push(format!("*.{} filter=lfs diff=lfs merge=binary -text{lock}", any_case(ext)));
        }
    }
    if !lines.is_empty() {
        if team && engine == Engine::Unity {
            lines.extend(shared());
        }
        list.push(Addition { name: ".gitattributes", exists: text.is_some(), lines });
    }
    Ok(list)
}

/// « fbx » → « [fF][bB][xX] ».
fn any_case(ext: &str) -> String {
    ext.chars().map(|c| if c.is_ascii_alphabetic() { format!("[{c}{}]", c.to_ascii_uppercase()) } else { c.to_string() }).collect()
}

/// « /Saved/* », « [Ss]aved/ » et « Saved » désignent le même dossier que « Saved/ ».
fn bare(line: &str) -> String {
    let mut rest = line.trim().trim_start_matches('/').trim_end_matches('*').trim_end_matches('/');
    let mut out = String::new();
    while let Some((before, (set, after))) = rest.split_once('[').and_then(|(b, r)| Some((b, r.split_once(']')?))) {
        out += before;
        // Deux casses de la même lettre : la majuscule.
        let same = set.chars().count() == 2 && set.to_lowercase().chars().collect::<std::collections::HashSet<_>>().len() == 1;
        out += &if same { set.chars().take(1).flat_map(char::to_uppercase).collect() } else { format!("[{set}]") };
        rest = after;
    }
    out + rest
}

/// Le motif `*.[uU]asset` couvre-t-il cette extension ?
fn covers(pattern: &str, ext: &str) -> bool {
    let Some(mut rest) = pattern.strip_prefix("*.") else { return false };
    for c in ext.chars() {
        let class = rest.strip_prefix('[').and_then(|r| r.split_once(']'));
        let (hit, next) = match class {
            Some((set, next)) => (set.contains(c), next),
            None => (rest.starts_with(c), rest.get(1..).unwrap_or_default()),
        };
        if !hit {
            return false;
        }
        rest = next;
    }
    rest.is_empty()
}

/// Crée le dépôt et sa première version, ou complète la configuration d'un projet déjà sous Git.
pub fn setup(place: Place, order: Setup, notify: impl Fn() + Send + 'static) -> Result<Operation<Prepared>, Failure> {
    let dir = receive::folder(&place)?;
    Operation::start(&dir.clone(), notify, move |context| run(context, &place, &dir, &order))
}

pub(super) fn run(context: &mut Context, place: &Place, dir: &Path, order: &Setup) -> Result<Prepared, Failure> {
    context.step(Step::Preparing);
    let new = !is_repo(dir)?;
    let root = if new { dir.to_path_buf() } else { receive::root(&Git::new(dir)?)? };
    if new && dir.join(".git").symlink_metadata().is_ok() {
        return Err(Error::new("Ce projet contient déjà un dossier .git, que Git ne reconnaît pas. Git Medulla n'y touche pas.", dir.join(".git").display()).into());
    }
    if new && !place.signature.is_complete() {
        return Err(Failure::new(Kind::Signature, "nom ou e-mail vide"));
    }
    let engine = Engine::of(&place.project);
    if engine != Engine::Plain && !has_lfs(dir)? {
        return Err(Failure::new(Kind::MissingLfs, "git lfs version"));
    }
    if additions(&root, dir, engine, order.team)? != order.additions {
        return Err(Failure::new(Kind::Changed, "lignes à ajouter différentes de celles montrées"));
    }
    if !new {
        receive::lock(context, &Git::new(dir)?)?;
    }
    let before: Vec<Option<Vec<u8>>> = order.additions.iter().map(|a| std::fs::read(root.join(a.name)).ok()).collect();
    let result = write(place, &root, &order.additions).and_then(|backup| {
        let files = if new { create(context, place, dir, order)? } else { add_server(context, &Git::new(dir)?, &root, order).map(|()| 0)? };
        Ok((files, backup))
    });
    // Échec ou annulation : le projet redevient exactement comme avant.
    result.map(|(files, backup)| Prepared { state: overview(dir).ok().flatten(), files, backup }).map_err(|mut f| {
        let mut cleaned = Ok(());
        if new {
            // Ce `.git` est le nôtre : il n'existait pas. Son verrou est lâché avant.
            context.unlock();
            cleaned = std::fs::remove_dir_all(dir.join(".git"));
        }
        for (a, old) in order.additions.iter().zip(before) {
            let file = root.join(a.name);
            cleaned = absent_is_fine(cleaned).and(match old {
                Some(bytes) if std::fs::read(&file).is_ok_and(|now| now == bytes) => Ok(()),
                Some(bytes) => put(&file, &bytes),
                None => std::fs::remove_file(&file),
            });
        }
        match absent_is_fine(cleaned) {
            Ok(()) => f.error.message += " Le projet est comme avant.",
            Err(e) => {
                f.error.message += " Un reste n'a pas pu être retiré : voir le détail.";
                f.error.detail += &format!("\n{} : {e}", dir.display());
            }
        }
        f
    })
}

fn absent_is_fine(done: std::io::Result<()>) -> std::io::Result<()> {
    done.or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

/// Écrit un fichier de réglages, lisible comme les autres du projet : le fichier provisoire est privé.
fn put(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    crate::paths::write_atomic(file, bytes)?;
    #[cfg(unix)]
    std::fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o644))?;
    Ok(())
}

/// Ajoute les lignes à la fin de chaque fichier. Copie d'abord ceux qui existent.
fn write(place: &Place, root: &Path, additions: &[Addition]) -> Result<Option<PathBuf>, Failure> {
    let existing: Vec<PathBuf> = additions.iter().filter(|a| a.exists).map(|a| a.name.into()).collect();
    let mut kept = None;
    if !existing.is_empty() {
        kept = Some(backup::copy(&place.backups, &receive::name(place), root, &existing).map_err(|e| Failure::from_io(e, "copie de secours"))?);
    }
    for a in additions {
        let file = root.join(a.name);
        let mut bytes = if a.exists { std::fs::read(&file).map_err(|e| Failure::from_io(e, a.name))? } else { Vec::new() };
        let end = if bytes.windows(2).any(|w| w == b"\r\n") { "\r\n" } else { "\n" };
        if !bytes.is_empty() && !bytes.ends_with(b"\n") {
            bytes.extend(end.bytes());
        }
        for line in &a.lines {
            bytes.extend(line.bytes().chain(end.bytes()));
        }
        put(&file, &bytes).map_err(|e| Failure::from_io(e, a.name))?;
    }
    Ok(kept)
}

fn create(context: &mut Context, place: &Place, dir: &Path, order: &Setup) -> Result<usize, Failure> {
    context.git(dir, Access::Outside, &["init", "--quiet", "--initial-branch=main", "--template=", "."])?;
    let git = Git::new(dir)?;
    receive::lock(context, &git)?;
    if cfg!(windows) {
        git.run(&["config", "core.longpaths", "true"])?;
    }
    // Pour les autres outils : sans ces réglages, ils enregistreraient les assets sans LFS.
    let path = dir.to_str().ok_or_else(|| Failure::new(Kind::Other, "chemin illisible"))?;
    let hooks = format!("core.hooksPath={path}/.git/hooks");
    git.run(&["-c", &hooks, "lfs", "install", "--local", "--force"])?;
    add_server(context, &git, dir, order)?;
    let files: Vec<_> = send::outgoing(&git, dir)?.into_iter().filter(|f| f.kind == ChangeKind::Added).collect();
    if let Some(f) = files.iter().find(|f| f.heavy) {
        let message = format!("{} est trop lourd pour un serveur, et n'est pas suivi par LFS. Déplace-le hors du projet, puis recommence.", f.path.display());
        return Err(Error::new(message, format!("{} octets", f.size.unwrap_or_default())).into());
    }
    context.step(Step::Files);
    let message = if order.message.trim().is_empty() { "Première version" } else { order.message.trim() };
    let order = Order { files: files.into_iter().map(|f| f.path).collect(), message: message.to_owned() };
    send::save(context, &git, dir, place, &order)?;
    Ok(order.files.len())
}

fn add_server(context: &Context, git: &Git, root: &Path, order: &Setup) -> Result<(), Failure> {
    let Some(address) = &order.address else { return Ok(()) };
    if git::remote(git)?.is_some() {
        return Err(Error::new("Ce projet a déjà un serveur. Git Medulla ne le remplace pas.", "remote présent").into());
    }
    context.git(root, Access::Server, &["remote", "add", "--", "origin", address.as_str()]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::super::operation::tests::{git, wait};
    use super::*;
    use crate::config::Signature;

    struct Fresh {
        tmp: tempfile::TempDir,
        dir: PathBuf,
    }

    fn write_file(dir: &Path, name: &str, content: &str) {
        std::fs::create_dir_all(dir.join(name).parent().unwrap()).unwrap();
        std::fs::write(dir.join(name), content).unwrap();
    }

    impl Fresh {
        fn new() -> Fresh {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().join("Forêt d'hiver");
            for (name, content) in [
                ("Jeu.uproject", "{}"),
                ("Content/A.uasset", "a"),
                ("Content/Mur.FBX", "mur"),
                ("Saved/x.log", "journal"),
                ("Plugins/P/Binaries/p.dll", "p"),
                ("Docs/lis.md", "lis"),
            ] {
                write_file(&dir, name, content);
            }
            Fresh { tmp, dir }
        }

        fn place(&self) -> Place {
            Place {
                project: self.dir.join("Jeu.uproject"),
                backups: self.tmp.path().join("secours"),
                signature: Signature { name: "Zoé".into(), email: "zoe@example.invalid".into() },
                in_use: |_| false,
            }
        }

        fn setup(&self, order: Setup) -> Result<Prepared, Failure> {
            let (place, dir) = (self.place(), self.dir.clone());
            wait(&mut Operation::start(&self.dir, || {}, move |c| run(c, &place, &dir, &order))?)
        }
    }

    #[test]
    fn projet_neuf() {
        let p = Fresh::new();
        let check = inspect(&p.place(), true).unwrap();
        assert_eq!(for_team(&p.dir.join("Jeu.uproject"), &inspect(&p.place(), false).unwrap().additions), check.additions);
        // Quatre fichiers ; les deux de réglages s'y ajouteront.
        assert!(!check.repo && check.lfs && check.files == 4 && check.weight == 9, "{check:?}");
        assert!(!p.dir.join(".git").exists() && !p.dir.join(".gitignore").exists(), "regarder n'écrit rien");
        let done =
            p.setup(Setup { team: true, additions: check.additions, address: Some(Address::parse("https://example.invalid/a/b.git").unwrap()), ..Default::default() }).unwrap();
        assert_eq!((done.files, done.backup), (6, None));
        let state = done.state.unwrap();
        assert_eq!((state.changed, state.unsent, state.remote), (0, 1, true));
        let list = git(&p.dir, &["-c", "core.quotePath=false", "ls-files"]);
        assert_eq!(list.lines().collect::<Vec<_>>(), [".gitattributes", ".gitignore", "Content/A.uasset", "Content/Mur.FBX", "Docs/lis.md", "Jeu.uproject"]);
        for asset in ["Content/A.uasset", "Content/Mur.FBX"] {
            assert!(git(&p.dir, &["cat-file", "-p", &format!("HEAD:{asset}")]).starts_with("version https://git-lfs"), "{asset}");
        }
        assert!(git(&p.dir, &["check-attr", "lockable", "x.UMAP"]).ends_with(": set"));
        assert!(git(&p.dir, &["check-attr", "lockable", "x.png"]).ends_with(": unspecified"));
        let check = inspect(&p.place(), true).unwrap();
        assert!(check.in_order(), "{check:?}");
    }

    #[test]
    fn projet_unity() {
        let p = Fresh::new();
        std::fs::remove_dir_all(&p.dir).unwrap();
        for name in ["ProjectSettings/ProjectVersion.txt", "Assets/Port.unity", "Assets/Library/a.cs", "Library/x.db", "Temp/a", "Jeu.csproj"] {
            write_file(&p.dir, name, "x");
        }
        let place = Place { project: p.dir.join("ProjectSettings"), ..p.place() };
        write_file(&p.dir, ".gitignore", "/[Ll]ibrary/\n[Tt]emp/\n");
        let alone = inspect(&place, false).unwrap();
        let check = inspect(&place, true).unwrap();
        assert_eq!(for_team(&place.project, &alone.additions), check.additions);
        assert!(!check.additions[0].lines.iter().any(|l| l.contains("ibrary") || l.contains("emp/")), "{:?}", check.additions[0]);
        assert_eq!(alone.additions[1].lines.iter().filter(|l| l.contains("lockable")).count(), 0);
        let (dir, order) = (p.dir.clone(), Setup { team: true, additions: check.additions, ..Default::default() });
        wait(&mut Operation::start(&p.dir, || {}, move |c| run(c, &place, &dir, &order)).unwrap()).unwrap();
        let list = git(&p.dir, &["ls-files"]);
        assert_eq!(list.lines().collect::<Vec<_>>(), [".gitattributes", ".gitignore", "Assets/Library/a.cs", "Assets/Port.unity", "ProjectSettings/ProjectVersion.txt"]);
        assert!(git(&p.dir, &["check-attr", "lockable", "Assets/Port.unity"]).ends_with(": set"));
        assert_eq!(git(&p.dir, &["cat-file", "-p", "HEAD:Assets/Port.unity"]), "x", "du texte, sans LFS");
    }

    #[test]
    fn projet_unity_dans_un_dossier_du_depot() {
        let p = Fresh::new();
        git(&p.dir, &["init", "-q", "-b", "main"]);
        write_file(&p.dir, "Jeux/Phare/ProjectSettings/ProjectVersion.txt", "x");
        let place = Place { project: p.dir.join("Jeux/Phare/ProjectSettings"), ..p.place() };
        let check = inspect(&place, false).unwrap();
        assert_eq!(check.additions[0].lines[0], "/Jeux/Phare/Library/");
        assert!(check.additions[0].lines.contains(&"*.csproj".to_owned()));
        write_file(&p.dir, ".gitignore", "/.vs/\n*.sln\n");
        let lines = inspect(&place, false).unwrap().additions.remove(0).lines;
        assert!(lines.contains(&".vs/".to_owned()) && !lines.contains(&"*.sln".to_owned()), "{lines:?}");
        // Crochets dans le nom du dossier, et `[kK]` écrit avec le signe des kelvins.
        write_file(&p.dir, "Jeu [proto]/ProjectSettings/ProjectVersion.txt", "x");
        write_file(&p.dir, "Jeu [proto]/Library/x.db", "x");
        write_file(&p.dir, ".gitignore", "[\u{212a}k]it/\n");
        let place = Place { project: p.dir.join("Jeu [proto]/ProjectSettings"), ..p.place() };
        let lines = inspect(&place, false).unwrap().additions.remove(0).lines;
        write_file(&p.dir, ".gitignore", &lines.join("\n"));
        git(&p.dir, &["check-ignore", "-q", "Jeu [proto]/Library/x.db"]);
        // Les règles du dossier du projet comptent aussi.
        write_file(&p.dir, ".gitignore", "");
        write_file(&p.dir, "Jeu [proto]/.gitignore", "/[Ll]ibrary/\n");
        let lines = inspect(&place, false).unwrap().additions.remove(0).lines;
        assert!(!lines.iter().any(|l| l.contains("Library")), "{lines:?}");
    }

    #[test]
    fn depot_sans_moteur_laisse_tel_quel() {
        let p = Fresh::new();
        git(&p.dir, &["init", "-q", "-b", "main"]);
        git(&p.dir, &["add", "Content"]);
        git(&p.dir, &["commit", "-qm", "sans LFS"]);
        let check = inspect(&Place { project: p.dir.join(".git"), ..p.place() }, false).unwrap();
        assert!(check.repo && check.lfs && check.additions.is_empty() && check.outside.is_empty(), "{check:?}");
    }

    #[test]
    fn fichier_existant_seulement_complete() {
        let p = Fresh::new();
        write_file(&p.dir, ".gitignore", "# à moi\r\n/Saved/*\r\nsecret.txt");
        write_file(&p.dir, ".gitattributes", "*.uasset filter=lfs\n*.[pP][nN][gG] filter=lfs\n");
        let check = inspect(&p.place(), false).unwrap();
        let ignore = &check.additions[0];
        assert!(ignore.exists && !ignore.lines.contains(&"Saved/".to_owned()) && ignore.lines.contains(&"Binaries/".to_owned()));
        let attributes = check.additions[1].lines.join("\n");
        assert!(!attributes.contains("[pP][nN][gG]") && attributes.contains("*.[uU][aA][sS][sS][eE][tT] filter=lfs") && !attributes.contains("lockable"));
        // Changé depuis l'affichage : rien n'est écrit.
        let old = Setup { additions: vec![], ..Default::default() };
        assert_eq!(p.setup(old).unwrap_err().kind, Kind::Changed);
        let done = p.setup(Setup { additions: check.additions, ..Default::default() }).unwrap();
        let text = std::fs::read_to_string(p.dir.join(".gitignore")).unwrap();
        assert!(text.starts_with("# à moi\r\n/Saved/*\r\nsecret.txt\r\nBinaries/\r\n"), "{text}");
        assert_eq!(std::fs::read_to_string(done.backup.unwrap().join(".gitignore")).unwrap(), "# à moi\r\n/Saved/*\r\nsecret.txt");
        assert!(inspect(&p.place(), false).unwrap().additions.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn reglage_qui_est_un_lien_refuse() {
        let p = Fresh::new();
        write_file(p.tmp.path(), "privé", "secret");
        std::os::unix::fs::symlink(p.tmp.path().join("privé"), p.dir.join(".gitignore")).unwrap();
        assert!(inspect(&p.place(), false).is_err() && p.setup(Setup::default()).is_err());
        assert!(p.dir.join(".gitignore").symlink_metadata().unwrap().is_symlink() && !p.dir.join(".git").exists());
    }

    #[test]
    fn echec_projet_comme_avant() {
        let p = Fresh::new();
        write_file(&p.dir, ".gitignore", "a\n");
        std::fs::File::create(p.dir.join("Film.iso")).unwrap().set_len(HEAVY + 1).unwrap();
        let check = inspect(&p.place(), false).unwrap();
        assert_eq!(check.heavy, [(PathBuf::from("Film.iso"), HEAVY + 1)]);
        let e = p.setup(Setup { additions: check.additions, ..Default::default() }).unwrap_err();
        assert!(e.error.message.contains("trop lourd") && e.error.message.contains("comme avant"), "{e:?}");
        assert!(!p.dir.join(".git").exists() && !p.dir.join(".gitattributes").exists());
        assert_eq!(std::fs::read_to_string(p.dir.join(".gitignore")).unwrap(), "a\n");
        let nobody = Place { signature: Signature::default(), ..p.place() };
        let (dir, order) = (p.dir.clone(), Setup::default());
        assert_eq!(wait(&mut Operation::start(&p.dir, || {}, move |c| run(c, &nobody, &dir, &order)).unwrap()).unwrap_err().kind, Kind::Signature);
    }

    #[test]
    fn projet_deja_sous_git() {
        let p = Fresh::new();
        git(&p.dir, &["init", "-q", "-b", "main"]);
        git(&p.dir, &["add", "Content"]);
        git(&p.dir, &["commit", "-qm", "sans LFS"]);
        write_file(&p.dir, "Plugins/Autre/a.txt", "a");
        let check = inspect(&p.place(), false).unwrap();
        assert!(check.repo && check.remote.is_none() && check.additions.len() == 2);
        assert_eq!(check.outside, [PathBuf::from("Content/A.uasset"), "Content/Mur.FBX".into()]);
        let address = Address::parse("git@example.invalid:a/b.git").unwrap();
        let head = git(&p.dir, &["rev-parse", "HEAD"]);
        p.setup(Setup { additions: check.additions, address: Some(address.clone()), ..Default::default() }).unwrap();
        // Rien n'est enregistré à la place de l'utilisateur.
        assert_eq!(git(&p.dir, &["rev-parse", "HEAD"]), head);
        assert_eq!(inspect(&p.place(), false).unwrap().remote.unwrap(), "git@example.invalid:a/b.git");
        assert!(p.setup(Setup { address: Some(address), ..Default::default() }).is_err(), "le serveur n'est jamais remplacé");
    }

    #[test]
    fn autre_depot_dans_le_projet_signale() {
        let p = Fresh::new();
        write_file(&p.dir, "Plugins/Cloné/b.txt", "b");
        git(&p.dir.join("Plugins/Cloné"), &["init", "-q"]);
        let check = inspect(&p.place(), false).unwrap();
        assert_eq!((check.nested.len(), check.files), (1, 4), "{check:?}");
    }
}
