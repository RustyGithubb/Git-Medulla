//! Projets Unity : version demandée, écran de lancement, et éditeurs installés.
//!
//! Unity Hub range ses éditeurs dans un dossier par version ; il note ailleurs ceux ajoutés à la main.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::Project;
use super::engines::{Engine, Version};
use crate::{Error, Result};

/// Dossier qui désigne un projet Unity.
pub(crate) const SETTINGS: &str = "ProjectSettings";
const VERSION: &str = "ProjectVersion.txt";
/// Dossiers recréés par Unity, à la racine d'un projet.
pub(crate) const RECREATED: [&str; 7] = ["Library", "Temp", "Logs", "Obj", "UserSettings", "MemoryCaptures", "Recordings"];

/// Le dossier est-il un projet Unity ?
pub(super) fn is_root(dir: &Path) -> bool {
    dir.join(SETTINGS).join(VERSION).is_file()
}

/// `file` : dossier `ProjectSettings`.
pub(super) fn read(file: &Path) -> Project {
    let path = file.join(VERSION);
    let (engine_association, problem) = match std::fs::read_to_string(&path) {
        Ok(text) => (wanted(&text), None),
        Err(e) => (None, Some(Error::new("Impossible de lire le fichier du projet. Vérifie ses droits d'accès.", format!("{} : {e}", path.display())))),
    };
    Project { name: super::name(file), file: file.to_path_buf(), engine_association, problem }
}

/// Version écrite dans `ProjectVersion.txt`.
fn wanted(text: &str) -> Option<String> {
    let version = text.lines().find_map(|l| l.trim_start_matches('\u{feff}').strip_prefix("m_EditorVersion:"))?.trim();
    (!version.is_empty()).then(|| version.to_owned())
}

/// « 2022.3.10f1 », seul ou suivi d'autre chose qu'une lettre ou un chiffre.
pub(super) fn version(text: &str) -> Option<Version> {
    let number = |s: &mut &str| -> Option<u32> {
        let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        let n = s[..end].parse().ok()?;
        *s = &s[end..];
        Some(n)
    };
    let mut rest = text;
    let major = number(&mut rest)?;
    rest = rest.strip_prefix('.')?;
    let minor = number(&mut rest)?;
    rest = rest.strip_prefix('.')?;
    let patch = number(&mut rest)?;
    let letter = rest.chars().next().filter(|c| matches!(c, 'a' | 'b' | 'f' | 'p' | 'x'))?;
    rest = &rest[1..];
    let release = Some((letter, number(&mut rest)?));
    // La Chine a ses versions, « 2022.3.10f1c1 » : le reste est laissé de côté.
    Some(Version { major, minor, patch, release })
}

pub(super) fn program(dir: &Path) -> PathBuf {
    dir.join("Editor").join(if cfg!(windows) { "Unity.exe" } else { "Unity" })
}

/// Vérifie qu'un dossier contient un éditeur Unity. `id` : version demandée, vide pour n'importe laquelle.
pub(super) fn check(id: &str, dir: &Path) -> Result<Engine> {
    // Le dossier « Editor » lui-même, choisi à la main.
    let dir = if !program(dir).is_file() && dir.file_name().is_some_and(|n| n == "Editor") { dir.parent().unwrap_or(dir) } else { dir };
    if !program(dir).is_file() {
        return Err(Error::new(
            "Ce dossier ne contient pas d'éditeur Unity. Choisis le dossier de la version, qui contient « Editor ».",
            format!("{} : fichier absent", program(dir).display()),
        ));
    }
    let named = dir.file_name().and_then(|n| version(&n.to_string_lossy()));
    let version = named
        .or_else(|| inside(dir))
        .ok_or_else(|| Error::new("La version de cet éditeur Unity est introuvable. Donne au dossier le nom de sa version, comme « 2022.3.10f1 ».", dir.display()))?;
    if !id.is_empty() && self::version(id) != Some(version) {
        // Un autre éditeur convertirait le projet, sans retour possible.
        return Err(Error::new(format!("Ce dossier contient Unity {version}, mais il faut Unity {id}."), format!("{} : version {version}", dir.display())));
    }
    Ok(Engine { kind: super::Kind::Unity, dir: dir.to_path_buf(), version })
}

/// Version écrite au début d'un fichier livré avec chaque éditeur.
fn inside(dir: &Path) -> Option<Version> {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(dir.join("Editor/Data/Resources/unity_builtin_extra")).ok()?.take(128).read_to_end(&mut head).ok()?;
    head.split(|b| !b.is_ascii_graphic()).filter_map(|s| std::str::from_utf8(s).ok()).find_map(version)
}

/// Dossiers des éditeurs de cette machine. Les listes illisibles sont dans la seconde partie.
pub(super) fn detect() -> (Vec<PathBuf>, Vec<Error>) {
    let Some(dirs) = directories::BaseDirs::new() else { return Default::default() };
    let home = dirs.home_dir();
    let (mut roots, mut settings) = (Vec::new(), Vec::new());
    if cfg!(windows) {
        roots.extend(["ProgramFiles", "ProgramW6432"].into_iter().filter_map(std::env::var_os).map(|d| PathBuf::from(d).join("Unity/Hub/Editor")));
        settings.push(dirs.config_dir().join("UnityHub"));
    } else {
        // Dossier personnel en dur : `XDG_CONFIG_HOME` est différent dans un Flatpak.
        roots.push(home.join("Unity/Hub/Editor"));
        settings.extend([home.join(".config/unityhub"), home.join(".var/app/com.unity.UnityHub/config/unityhub")]);
    }
    listed(roots, &settings)
}

fn listed(mut roots: Vec<PathBuf>, settings: &[PathBuf]) -> (Vec<PathBuf>, Vec<Error>) {
    let (mut found, mut problems) = (Vec::new(), Vec::new());
    let mut read = |file: PathBuf| -> Option<Value> {
        let answer = match std::fs::read(&file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(e) => Err(e.to_string()),
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
        };
        answer
            .map_err(|e| problems.push(Error::new("Une liste d'Unity Hub est illisible. Choisis le dossier de l'éditeur dans les réglages.", format!("{} : {e}", file.display()))))
            .ok()
    };
    for dir in settings {
        // Dossier d'installation choisi dans Unity Hub.
        if let Some(Value::String(path)) = read(dir.join("secondaryInstallPath.json"))
            && !path.is_empty()
        {
            roots.push(path.into());
        }
        for name in ["editors-v2.json", "editors.json"] {
            if let Some(list) = read(dir.join(name)) {
                programs(&list, &mut found);
            }
        }
    }
    for root in roots {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path()).collect();
        dirs.sort();
        found.extend(dirs);
    }
    found.retain(|d| program(d).is_file());
    let mut seen = std::collections::HashSet::new();
    found.retain(|d| seen.insert(d.clone()));
    (found, problems)
}

/// Chaque `location` d'une liste d'Unity Hub, quelle que soit la forme du reste : c'est le programme.
fn programs(value: &Value, found: &mut Vec<PathBuf>) {
    match value {
        Value::Array(all) => all.iter().for_each(|v| programs(v, found)),
        Value::Object(all) => {
            for (key, v) in all {
                match v {
                    Value::String(path) if key == "location" => found.extend(Path::new(path).ancestors().nth(2).map(Path::to_path_buf)),
                    Value::Array(paths) if key == "location" => {
                        found.extend(paths.iter().filter_map(|p| Path::new(p.as_str()?).ancestors().nth(2)).map(Path::to_path_buf));
                    }
                    _ => programs(v, found),
                }
            }
        }
        _ => {}
    }
}

/// Images de l'écran de lancement du projet : son fond, puis ses logos. Vide s'il garde celui d'Unity.
pub(super) fn splash(root: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(root.join(SETTINGS).join("ProjectSettings.asset")) else { return Vec::new() };
    let wanted = splash_ids(&text);
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut found = vec![None; wanted.len()];
    let mut todo = vec![root.join("Assets")];
    while let Some(dir) = todo.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                todo.push(path);
                continue;
            }
            // `Fond.png.meta` porte l'identifiant de `Fond.png`.
            let Some(image) = path.to_str().and_then(|p| p.strip_suffix(".meta")).map(PathBuf::from) else { continue };
            if !image.extension().is_some_and(|e| ["png", "jpg", "jpeg", "bmp"].iter().any(|i| e.eq_ignore_ascii_case(i))) {
                continue;
            }
            let id = std::fs::read_to_string(&path).ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("guid:")).map(|g| g.trim().to_owned()));
            if let Some(n) = id.and_then(|id| wanted.iter().position(|w| *w == id)) {
                found[n] = Some(image);
                if found.iter().all(Option::is_some) {
                    return found.into_iter().flatten().collect();
                }
            }
        }
    }
    found.into_iter().flatten().collect()
}

fn splash_ids(text: &str) -> Vec<String> {
    let id = |line: &str| {
        let id = line.split_once("guid:")?.1.trim_start().split([',', '}']).next()?.trim();
        // Des zéros devant : une image livrée avec Unity.
        (id.len() == 32 && !id.starts_with("0000000000")).then(|| id.to_owned())
    };
    let starting = |start: &str| text.lines().filter(|l| l.trim_start().trim_start_matches("- ").starts_with(start)).filter_map(id).collect::<Vec<_>>();
    let mut all = [starting("splashScreenBackgroundSourceLandscape:"), starting("logo:")].concat();
    let mut seen = std::collections::HashSet::new();
    all.retain(|i| seen.insert(i.clone()));
    all
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn editor(root: &Path, name: &str) -> PathBuf {
        let dir = root.join(name);
        std::fs::create_dir_all(dir.join("Editor/Data/Resources")).unwrap();
        std::fs::write(program(&dir), "").unwrap();
        dir
    }

    #[test]
    fn version_lue_telle_quelle() {
        let text = "m_EditorVersion: 2022.3.10f1\nm_EditorVersionWithRevision: 2022.3.10f1 (ff3792e53c62)\n";
        assert_eq!(wanted(text).as_deref(), Some("2022.3.10f1"));
        assert_eq!(wanted("\u{feff}m_EditorVersion: 6000.0.23f1\r\n").as_deref(), Some("6000.0.23f1"));
        assert_eq!(wanted("m_EditorVersion:\n"), None);
        for good in ["2022.3.10f1", "6000.0.23b12", "2019.4.0a1"] {
            assert_eq!(version(good).unwrap().to_string(), good);
        }
        for bad in ["", "Hub", "5.7", "2022.3.10", "2022.3.f1", "2022.3.10é1"] {
            assert!(version(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn editeur_reconnu_par_son_dossier_ou_son_contenu() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = editor(tmp.path(), "2022.3.10f1");
        assert_eq!(check("2022.3.10f1", &dir).unwrap().version.to_string(), "2022.3.10f1");
        assert_eq!(check("", &dir.join("Editor")).unwrap().dir, dir, "le dossier Editor lui-même");
        assert!(check("2022.3.11f1", &dir).unwrap_err().message.contains("il faut Unity 2022.3.11f1"));
        assert!(check("", tmp.path()).is_err());
        let other = editor(tmp.path(), "à moi");
        assert!(check("", &other).unwrap_err().message.contains("version"));
        std::fs::write(other.join("Editor/Data/Resources/unity_builtin_extra"), b"\0\0\x01\x16\0\0\x006000.0.23f1\0\x13\0").unwrap();
        assert_eq!(check("", &other).unwrap().version.to_string(), "6000.0.23f1");
    }

    #[test]
    fn listes_d_unity_hub() {
        let tmp = tempfile::tempdir().unwrap();
        let (home, second, own) = (tmp.path().join("Editor"), tmp.path().join("Autre disque"), tmp.path().join("À part"));
        let all = [editor(&own, "2021.3.1f1"), editor(&home, "2022.3.10f1"), editor(&second, "6000.0.23f1")];
        std::fs::create_dir_all(home.join("pas un éditeur")).unwrap();
        let settings = tmp.path().join("unityhub");
        std::fs::create_dir(&settings).unwrap();
        let write = |name: &str, v: Value| std::fs::write(settings.join(name), v.to_string()).unwrap();
        write("secondaryInstallPath.json", serde_json::json!(second));
        write("editors-v2.json", serde_json::json!({ "schema_version": "v2", "data": [{ "version": "2021.3.1f1", "location": [program(&all[0])], "manual": true }] }));
        // L'ancienne forme, pour le même éditeur.
        write("editors.json", serde_json::json!({ "2021.3.1f1": { "location": [program(&all[0])] } }));
        let (found, problems) = listed(vec![home, tmp.path().join("absent")], std::slice::from_ref(&settings));
        assert_eq!((found, problems.len()), (all.to_vec(), 0));
        std::fs::write(settings.join("editors.json"), "{").unwrap();
        assert_eq!(listed(Vec::new(), &[settings]).1.len(), 1);
    }

    #[test]
    fn ecran_de_lancement_du_projet() {
        let tmp = tempfile::tempdir().unwrap();
        let (back, logo) = ("0123456789abcdef0123456789abcdef", "fedcba9876543210fedcba9876543210");
        let write = |name: &str, text: String| {
            let path = tmp.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("Assets/Images/Logo.png.meta", format!("fileFormatVersion: 2\nguid: {logo}\n"));
        write("Assets/Images/Fond.jpg.meta", format!("fileFormatVersion: 2\nguid: {back}\n"));
        write("Assets/Autre.png.meta", "fileFormatVersion: 2\nguid: 11111111111111111111111111111111\n".into());
        let settings = |logo: &str| {
            format!(
                "PlayerSettings:\n  splashScreenBackgroundSourceLandscape: {{fileID: 2800000, guid: {back}, type: 3}}\n  m_SplashScreenLogos:\n  - logo: {{fileID: 21300000, guid: {logo}, type: 3}}\n    duration: 2\n  bundleVersion: 1\n"
            )
        };
        write("ProjectSettings/ProjectSettings.asset", settings(logo));
        assert_eq!(splash(tmp.path()), ["Assets/Images/Fond.jpg", "Assets/Images/Logo.png"].map(|p| tmp.path().join(p)));
        // Celui d'Unity n'est pas celui du projet.
        write("ProjectSettings/ProjectSettings.asset", settings("0000000000000000e000000000000000").replace(back, "0000000000000000f000000000000000"));
        assert!(splash(tmp.path()).is_empty());
    }
}
