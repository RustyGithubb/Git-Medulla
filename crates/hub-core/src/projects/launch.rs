//! Ouverture d'un projet dans Unreal ou Unity, ou de son dossier. Sans shell, arguments séparés.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use super::engines::Engine;
use super::{Kind, Project, unity};
use crate::{Error, Result, documents};

#[derive(Clone, Copy)]
enum System {
    #[cfg_attr(windows, allow(dead_code))]
    Linux,
    #[cfg_attr(not(windows), allow(dead_code))]
    Windows,
}

const CURRENT: System = if cfg!(windows) { System::Windows } else { System::Linux };

fn editor(engine: &Engine, system: System) -> PathBuf {
    if engine.kind == Kind::Unity {
        return unity::program(&engine.dir);
    }
    let bin = engine.dir.join("Engine").join("Binaries");
    match system {
        System::Linux => bin.join("Linux").join("UnrealEditor"),
        System::Windows => bin.join("Win64").join("UnrealEditor.exe"),
    }
}

fn editor_command(engine: &Engine, project: &Project, system: System) -> Command {
    let mut command = Command::new(editor(engine, system));
    match project.kind() {
        Kind::Unity => _ = command.arg("-projectPath").arg(project.file.parent().unwrap_or(&project.file)),
        _ => _ = command.arg(&project.file),
    }
    command
}

/// Ouvre le projet dans l'éditeur, qui continue si le Hub se ferme.
pub fn open_project(engine: &Engine, project: &Project) -> Result<Child> {
    let there = if project.kind() == Kind::Unity { project.file.is_dir() } else { project.file.is_file() };
    if !there {
        return Err(Error::new("Ce projet n'est plus à cet endroit. Relance la recherche.", format!("{} : fichier absent", project.file.display())));
    }
    let program = editor(engine, CURRENT);
    if !program.is_file() {
        return Err(Error::new(
            format!("Ce moteur {} est incomplet. Réinstalle-le, ou choisis un autre dossier dans les réglages.", engine.kind.editor()),
            format!("{} : fichier absent", program.display()),
        ));
    }
    spawn(editor_command(engine, project, CURRENT), &format!("{} n'a pas pu démarrer. Vérifie l'installation du moteur.", engine.kind.editor()))
}

/// Ouvre un dossier dans l'explorateur de fichiers du système.
pub fn open_folder(dir: &Path) -> Result<Child> {
    if !dir.is_dir() {
        return Err(Error::new("Ce dossier n'existe plus. Relance la recherche.", format!("{} : dossier absent", dir.display())));
    }
    spawn(system_command(dir), "Le dossier n'a pas pu être ouvert.")
}

/// Ouvre un document avec l'application par défaut du système. Seuls les formats de documents
/// sont acceptés : un script ou un programme serait exécuté.
pub fn open_document(file: &Path) -> Result<Child> {
    if documents::kind(file).is_none() {
        return Err(Error::new("Git Medulla n'ouvre que des documents.", format!("{} : format refusé", file.display())));
    }
    if !file.is_file() {
        return Err(Error::new("Ce document n'est plus à cet endroit.", format!("{} : fichier absent", file.display())));
    }
    spawn(system_command(file), "Le document n'a pas pu être ouvert.")
}

#[cfg(windows)]
fn system_command(path: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    let mut command = Command::new("explorer.exe");
    // Toujours entre guillemets : l'explorateur coupe un chemin non protégé à la virgule.
    let mut quoted = std::ffi::OsString::from("\"");
    quoted.push(path);
    quoted.push("\"");
    command.raw_arg(quoted);
    command
}

#[cfg(not(windows))]
fn system_command(path: &Path) -> Command {
    let mut command = Command::new("xdg-open");
    command.arg(path);
    command
}

fn spawn(mut command: Command, message: &str) -> Result<Child> {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Un Ctrl+C dans le terminal du Hub ne doit pas fermer l'éditeur.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn().map_err(|e| Error::new(message, format!("{} : {e}", command.get_program().display())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::engines::Version;

    fn engine(dir: &Path) -> Engine {
        Engine { kind: Kind::Unreal, dir: dir.into(), version: Version { major: 5, minor: 7, patch: 4, release: None } }
    }

    fn project(file: PathBuf) -> Project {
        Project { name: "Forêt d'hiver".into(), file, engine_association: Some("5.7".into()), problem: None }
    }

    #[test]
    fn commande_exacte_avec_accents_et_espaces() {
        let (engine, project) = (engine(Path::new("/Moteurs à moi/UE 5.7")), project("/Été 2026/Forêt d'hiver & $HOME.uproject".into()));
        for (system, tail) in [(System::Linux, "Engine/Binaries/Linux/UnrealEditor"), (System::Windows, "Engine/Binaries/Win64/UnrealEditor.exe")] {
            let c = editor_command(&engine, &project, system);
            assert_eq!(Path::new(c.get_program()), engine.dir.join(tail));
            assert_eq!(c.get_args().collect::<Vec<_>>(), [project.file.as_os_str()], "un seul argument, intact");
        }
    }

    #[test]
    fn unity_recoit_le_dossier_du_projet() {
        let tmp = tempfile::tempdir().unwrap();
        let engine = unity::check("", &unity::tests::editor(tmp.path(), "2022.3.10f1")).unwrap();
        let project = Project { name: "Été".into(), file: "/Été 2026/Mon jeu/ProjectSettings".into(), engine_association: None, problem: None };
        let c = editor_command(&engine, &project, CURRENT);
        assert_eq!(Path::new(c.get_program()), unity::program(&engine.dir));
        assert_eq!(c.get_args().collect::<Vec<_>>(), ["-projectPath", "/Été 2026/Mon jeu"]);
    }

    #[test]
    fn sans_editeur_ou_sans_projet_rien_ne_demarre() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Jeu.uproject");
        let absent = open_project(&engine(dir.path()), &project(file.clone())).unwrap_err();
        assert!(absent.message.contains("n'est plus à cet endroit"));
        std::fs::write(&file, "{}").unwrap();
        let incomplet = open_project(&engine(dir.path()), &project(file)).unwrap_err();
        assert!(incomplet.message.contains("incomplet"));
        assert!(incomplet.detail.contains("UnrealEditor"));
        assert!(open_folder(&dir.path().join("absent")).is_err());
        assert!(open_document(&dir.path().join("absent.pdf")).is_err());
        let script = dir.path().join("piège.sh");
        std::fs::write(&script, "").unwrap();
        assert!(open_document(&script).unwrap_err().detail.contains("refusé"));
    }
}
