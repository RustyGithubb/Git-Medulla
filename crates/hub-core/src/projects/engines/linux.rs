//! Linux : section `[Installations]` de `~/.config/Epic/UnrealEngine/Install.ini`.

use std::path::PathBuf;

use super::Entry;

#[cfg(target_os = "linux")]
pub(super) fn detect() -> super::Detected {
    let mut out = super::Detected::default();
    if let Some(dirs) = directories::BaseDirs::new() {
        // Unreal ignore `XDG_CONFIG_HOME` (différent dans un Flatpak) : dossier personnel en dur.
        out.add_file(&dirs.home_dir().join(".config/Epic/UnrealEngine/Install.ini"), parse_install_ini);
    }
    out
}

/// Les lignes mal formées sont ignorées.
pub(super) fn parse_install_ini(text: &str) -> Result<Vec<Entry>, String> {
    let mut inside = false;
    let mut out = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line.eq_ignore_ascii_case("[Installations]");
        } else if inside
            && !line.starts_with(';')
            && let Some((id, dir)) = line.split_once('=')
        {
            let (id, dir) = (id.trim(), dir.trim().trim_matches('"'));
            if !id.is_empty() && !dir.is_empty() {
                out.push((id.to_string(), PathBuf::from(dir)));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lit_la_section_installations() {
        let text = "[Autre]\nUE_4.0=/non\n\n[Installations]\nUE_5.7=/home/moi/Unreal Engine/5.7.4\n; UE_5.5=/non\nligne sans signe\nUE_5.6=\n0A1B2C3D-0000=\"/opt/Compilé = perso\"\n[Fin]\nUE_4.1=/non\n";
        assert_eq!(
            parse_install_ini(text).unwrap(),
            [("UE_5.7".into(), PathBuf::from("/home/moi/Unreal Engine/5.7.4")), ("0A1B2C3D-0000".into(), PathBuf::from("/opt/Compilé = perso"))]
        );
    }
}
