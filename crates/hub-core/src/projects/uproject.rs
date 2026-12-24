//! Lecture d'un fichier `.uproject`.

use std::path::Path;

use serde::Deserialize;

use super::Project;
use crate::{Error, Result};

#[derive(Deserialize)]
struct Uproject {
    #[serde(rename = "EngineAssociation", default)]
    engine_association: String,
}

pub(super) fn read(file: &Path) -> Project {
    let (engine_association, problem) = match engine_association(file) {
        Ok(e) => (e, None),
        Err(e) => (None, Some(e)),
    };
    let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    Project { name, file: file.to_path_buf(), engine_association, problem }
}

fn engine_association(file: &Path) -> Result<Option<String>> {
    let detail = |e: String| format!("{} : {e}", file.display());
    let bytes = std::fs::read(file).map_err(|e| Error::new("Impossible de lire le fichier du projet. Vérifie ses droits d'accès.", detail(e.to_string())))?;
    let invalid = |e: String| Error::new("Le fichier du projet est abîmé. Ouvre-le dans un éditeur de texte, ou reprends une version précédente.", detail(e));
    let text = decode(&bytes).map_err(invalid)?;
    let content: Uproject = serde_json::from_str(&text).map_err(|e| invalid(e.to_string()))?;
    Ok(Some(content.engine_association).filter(|s| !s.trim().is_empty()))
}

/// UTF-8, avec ou sans marque de début, ou UTF-16 avec marque.
pub(super) fn decode(bytes: &[u8]) -> std::result::Result<String, String> {
    let utf16 = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let (pairs, odd) = rest.as_chunks::<2>();
        if !odd.is_empty() {
            return Err("UTF-16 tronqué".to_string());
        }
        String::from_utf16(&pairs.iter().map(|p| unit(*p)).collect::<Vec<_>>()).map_err(|e| e.to_string())
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).map_err(|e| e.to_string()),
        _ => String::from_utf8(bytes.to_vec()).map_err(|e| e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{ "EngineAssociation": "5.7", "Description": "Forêt" }"#;

    fn read_bytes(bytes: &[u8]) -> Project {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Jeu.uproject");
        std::fs::write(&file, bytes).unwrap();
        read(&file)
    }

    #[test]
    fn encodages_acceptes() {
        let utf16 = |bom: [u8; 2], bytes: fn(u16) -> [u8; 2]| bom.into_iter().chain(JSON.encode_utf16().flat_map(bytes)).collect::<Vec<u8>>();
        let files = [JSON.as_bytes().to_vec(), [b"\xEF\xBB\xBF", JSON.as_bytes()].concat(), utf16([0xFF, 0xFE], u16::to_le_bytes), utf16([0xFE, 0xFF], u16::to_be_bytes)];
        for bytes in files {
            let p = read_bytes(&bytes);
            assert_eq!(p.problem, None);
            assert_eq!(p.engine_association.as_deref(), Some("5.7"));
        }
    }

    #[test]
    fn association_absente_ou_vide() {
        for json in ["{}", r#"{ "EngineAssociation": "" }"#] {
            let p = read_bytes(json.as_bytes());
            assert_eq!((p.engine_association, p.problem), (None, None));
        }
    }

    #[test]
    fn contenu_illisible_signale() {
        for bytes in [&b""[..], b"{", b"\xFF\xFE{", b"\xC3"] {
            assert!(read_bytes(bytes).problem.is_some());
        }
    }
}
