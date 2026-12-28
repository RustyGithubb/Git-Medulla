//! Moteurs Unreal et Unity de la machine : détection, choix à la main, et moteur de chaque projet.
//!
//! La détection lit les mêmes emplacements que l'éditeur (`DesktopPlatformLinux.cpp` et
//! `DesktopPlatformWindows.cpp` d'Unreal 5.7.4), sans rien y écrire.

#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(any(windows, test))]
mod windows;

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::{Kind, Project, unity, uproject::decode};
use crate::config::{Config, OtherEngine};
use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Version {
    #[serde(rename = "MajorVersion")]
    pub major: u32,
    #[serde(rename = "MinorVersion")]
    pub minor: u32,
    #[serde(rename = "PatchVersion")]
    pub patch: u32,
    /// Fin d'une version d'Unity : « f1 ».
    #[serde(skip)]
    pub release: Option<(char, u32)>,
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        self.release.map_or(Ok(()), |(letter, n)| write!(f, "{letter}{n}"))
    }
}

/// Un moteur présent sur le disque.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Engine {
    pub kind: Kind,
    /// Dossier qui contient `Engine`, ou `Editor` pour Unity.
    pub dir: PathBuf,
    pub version: Version,
}

impl Engine {
    /// « Unreal 5.7.4 ».
    pub fn name(&self) -> String {
        format!("{} {}", self.kind.editor(), self.version)
    }
}

/// Identifiant (« UE_5.7 », ou identifiant d'un moteur compilé soi-même) et dossier.
type Entry = (String, PathBuf);

/// Moteurs déclarés sur la machine. Leur dossier peut avoir disparu depuis.
#[derive(Debug, Default)]
pub struct Detected {
    entries: Vec<Entry>,
    /// Dossiers des éditeurs Unity.
    unity: Vec<PathBuf>,
    /// Listes de moteurs qui n'ont pas pu être lues.
    pub warnings: Vec<Error>,
}

impl Detected {
    /// Ajoute les moteurs d'un fichier du système. Fichier absent : rien à ajouter.
    #[cfg(any(target_os = "linux", windows, test))]
    fn add_file(&mut self, file: &Path, parse: fn(&str) -> std::result::Result<Vec<Entry>, String>) {
        let read = match std::fs::read(file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) => Err(e.to_string()),
            Ok(bytes) => decode(&bytes).and_then(|text| parse(&text)),
        };
        match read {
            Ok(entries) => self.entries.extend(entries),
            Err(e) => {
                self.warnings.push(Error::new("La liste des moteurs Unreal est illisible. Choisis le dossier du moteur dans les réglages.", format!("{} : {e}", file.display())))
            }
        }
    }
}

/// Lit les moteurs déclarés sur la machine.
pub fn detect() -> Detected {
    #[cfg(target_os = "linux")]
    let mut out = linux::detect();
    #[cfg(windows)]
    let mut out = windows::detect();
    #[cfg(not(any(target_os = "linux", windows)))]
    let mut out = Detected::default();
    let (dirs, problems) = unity::detect();
    out.unity = dirs;
    out.warnings.extend(problems);
    out
}

/// Le projet ne dit pas quel moteur il lui faut.
pub fn unspecified(project: &Project) -> bool {
    project.engine_association.as_deref().is_none_or(|a| normalize(a).is_empty())
}

/// Moteur d'un projet, choix faits à la main compris.
pub fn resolve_project(project: &Project, config: &Config, detected: &Detected) -> Result<Engine> {
    let kind = project.kind();
    if kind == Kind::Plain {
        return Err(Error::new("Ce projet s'ouvre sans moteur.", "dépôt sans moteur"));
    }
    let association = normalize(project.engine_association.as_deref().unwrap_or_default());
    // Moteur supprimé depuis : celui que le projet demande reprend sa place.
    if let Some(engine) = config.other_engines.get(&project.file).filter(|o| o.association == association).and_then(|o| check(kind, "", &o.dir).ok()) {
        return Ok(engine);
    }
    match config.project_engines.get(&project.file) {
        Some(dir) if unspecified(project) => check(kind, "", dir),
        _ => resolve(kind, project.engine_association.as_deref(), &config.engines, detected),
    }
}

/// Choisit le moteur d'un projet : pour lui seul s'il n'en indique aucun, sinon pour tous ceux qui
/// ont la même `EngineAssociation`. Dossier refusé : les réglages ne changent pas.
pub fn choose_for(config: &mut Config, project: &Project, dir: &Path) -> Result<Engine> {
    match &project.engine_association {
        Some(association) if !unspecified(project) => choose(config, project.kind(), association, dir),
        _ => {
            let engine = check(project.kind(), "", dir)?;
            config.project_engines.insert(project.file.clone(), engine.dir.clone());
            Ok(engine)
        }
    }
}

/// Version que le projet demande, si elle est écrite et différente de celle de `engine`.
/// Vrai avec elle si celle de `engine` est plus récente.
pub fn differs(project: &Project, engine: &Engine) -> Option<(String, bool)> {
    let id = normalize(project.engine_association.as_deref()?);
    if project.kind() == Kind::Unity {
        let order = |v: Version| (v.major, v.minor, v.patch, v.release);
        let wanted = unity::version(&id)?;
        return (wanted != engine.version).then(|| (wanted.to_string(), order(engine.version) > order(wanted)));
    }
    let (wanted, got) = (wanted_version(&id)?, (engine.version.major, engine.version.minor));
    (wanted != got).then(|| (format!("{}.{}", wanted.0, wanted.1), got > wanted))
}

/// Retient ce moteur pour ce projet seul, même d'une autre version que la sienne.
/// Choisir celui qu'il aurait de toute façon annule un choix précédent.
pub fn always(config: &mut Config, project: &Project, detected: &Detected, dir: &Path) -> Result<Engine> {
    let engine = check(project.kind(), "", dir)?;
    if unspecified(project) {
        config.project_engines.insert(project.file.clone(), engine.dir.clone());
        return Ok(engine);
    }
    config.other_engines.remove(&project.file);
    if resolve_project(project, config, detected).is_ok_and(|e| e.dir == engine.dir) {
        return Ok(engine);
    }
    let association = normalize(project.engine_association.as_deref().unwrap_or_default());
    config.other_engines.insert(project.file.clone(), OtherEngine { association, dir: engine.dir.clone() });
    Ok(engine)
}

/// Moteurs utilisables de la machine, déclarés ou choisis à la main ; les plus récents devant. Lit le disque.
pub fn installed(config: &Config, detected: &Detected) -> Vec<Engine> {
    let dirs = detected
        .entries
        .iter()
        .map(|e| &e.1)
        .chain(&detected.unity)
        .chain(config.engines.values())
        .chain(config.project_engines.values())
        .chain(config.other_engines.values().map(|o| &o.dir));
    let mut seen = std::collections::HashSet::new();
    let mut all: Vec<Engine> = dirs
        .filter(|d| seen.insert(d.canonicalize().unwrap_or_else(|_| d.to_path_buf())))
        .filter_map(|d| check(Kind::Unreal, "", d).or_else(|_| check(Kind::Unity, "", d)).ok())
        .collect();
    all.sort_by_key(|e| std::cmp::Reverse((e.version.major, e.version.minor, e.version.patch)));
    all
}

/// Moteur d'un dossier, quelle que soit sa version. Rien n'est enregistré.
pub fn at(kind: Kind, dir: &Path) -> Result<Engine> {
    check(kind, "", dir)
}

/// Trouve le moteur demandé : d'abord celui choisi à la main, puis ceux de la machine.
fn resolve(kind: Kind, association: Option<&str>, manual: &BTreeMap<String, PathBuf>, detected: &Detected) -> Result<Engine> {
    let id = normalize(association.unwrap_or_default());
    if id.is_empty() {
        return Err(Error::new(format!("Ce projet n'indique pas sa version d'{}. Choisis celle à utiliser.", kind.editor()), "version absente ou vide"));
    }
    // Un éditeur Unity porte sa version : `check` écarte les autres.
    let (epic, unity) = if kind == Kind::Unity { (&[][..], &detected.unity[..]) } else { (&detected.entries[..], &[][..]) };
    let declared = epic.iter().filter(|(i, _)| normalize(i) == id).map(|(_, dir)| dir).chain(unity);
    let mut tried = Vec::new();
    for dir in manual.get(&id).into_iter().chain(declared) {
        match check(kind, &id, dir) {
            Ok(engine) => return Ok(engine),
            Err(e) => tried.push(e.detail),
        }
    }
    let message = match wanted_version(&id) {
        _ if kind == Kind::Unity => format!("Unity {id} est introuvable. Choisis la version à utiliser."),
        Some((major, minor)) => format!("Unreal {major}.{minor} est introuvable. Choisis la version à utiliser."),
        None => "Le moteur compilé de ce projet est introuvable. Choisis la version à utiliser.".into(),
    };
    if tried.is_empty() {
        tried.push("aucun moteur déclaré pour ce projet".into());
    }
    Err(Error::new(message, format!("version « {} » : {}", association.unwrap_or_default(), tried.join(" ; "))))
}

/// Associe un dossier choisi à la main aux projets qui ont cette `EngineAssociation`.
/// Dossier refusé : les réglages ne changent pas.
fn choose(config: &mut Config, kind: Kind, association: &str, dir: &Path) -> Result<Engine> {
    let id = normalize(association);
    let engine = check(kind, &id, dir)?;
    config.engines.insert(id, engine.dir.clone());
    Ok(engine)
}

/// « UE_5.7 » et « 5.7 » désignent le même moteur ; un identifiant s'écrit avec ou sans accolades.
fn normalize(association: &str) -> String {
    let id = association.trim();
    id.strip_prefix("UE_").unwrap_or(id).trim_matches(['{', '}']).to_lowercase()
}

/// « 5.7 » → (5, 7). `None` pour un moteur compilé soi-même.
fn wanted_version(id: &str) -> Option<(u32, u32)> {
    let (major, minor) = id.split_once('.')?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}

/// Vérifie qu'un dossier contient bien le moteur demandé.
fn check(kind: Kind, id: &str, dir: &Path) -> Result<Engine> {
    if kind == Kind::Unity {
        return unity::check(id, dir);
    }
    let file = dir.join("Engine/Build/Build.version");
    let version: Version = std::fs::read(&file)
        .map_err(|e| e.to_string())
        .and_then(|b| decode(&b))
        .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
        .map_err(|e| Error::new("Ce dossier ne contient pas de moteur Unreal. Choisis le dossier qui contient « Engine ».", format!("{} : {e}", file.display())))?;
    if !dir.join("Engine/Binaries").is_dir() {
        return Err(Error::new("Ce moteur Unreal est incomplet. Réinstalle-le, ou choisis un autre dossier.", format!("{} : dossier Engine/Binaries absent", dir.display())));
    }
    match wanted_version(id) {
        // Un autre moteur convertirait le projet, sans retour possible.
        Some((major, minor)) if (major, minor) != (version.major, version.minor) => {
            Err(Error::new(format!("Ce dossier contient Unreal {version}, mais il faut Unreal {major}.{minor}."), format!("{} : version {version}", dir.display())))
        }
        _ => Ok(Engine { kind: Kind::Unreal, dir: dir.to_path_buf(), version }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/moteurs")
    }

    fn engine_574() -> PathBuf {
        fixtures().join("Unreal Engine 5.7.4")
    }

    fn detected(entries: &[(&str, PathBuf)]) -> Detected {
        Detected { entries: entries.iter().map(|(i, d)| (i.to_string(), d.clone())).collect(), ..Detected::default() }
    }

    #[test]
    fn cle_ue_et_numero_designent_le_meme_moteur() {
        let e = resolve(Kind::Unreal, Some("5.7"), &BTreeMap::new(), &detected(&[("UE_5.7", engine_574())])).unwrap();
        assert_eq!(e.dir, engine_574());
        assert_eq!(e.version.to_string(), "5.7.4");
    }

    #[test]
    fn identifiant_compile_avec_ou_sans_accolades() {
        let d = detected(&[("0a1b2c3d-0000-4000-8000-000000000001", engine_574())]);
        assert!(resolve(Kind::Unreal, Some("{0A1B2C3D-0000-4000-8000-000000000001}"), &BTreeMap::new(), &d).is_ok());
        assert!(resolve(Kind::Unreal, Some("{0A1B2C3D-0000-4000-8000-000000000002}"), &BTreeMap::new(), &d).is_err());
    }

    #[test]
    fn dossier_disparu_puis_choix_manuel() {
        let gone = fixtures().join("dossier déplacé");
        let d = detected(&[("UE_5.7", gone.clone())]);
        let mut config = Config::default();

        let err = resolve(Kind::Unreal, Some("5.7"), &config.engines, &d).unwrap_err();
        assert!(err.message.contains("Unreal 5.7 est introuvable"));
        assert!(err.detail.contains(&gone.display().to_string()));

        choose(&mut config, Kind::Unreal, "5.7", &engine_574()).unwrap();
        assert_eq!(resolve(Kind::Unreal, Some("5.7"), &config.engines, &d).unwrap().dir, engine_574());
    }

    #[test]
    fn choix_manuel_prioritaire_et_repli_s_il_disparait() {
        let other = tempfile::tempdir().unwrap();
        let build = other.path().join("Engine/Build");
        std::fs::create_dir_all(&build).unwrap();
        std::fs::create_dir(other.path().join("Engine/Binaries")).unwrap();
        std::fs::write(build.join("Build.version"), r#"{ "MajorVersion": 5, "MinorVersion": 7, "PatchVersion": 1 }"#).unwrap();
        let d = detected(&[("UE_5.7", engine_574())]);
        let mut config = Config::default();
        choose(&mut config, Kind::Unreal, "5.7", other.path()).unwrap();

        assert_eq!(resolve(Kind::Unreal, Some("5.7"), &config.engines, &d).unwrap().dir, other.path());
        std::fs::remove_dir_all(other.path()).unwrap();
        assert_eq!(resolve(Kind::Unreal, Some("5.7"), &config.engines, &d).unwrap().dir, engine_574());
    }

    #[test]
    fn mauvais_dossier_refuse_sans_changer_les_reglages() {
        let mut config = Config::default();
        assert!(choose(&mut config, Kind::Unreal, "5.7", &fixtures()).unwrap_err().message.contains("ne contient pas"));
        assert!(choose(&mut config, Kind::Unreal, "5.6", &engine_574()).unwrap_err().message.contains("5.7.4"));
        assert_eq!(config, Config::default());
    }

    #[test]
    fn projet_sans_association() {
        assert!(resolve(Kind::Unreal, None, &BTreeMap::new(), &detected(&[("", engine_574())])).unwrap_err().message.contains("n'indique pas"));
    }

    #[test]
    fn moteur_incomplet_refuse() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("Engine/Build")).unwrap();
        std::fs::copy(engine_574().join("Engine/Build/Build.version"), dir.path().join("Engine/Build/Build.version")).unwrap();
        let mut config = Config::default();
        assert!(choose(&mut config, Kind::Unreal, "5.7", dir.path()).unwrap_err().message.contains("incomplet"));
        // Un reste de moteur désinstallé ne cache pas le bon.
        let d = detected(&[("UE_5.7", dir.path().to_path_buf()), ("UE_5.7", engine_574())]);
        assert_eq!(resolve(Kind::Unreal, Some("5.7"), &config.engines, &d).unwrap().dir, engine_574());
    }

    #[test]
    fn liste_absente_ou_illisible() {
        let dir = tempfile::tempdir().unwrap();
        let mut d = Detected::default();
        d.add_file(&dir.path().join("absent"), windows::parse_launcher);
        assert!(d.warnings.is_empty() && d.entries.is_empty());

        let broken = dir.path().join("LauncherInstalled.dat");
        std::fs::write(&broken, "{ \"InstallationList\": ").unwrap();
        d.add_file(&broken, windows::parse_launcher);
        assert_eq!(d.warnings.len(), 1);
    }

    #[test]
    fn projet_sans_version_a_son_propre_moteur() {
        let project = |name: &str, association: Option<&str>| Project {
            name: name.into(),
            file: format!("/jeux/{name}.uproject").into(),
            engine_association: association.map(Into::into),
            problem: None,
        };
        let (none, other, known) = (project("Été", None), project("Autre", None), project("Connu", Some("5.7")));
        let mut config = Config::default();
        assert!(choose_for(&mut config, &none, Path::new("/absent")).is_err());
        assert_eq!(config, Config::default());

        choose_for(&mut config, &none, &engine_574()).unwrap();
        assert_eq!(resolve_project(&none, &config, &Detected::default()).unwrap().dir, engine_574());
        assert!(resolve_project(&other, &config, &Detected::default()).is_err(), "le choix ne vaut que pour ce projet");
        assert!(resolve_project(&known, &config, &Detected::default()).is_err());
        choose_for(&mut config, &known, &engine_574()).unwrap();
        assert_eq!(config.engines.len(), 1);

        // Moteur supprimé depuis.
        config.project_engines.insert(none.file.clone(), "/absent".into());
        assert!(resolve_project(&none, &config, &Detected::default()).is_err());
    }

    #[test]
    fn autre_version_retenue_pour_un_seul_projet() {
        let project = |name: &str, association: &str| Project {
            name: name.into(),
            file: format!("/jeux/{name}.uproject").into(),
            engine_association: Some(association.into()),
            problem: None,
        };
        let (mine, other) = (project("Phare", "5.6"), project("Port", "5.6"));
        let (mut config, none) = (Config::default(), Detected::default());
        assert!(always(&mut config, &mine, &none, Path::new("/absent")).is_err());
        assert_eq!(config, Config::default());

        always(&mut config, &mine, &none, &engine_574()).unwrap();
        assert_eq!(resolve_project(&mine, &config, &none).unwrap().dir, engine_574());
        assert!(resolve_project(&other, &config, &none).is_err());
        assert_eq!(installed(&config, &none).len(), 1);
        // Le projet demande une autre version depuis : le choix ne vaut plus.
        assert!(resolve_project(&Project { engine_association: Some("5.8".into()), ..mine }, &config, &none).is_err());

        // Son propre moteur : rien à retenir.
        let own = project("Quai", "5.7");
        let mut config = Config::default();
        always(&mut config, &own, &detected(&[("UE_5.7", engine_574())]), &engine_574()).unwrap();
        assert_eq!(config, Config::default());
    }
}
