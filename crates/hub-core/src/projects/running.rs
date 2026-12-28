//! L'éditeur est-il ouvert sur un projet ? Même lancé sans le Hub.

use std::path::Path;

#[cfg(any(windows, target_os = "linux"))]
use super::Kind;

/// Cherche un éditeur lancé avec ce projet.
#[cfg(target_os = "linux")]
pub fn is_open(project: &Path) -> bool {
    let kind = Kind::of(project);
    // Unity reçoit le dossier du projet.
    let project = match kind {
        Kind::Unreal => project,
        Kind::Unity => project.parent().unwrap_or(project),
        Kind::Plain => return false,
    };
    let project = project.canonicalize().unwrap_or_else(|_| project.to_path_buf());
    let Ok(list) = std::fs::read_dir("/proc") else { return false };
    list.flatten().any(|process| {
        // Les programmes des autres utilisateurs sont illisibles : ils ne tiennent pas ce projet.
        let Ok(line) = std::fs::read(process.path().join("cmdline")) else { return false };
        uses(kind, &line, &project, || std::fs::read_link(process.path().join("cwd")).ok())
    })
}

/// `line` : arguments séparés par des zéros.
#[cfg(target_os = "linux")]
fn uses(kind: Kind, line: &[u8], project: &Path, folder: impl Fn() -> Option<std::path::PathBuf>) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let mut args = line.split(|b| *b == 0).map(|a| Path::new(std::ffi::OsStr::from_bytes(a)));
    let program = args.next().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let same = |a: &Path| {
        let full = if a.is_absolute() { a.to_path_buf() } else { folder().unwrap_or_default().join(a) };
        full.canonicalize().unwrap_or(full) == project
    };
    if kind == Kind::Unity {
        // Unity Hub écrit « -projectpath ».
        return program == "Unity" && args.skip_while(|a| !a.as_os_str().eq_ignore_ascii_case("-projectPath")).nth(1).is_some_and(same);
    }
    program.starts_with("UnrealEditor") && args.filter(|a| a.extension().is_some_and(|e| e.eq_ignore_ascii_case("uproject"))).any(same)
}

/// Unreal garde son journal ouvert en écriture, et Unity son verrou : sans partage, l'ouvrir échoue alors.
#[cfg(windows)]
pub fn is_open(project: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let (Some(dir), Some(name)) = (project.parent(), project.file_stem()) else { return false };
    let file = match Kind::of(project) {
        Kind::Unreal => {
            let mut log = name.to_os_string();
            log.push(".log");
            dir.join("Saved").join("Logs").join(log)
        }
        Kind::Unity => dir.join("Temp").join("UnityLockfile"),
        Kind::Plain => return false,
    };
    std::fs::File::options().read(true).share_mode(0).open(file).is_err_and(|e| e.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn is_open(_: &Path) -> bool {
    false
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn editeur_reconnu_par_ses_arguments() {
        let project = Path::new("/jeux/Forêt d'hiver/A.uproject");
        for (line, open) in [
            ("/ue/Engine/Binaries/Linux/UnrealEditor\0/jeux/Forêt d'hiver/A.uproject\0", true),
            ("UnrealEditor\0-log\0A.uproject\0", true),
            ("/ue/UnrealEditor\0/jeux/autre/A.uproject\0", false),
            ("/ue/UnrealEditor\0", false),
            ("/usr/bin/nano\0/jeux/Forêt d'hiver/A.uproject\0", false),
            ("", false),
        ] {
            assert_eq!(uses(Kind::Unreal, line.as_bytes(), project, || Some("/jeux/Forêt d'hiver".into())), open, "{line}");
        }
        assert!(!is_open(project));
        let project = Path::new("/jeux/Forêt d'hiver");
        for (line, open) in [
            ("/u/2022.3.10f1/Editor/Unity\0-projectPath\0/jeux/Forêt d'hiver\0", true),
            ("/u/Editor/Unity\0-useHub\0-projectpath\0/jeux/Forêt d'hiver/\0-cloudEnvironment\0", true),
            ("/u/Editor/Unity\0-projectPath\0/jeux/Autre\0", false),
            ("/u/Editor/Unity\0-projectPath\0", false),
            ("/usr/bin/nano\0-projectPath\0/jeux/Forêt d'hiver\0", false),
        ] {
            assert_eq!(uses(Kind::Unity, line.as_bytes(), project, || None), open, "{line}");
        }
    }
}
