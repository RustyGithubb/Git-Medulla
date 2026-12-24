//! Windows : liste de l'Epic Games Launcher, puis moteurs compilés soi-même dans le registre.

use std::path::PathBuf;

use serde::Deserialize;

use super::Entry;

#[cfg(windows)]
pub(super) fn detect() -> super::Detected {
    let mut out = super::Detected::default();
    if let Some(data) = std::env::var_os("ProgramData") {
        out.add_file(&PathBuf::from(data).join("Epic/UnrealEngineLauncher/LauncherInstalled.dat"), parse_launcher);
    }
    // Clé absente : aucun moteur compilé.
    if let Ok(key) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(r"SOFTWARE\Epic Games\Unreal Engine\Builds") {
        let ids = key.enum_values().flatten().map(|(id, _)| id);
        out.entries.extend(ids.filter_map(|id| key.get_value::<String, _>(&id).ok().map(|dir| (id, PathBuf::from(dir)))));
    }
    out
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Launcher {
    installation_list: Vec<Installation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Installation {
    #[serde(default)]
    app_name: String,
    #[serde(default)]
    install_location: String,
}

/// Le launcher y range aussi les jeux et exemples : seuls les moteurs (« UE_… ») sont gardés.
pub(super) fn parse_launcher(text: &str) -> Result<Vec<Entry>, String> {
    let list: Launcher = serde_json::from_str(text).map_err(|e| e.to_string())?;
    Ok(list.installation_list.into_iter().filter(|i| i.app_name.starts_with("UE_") && !i.install_location.is_empty()).map(|i| (i.app_name, i.install_location.into())).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ne_garde_que_les_moteurs() {
        let text = r#"{ "InstallationList": [
            { "InstallLocation": "C:\\Program Files\\Epic Games\\UE_5.7", "NamespaceId": "ue", "AppVersion": "5.7.4", "AppName": "UE_5.7" },
            { "InstallLocation": "D:\\Jeux\\Exemple", "AppName": "UnJeu" },
            { "InstallLocation": "", "AppName": "UE_5.6" },
            { "AppName": "UE_5.5" }
        ] }"#;
        assert_eq!(parse_launcher(text).unwrap(), [("UE_5.7".into(), PathBuf::from(r"C:\Program Files\Epic Games\UE_5.7"))]);
        assert!(parse_launcher("{}").is_err());
    }
}
