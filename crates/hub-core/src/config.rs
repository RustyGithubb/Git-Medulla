//! Réglages propres à la machine. Rien n'est écrit dans les projets.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Error, Result, paths};

/// Version du format de `config.toml`.
pub const SCHEMA: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OtherEngine {
    /// Version que le projet demandait lors du choix. S'il en demande une autre depuis, le choix ne vaut plus.
    pub association: String,
    pub dir: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub schema: u32,
    /// Dossiers où chercher des projets.
    pub scan_dirs: Vec<PathBuf>,
    /// Projets épinglés (chemin du `.uproject`).
    pub pinned: BTreeSet<PathBuf>,
    /// Projets masqués (chemin du `.uproject`).
    pub hidden: BTreeSet<PathBuf>,
    /// Projets absents de la rangée des dernières versions (chemin du `.uproject`).
    pub latest_hidden: BTreeSet<PathBuf>,
    /// Cette rangée est repliée.
    pub latest_folded: bool,
    /// Montrer l'onglet des projets Unity.
    pub unity: bool,
    /// Montrer les projets du compte GitHub absents de cette machine.
    pub online: bool,
    /// Moteurs choisis à la main : `EngineAssociation` → dossier du moteur.
    pub engines: BTreeMap<String, PathBuf>,
    /// Projets sans `EngineAssociation` : chemin du `.uproject` → dossier du moteur choisi.
    pub project_engines: BTreeMap<PathBuf, PathBuf>,
    /// Projets à ouvrir avec une autre version que la leur : chemin du `.uproject` → choix.
    pub other_engines: BTreeMap<PathBuf, OtherEngine>,
    /// Dernier lancement de chaque projet : chemin du `.uproject` → secondes depuis 1970.
    pub launches: BTreeMap<PathBuf, u64>,
    /// Dernier projet ouvert dans son éditeur : son image colore l'accueil.
    pub last_opened: Option<PathBuf>,
    /// « Continuer sans compte » : l'écran de connexion ne revient pas à chaque lancement.
    pub without_account: bool,
    pub signature: Signature,
}

/// Auteur des versions envoyées, visible par toute personne qui lit le dépôt.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Signature {
    pub name: String,
    pub email: String,
}

impl Signature {
    pub fn is_complete(&self) -> bool {
        !self.name.trim().is_empty() && !self.email.trim().is_empty()
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            schema: SCHEMA,
            scan_dirs: Vec::new(),
            pinned: BTreeSet::new(),
            hidden: BTreeSet::new(),
            latest_hidden: BTreeSet::new(),
            latest_folded: false,
            unity: true,
            online: true,
            engines: BTreeMap::new(),
            project_engines: BTreeMap::new(),
            other_engines: BTreeMap::new(),
            launches: BTreeMap::new(),
            last_opened: None,
            without_account: false,
            signature: Signature::default(),
        }
    }
}

/// Réglages lus, avec un avertissement si le fichier était abîmé.
#[derive(Debug)]
pub struct Loaded {
    pub config: Config,
    pub warning: Option<Error>,
}

impl Config {
    /// Lit les réglages. Fichier absent : valeurs par défaut. Fichier abîmé : il est mis de côté,
    /// puis valeurs par défaut et avertissement. En cas d'erreur, ne pas enregistrer par-dessus.
    pub fn load(path: &Path) -> Result<Loaded> {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Loaded { config: Config::default(), warning: None }),
            Err(e) => return Err(Error::new("Impossible de lire les réglages de Git Medulla. Vérifie les droits du fichier.", format!("{} : {e}", path.display()))),
        };
        let cause = match parse(&bytes) {
            Ok(Parsed::TooRecent(schema)) => {
                return Err(Error::new(
                    "Ces réglages viennent d'une version plus récente de Git Medulla. Mets Git Medulla à jour.",
                    format!("{} : schema {schema} (connu : {SCHEMA})", path.display()),
                ));
            }
            Ok(Parsed::Config(config)) => return Ok(Loaded { config: *config, warning: None }),
            Err(e) => e,
        };
        let copy = set_aside(path).map_err(|e| {
            Error::new(
                "Les réglages de Git Medulla sont illisibles et n'ont pas pu être mis de côté. Déplace le fichier, puis relance.",
                format!("{} : {cause} ; {e}", path.display()),
            )
        })?;
        let warning = Error::new(
            format!("Les réglages de Git Medulla étaient illisibles : ils sont remis à zéro. L'ancien fichier est conservé dans {}.", copy.display()),
            format!("{} : {cause}", path.display()),
        );
        Ok(Loaded { config: Config::default(), warning: Some(warning) })
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let fail = |detail: String| {
            Error::new("Impossible d'enregistrer les réglages de Git Medulla. Vérifie l'espace disque et les droits du dossier.", format!("{} : {detail}", path.display()))
        };
        let text = toml::to_string_pretty(self).map_err(|e| fail(e.to_string()))?;
        paths::write_atomic(path, text.as_bytes()).map_err(|e| fail(e.to_string()))
    }
}

enum Parsed {
    Config(Box<Config>),
    TooRecent(i64),
}

fn parse(bytes: &[u8]) -> std::result::Result<Parsed, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    // La version d'abord : un format futur peut avoir changé le type des autres champs.
    if let Some(schema) = table.get("schema").and_then(toml::Value::as_integer)
        && schema > i64::from(SCHEMA)
    {
        return Ok(Parsed::TooRecent(schema));
    }
    table.try_into().map(|c| Parsed::Config(Box::new(c))).map_err(|e| e.to_string())
}

/// Renomme le fichier abîmé, sans jamais écraser une copie précédente.
fn set_aside(path: &Path) -> io::Result<PathBuf> {
    let mut n = 1;
    loop {
        let copy = path.with_extension(format!("illisible-{n}.toml"));
        if !copy.try_exists()? {
            std::fs::rename(path, &copy)?;
            return Ok(copy);
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aller_retour_avec_accents_et_espaces() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Réglages à moi/config.toml");
        let project = dir.path().join("Été 2026/Forêt d'hiver.uproject");
        let config = Config {
            scan_dirs: vec![dir.path().join("Projets Unreal"), dir.path().join("Été 2026")],
            pinned: BTreeSet::from([project.clone()]),
            hidden: BTreeSet::from([project.clone()]),
            engines: BTreeMap::from([("5.7".into(), dir.path().join("Moteur 5.7.4")), ("{0A1B-2C}".into(), dir.path().join("Compilé"))]),
            launches: BTreeMap::from([(project.clone(), 1_700_000_000)]),
            last_opened: Some(project.clone()),
            other_engines: BTreeMap::from([(project.clone(), OtherEngine { association: "5.6".into(), dir: dir.path().join("Moteur 5.7.4") })]),
            project_engines: BTreeMap::from([(project, dir.path().join("Moteur 5.7.4"))]),
            ..Config::default()
        };

        config.save(&path).unwrap();
        let loaded = Config::load(&path).unwrap();

        assert_eq!(loaded.config, config);
        assert_eq!(loaded.warning, None);
    }

    #[test]
    fn fichier_absent_donne_les_valeurs_par_defaut() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let loaded = Config::load(&path).unwrap();
        assert_eq!(loaded.config, Config::default());
        assert_eq!(loaded.warning, None);
        assert!(!path.exists(), "lire ne crée rien");
    }

    #[test]
    fn champs_manquants_completes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "schema = 1\nscan_dirs = [\"/jeux\"]\n").unwrap();
        let loaded = Config::load(&path).unwrap();
        assert_eq!(loaded.config, Config { scan_dirs: vec!["/jeux".into()], ..Config::default() });
    }

    #[test]
    fn fichier_abime_conserve_et_signale() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let broken: [&[u8]; 2] = [b"scan_dirs = [\"/jeux", &[0xFF, 0xFE, 0x00]];

        for (i, bytes) in broken.iter().enumerate() {
            std::fs::write(&path, bytes).unwrap();
            let loaded = Config::load(&path).unwrap();
            let copy = dir.path().join(format!("config.illisible-{}.toml", i + 1));

            assert_eq!(loaded.config, Config::default());
            let warning = loaded.warning.unwrap();
            assert!(warning.message.contains(&copy.display().to_string()));
            assert!(!warning.detail.is_empty());
            assert_eq!(&std::fs::read(&copy).unwrap(), bytes);
        }
        assert_eq!(std::fs::read(dir.path().join("config.illisible-1.toml")).unwrap(), broken[0], "première copie intacte");
    }

    #[test]
    fn format_plus_recent_refuse_sans_toucher_au_fichier() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "schema = 99\nscan_dirs = \"autre format\"\n").unwrap();
        assert!(Config::load(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "schema = 99\nscan_dirs = \"autre format\"\n");
    }
}
