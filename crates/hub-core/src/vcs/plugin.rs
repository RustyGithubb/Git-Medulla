//! Plugin Unreal du Hub : compilé avec le moteur du projet, puis placé dans `Plugins/GitMedulla`.
//! Propre à cette machine : il n'est jamais envoyé à l'équipe, qui pourrait ne pas avoir de quoi le compiler.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::git::Git;
use super::operation::{Context, Failure, Kind, Operation};
use super::receive::Place;
use super::{backup, git};
use crate::Error;
use crate::projects::engines::Engine;

const NAME: &str = "GitMedulla";
/// Son premier nom : remplacé à l'installation, sinon Unreal chargerait les deux.
const FORMER: &str = "HubUnreal";

macro_rules! source {
    ($path:literal) => {
        ($path, include_str!(concat!("../../../../plugin/GitMedulla/", $path)))
    };
}

/// Le plugin voyage dans le Hub : rien à télécharger.
const SOURCES: [(&str, &str); 7] = [
    source!("GitMedulla.uplugin"),
    source!("Source/GitMedulla/GitMedulla.Build.cs"),
    source!("Source/GitMedulla/Private/HubCli.cpp"),
    source!("Source/GitMedulla/Private/HubCli.h"),
    source!("Source/GitMedulla/Private/HubTests.cpp"),
    source!("Source/GitMedulla/Private/HubText.h"),
    source!("Source/GitMedulla/Private/GitMedullaModule.cpp"),
];

const SYSTEM: &str = if cfg!(windows) { "Win64" } else { "Linux" };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plugin {
    Missing,
    /// Autre version, ou compilé pour un autre moteur : Unreal ne le chargerait pas.
    Outdated,
    Current,
}

/// État du plugin dans un projet. Lit quelques petits fichiers.
pub fn plugin(project: &Path, engine: &Engine) -> Plugin {
    let dir = folder(project);
    if former(project).is_some() {
        return Plugin::Outdated;
    }
    if dir.symlink_metadata().is_err() {
        return Plugin::Missing;
    }
    let same = SOURCES.iter().all(|(path, text)| std::fs::read(dir.join(path)).is_ok_and(|b| b == text.as_bytes()));
    let made = build_id(&binaries(&dir));
    if same && made.is_some() && made == build_id(&engine.dir.join("Engine").join("Binaries").join(SYSTEM)) { Plugin::Current } else { Plugin::Outdated }
}

/// Compile le plugin avec `engine`, puis l'installe. Une version déjà là est d'abord copiée avec les copies de secours,
/// dont le dossier est rendu.
pub fn install_plugin(place: Place, engine: Engine, notify: impl Fn() + Send + 'static) -> Result<Operation<Option<PathBuf>>, Failure> {
    let dir = super::receive::folder(&place)?;
    Operation::start(&dir.clone(), notify, move |context| install(context, &place, &dir, &engine))
}

fn folder(project: &Path) -> PathBuf {
    project.with_file_name("Plugins").join(NAME)
}

/// Plugin de l'ancien nom, s'il est là.
fn former(project: &Path) -> Option<PathBuf> {
    Some(project.with_file_name("Plugins").join(FORMER)).filter(|d| d.join("HubUnreal.uplugin").is_file())
}

fn binaries(dir: &Path) -> PathBuf {
    dir.join("Binaries").join(SYSTEM)
}

/// Unreal refuse un module compilé pour un autre numéro que le sien.
fn build_id(binaries: &Path) -> Option<String> {
    let bytes = std::fs::read(binaries.join("UnrealEditor.modules")).ok()?;
    let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    Some(json.get("BuildId")?.as_str()?.to_owned())
}

fn install(context: &mut Context, place: &Place, dir: &Path, engine: &Engine) -> Result<Option<PathBuf>, Failure> {
    let target = folder(&place.project);
    // À travers un lien, d'autres fichiers que ceux du projet seraient remplacés.
    let former = former(&place.project);
    if let Some(link) = [Some(&dir.join("Plugins")), Some(&target), former.as_ref()].into_iter().flatten().find(|d| d.symlink_metadata().is_ok_and(|m| !m.is_dir())) {
        return Err(Error::new("Le dossier Plugins du projet est un lien ou un fichier. Git Medulla n'y touche pas.", link.display()).into());
    }
    // Vérifié avant une minute de compilation, puis encore juste avant de remplacer.
    let free = || if (place.in_use)(&place.project) { Err(Failure::new(Kind::InUse, "Unreal ouvert")) } else { Ok(()) };
    free()?;
    // Hors du projet : Unreal y laisse beaucoup de fichiers.
    std::fs::create_dir_all(&place.backups).map_err(|e| Failure::from_io(e, "dossier de travail"))?;
    let work =
        tempfile::Builder::new().prefix(super::TEMPORARY).tempdir_in(place.backups.parent().unwrap_or(&place.backups)).map_err(|e| Failure::from_io(e, "dossier de travail"))?;
    let made = build(context, work.path(), engine)?;

    // Tout est écrit à côté, puis mis en place d'un seul geste.
    let plugins = dir.join("Plugins");
    std::fs::create_dir_all(&plugins).map_err(|e| Failure::from_io(e, "dossier Plugins"))?;
    let new = tempfile::Builder::new().prefix(super::TEMPORARY).tempdir_in(&plugins).map_err(|e| Failure::from_io(e, "dossier Plugins"))?;
    let fresh = new.path().join(NAME);
    for file in files(&made).map_err(|e| Failure::from_io(e, "plugin compilé"))? {
        let to = fresh.join(&file);
        let copied = to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::copy(made.join(&file), &to));
        copied.map_err(|e| Failure::from_io(e, "copie du plugin"))?;
    }
    keep_private(dir)?;
    context.check()?;
    free()?;
    let _ = context.finish_anyway();
    let olds: Vec<PathBuf> = former.into_iter().chain(target.exists().then(|| target.clone())).collect();
    let mut copies = None;
    for old in &olds {
        let list = files(old).map_err(|e| Failure::from_io(e, "ancien plugin"))?;
        let name = place.project.file_stem().unwrap_or_default().to_string_lossy();
        copies = Some(backup::copy(&place.backups, &name, old, &list).map_err(|e| Failure::from_io(e, "copie de secours du plugin"))?);
    }
    // Les anciens partent avec le dossier provisoire, une fois le nouveau en place.
    let mut moved: Vec<(&PathBuf, PathBuf)> = Vec::new();
    let mut swap = || {
        for (i, old) in olds.iter().enumerate() {
            let aside = new.path().join(format!("ancien {i}"));
            std::fs::rename(old, &aside)?;
            moved.push((old, aside));
        }
        std::fs::rename(&fresh, &target)
    };
    if let Err(e) = swap() {
        for (old, aside) in moved {
            let _ = std::fs::rename(aside, old);
        }
        return Err(Failure::from_io(e, "installation du plugin"));
    }
    Ok(copies)
}

/// Compile dans un projet vide, dans `work`. Rend le dossier du plugin.
fn build(context: &mut Context, work: &Path, engine: &Engine) -> Result<PathBuf, Failure> {
    let host = work.join("Hote.uproject");
    let dir = work.join("Plugins").join(NAME);
    let write = |path: &Path, text: &str| path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(path, text));
    write(&host, r#"{ "FileVersion": 3 }"#).map_err(|e| Failure::from_io(e, "projet provisoire"))?;
    for (path, text) in SOURCES {
        write(&dir.join(path), text).map_err(|e| Failure::from_io(e, "sources du plugin"))?;
    }
    let scripts = engine.dir.join("Engine").join("Build").join("BatchFiles");
    let script = if cfg!(windows) { scripts.join("Build.bat") } else { scripts.join("Linux").join("Build.sh") };
    if !script.is_file() {
        return Err(Error::new("Ce moteur Unreal n'a pas ses outils de compilation. Réinstalle-le.", format!("{} : fichier absent", script.display())).into());
    }
    let mut project = std::ffi::OsString::from("-Project=");
    project.push(&host);
    let mut command = Command::new(&script);
    command.args(["UnrealEditor", SYSTEM, "Development"]).arg(project).args(["-WaitMutex", "-NoHotReload"]);
    // Sans ces fichiers de débogage, l'installation est bien plus légère.
    if !cfg!(windows) {
        command.args(["-NoDumpSyms", "-NoDebugInfo"]);
    }
    let log = work.join("compilation.log");
    let done = context.program(command, "compilation du plugin", &log);
    let module = if cfg!(windows) { "UnrealEditor-GitMedulla.dll" } else { "libUnrealEditor-GitMedulla.so" };
    match done {
        Ok(()) if binaries(&dir).join(module).is_file() => Ok(dir),
        Err(f) if f.kind == Kind::Cancelled => Err(f),
        done => {
            let message = if cfg!(windows) {
                "Unreal n'a pas pu compiler le plugin. Installe Visual Studio avec les outils C++ pour les jeux, puis réessaie."
            } else {
                "Unreal n'a pas pu compiler le plugin. Copie le détail pour chercher la cause."
            };
            let text = String::from_utf8_lossy(&std::fs::read(&log).unwrap_or_default()).into_owned();
            // Les dernières lignes, sans les avertissements du début.
            let lines: Vec<&str> = text.lines().collect();
            let end = lines[lines.len().saturating_sub(40)..].join("\n");
            Err(Error::new(message, format!("{}\n{end}", done.err().map_or_else(String::new, |f| f.error.detail))).into())
        }
    }
}

/// Fichiers utiles du plugin, depuis `dir` : ni les intermédiaires, ni les fichiers de débogage.
fn files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut folders = vec![PathBuf::new()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(dir.join(&folder))? {
            let entry = entry?;
            let path = folder.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                if path != Path::new("Intermediate") {
                    folders.push(path);
                }
            } else {
                found.push(path);
            }
        }
    }
    Ok(found)
}

/// Le dossier est ignoré par Git sur cette machine seulement : aucun fichier de l'équipe ne change.
fn keep_private(dir: &Path) -> Result<(), Failure> {
    // Projet sans Git : rien à cacher.
    if !dir.ancestors().any(|d| d.join(".git").exists()) {
        return Ok(());
    }
    let git = Git::new(dir)?;
    let root = super::receive::root(&git)?;
    let above = dir.canonicalize().map_err(|e| Failure::from_io(e, "dossier du projet"))?;
    let above = above.strip_prefix(&root).unwrap_or(Path::new("")).to_string_lossy().replace('\\', "/");
    let mut line = String::from("/");
    if !above.is_empty() {
        // Caractères que Git lirait comme des motifs.
        above.chars().for_each(|c| {
            if matches!(c, '*' | '?' | '[' | ']') {
                line.push('\\');
            }
            line.push(c);
        });
        line.push('/');
    }
    line += &format!("Plugins/{NAME}/");
    let file = git::git_path(&git, "info/exclude")?;
    let mut text = match std::fs::read(&file) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(Failure::from_io(e, "info/exclude")),
    };
    if text.split(|b| *b == b'\n').any(|l| l.trim_ascii_end() == line.as_bytes()) {
        return Ok(());
    }
    if !text.is_empty() && !text.ends_with(b"\n") {
        text.push(b'\n');
    }
    text.extend(format!("{line}\n").bytes());
    crate::paths::write_atomic(&file, &text).map_err(|e| Failure::from_io(e, "info/exclude"))
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::projects::engines::Version;

    /// Faux moteur : son script crée ce qu'Unreal aurait compilé.
    fn bench(script: &str) -> (tempfile::TempDir, Place, Engine) {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("Forêt [1]/Jeu/Jeu.uproject");
        std::fs::create_dir_all(project.parent().unwrap()).unwrap();
        std::fs::write(&project, "{}").unwrap();
        let engine = dir.path().join("moteur");
        for d in ["Engine/Build/BatchFiles/Linux", "Engine/Binaries/Linux"] {
            std::fs::create_dir_all(engine.join(d)).unwrap();
        }
        std::fs::write(engine.join("Engine/Binaries/Linux/UnrealEditor.modules"), r#"{"BuildId":"42"}"#).unwrap();
        let build = engine.join("Engine/Build/BatchFiles/Linux/Build.sh");
        std::fs::write(
            &build,
            format!("#!/bin/sh\nfor a; do case \"$a\" in -Project=*) p=\"${{a#-Project=}}\";; esac; done\nd=\"$(dirname \"$p\")/Plugins/GitMedulla\"\n{script}\n"),
        )
        .unwrap();
        std::fs::set_permissions(&build, std::fs::Permissions::from_mode(0o755)).unwrap();
        let place = Place { project, backups: dir.path().join("donnees/copies"), signature: Default::default(), in_use: |_| false };
        (dir, place, Engine { kind: crate::projects::Kind::Unreal, dir: engine, version: Version { major: 5, minor: 7, patch: 4, release: None } })
    }

    const GOOD: &str = r#"mkdir -p "$d/Binaries/Linux" "$d/Intermediate"; echo x > "$d/Intermediate/x.o"; echo so > "$d/Binaries/Linux/libUnrealEditor-GitMedulla.so"; echo '{"BuildId":"42"}' > "$d/Binaries/Linux/UnrealEditor.modules""#;

    fn go(place: &Place, engine: &Engine) -> Result<Option<PathBuf>, Failure> {
        let mut op = install_plugin(place.clone(), engine.clone(), || {})?;
        loop {
            if let Some(done) = op.poll() {
                return done;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn installe_sans_changer_ce_que_voit_l_equipe() {
        let (dir, place, engine) = bench(GOOD);
        let repo = dir.path().join("Forêt [1]");
        let git = |args: &[&str]| {
            let out = Command::new("git").current_dir(&repo).args(["-c", "user.name=a", "-c", "user.email=a@example.invalid"]).args(args).output().unwrap();
            assert!(out.status.success(), "{args:?}");
            String::from_utf8(out.stdout).unwrap()
        };
        git(&["init", "-q"]);
        git(&["add", "."]);
        git(&["commit", "-qm", "a"]);
        assert_eq!(plugin(&place.project, &engine), Plugin::Missing);
        assert_eq!(go(&place, &engine).unwrap(), None);
        assert_eq!(plugin(&place.project, &engine), Plugin::Current);
        assert_eq!(git(&["status", "--porcelain"]), "");
        let target = folder(&place.project);
        assert!(!target.join("Intermediate").exists());

        // Autre moteur, ou fichier changé : à refaire, et l'ancien est copié d'abord.
        std::fs::write(target.join("GitMedulla.uplugin"), "à moi").unwrap();
        assert_eq!(plugin(&place.project, &engine), Plugin::Outdated);
        let copies = go(&place, &engine).unwrap().unwrap();
        assert_eq!(std::fs::read_to_string(copies.join("GitMedulla.uplugin")).unwrap(), "à moi");
        assert_eq!(plugin(&place.project, &engine), Plugin::Current);
        // Une seule ligne ajoutée, et aucun dossier provisoire oublié.
        let exclude = std::fs::read_to_string(repo.join(".git/info/exclude")).unwrap();
        assert_eq!(exclude.matches("GitMedulla").count(), 1);
        assert_eq!(std::fs::read_dir(target.parent().unwrap()).unwrap().count(), 1);
        assert_eq!(std::fs::read_dir(dir.path().join("donnees")).unwrap().count(), 1);
    }

    #[test]
    fn remplace_le_plugin_de_l_ancien_nom() {
        let (_dir, place, engine) = bench(GOOD);
        let old = place.project.with_file_name("Plugins").join(FORMER);
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("HubUnreal.uplugin"), "ancien").unwrap();
        assert_eq!(plugin(&place.project, &engine), Plugin::Outdated);

        let (_other, _, broken) = bench("exit 6");
        assert!(go(&place, &broken).is_err());
        assert!(old.exists(), "l'ancien reste si le nouveau échoue");

        let copies = go(&place, &engine).unwrap().unwrap();
        assert_eq!(std::fs::read_to_string(copies.join("HubUnreal.uplugin")).unwrap(), "ancien");
        assert!(!old.exists());
        assert_eq!(plugin(&place.project, &engine), Plugin::Current);
        assert_eq!(std::fs::read_dir(old.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn echec_sans_rien_laisser() {
        let (_dir, place, engine) = bench("echo 'error: il manque un outil'; exit 6");
        let f = go(&place, &engine).unwrap_err();
        assert!(f.error.detail.contains("il manque un outil"), "{f:?}");
        assert!(!place.project.with_file_name("Plugins").exists());

        let busy = Place { in_use: |_| true, ..place.clone() };
        assert_eq!(go(&busy, &engine).unwrap_err().kind, Kind::InUse);

        let elsewhere = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), place.project.with_file_name("Plugins")).unwrap();
        assert!(go(&place, &engine).unwrap_err().error.message.contains("lien"));
    }

    #[test]
    fn annulation() {
        let (_dir, place, engine) = bench("sleep 30");
        let mut op = install_plugin(place.clone(), engine, || {}).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        op.cancel();
        let start = std::time::Instant::now();
        let done = loop {
            if let Some(done) = op.poll() {
                break done;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert!(done.unwrap_err().kind == Kind::Cancelled && start.elapsed().as_secs() < 5);
        assert!(!folder(&place.project).exists());
    }

    /// Avec un vrai moteur : `UEHUB_MOTEUR=<dossier> cargo test -p hub-core vrai_moteur -- --ignored`
    #[test]
    #[ignore = "demande Unreal, dure une minute"]
    fn vrai_moteur() {
        let (_dir, place, _) = bench("");
        let engine = crate::projects::engines::at(crate::projects::Kind::Unreal, Path::new(&std::env::var_os("UEHUB_MOTEUR").unwrap())).unwrap();
        go(&place, &engine).unwrap();
        assert_eq!(plugin(&place.project, &engine), Plugin::Current);
    }
}
