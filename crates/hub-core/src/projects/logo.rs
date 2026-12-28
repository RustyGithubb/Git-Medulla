//! Logo d'une app dans son dépôt, reconnu à son nom et à son dossier : jamais une image quelconque.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use super::Kind;
use super::scan::{is_passed_over, is_recreated};

/// Dossiers où une app range son logo.
const HOMES: [&str; 20] = [
    "app",
    "asset",
    "assets",
    "brand",
    "branding",
    "build",
    "icon",
    "icons",
    "image",
    "images",
    "img",
    "logo",
    "logos",
    "media",
    "packaging",
    "public",
    "res",
    "resources",
    "src-tauri",
    "static",
];
/// Dossiers dont les images ne sont pas celles de l'app.
const ELSEWHERE: [&str; 9] = ["demo", "doc", "docs", "example", "examples", "test", "tests", "third_party", "vendor"];
/// Formats lus par l'app, les plus sûrs d'abord.
const FORMATS: [&str; 6] = ["png", "webp", "jpg", "jpeg", "bmp", "ico"];
const DEPTH: usize = 6;
/// Un dépôt immense n'est pas lu en entier.
const MOST: usize = 20_000;

/// Logos parmi ces chemins relatifs au dépôt, le meilleur d'abord. `name` : nom du projet.
pub(crate) fn among<'a>(name: &str, paths: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut found: Vec<_> = paths.filter_map(|p| Some((rank(&name.to_lowercase(), p)?, p))).collect();
    found.sort_unstable();
    found.into_iter().map(|(_, p)| p).collect()
}

/// Plus c'est petit, plus c'est sûrement le logo : son nom, sa profondeur, son format.
fn rank(name: &str, path: &str) -> Option<(usize, usize, usize)> {
    let path = path.to_lowercase();
    let mut dirs: Vec<&str> = path.split('/').collect();
    let (stem, ext) = dirs.pop()?.rsplit_once('.')?;
    let format = FORMATS.iter().position(|f| *f == ext)?;
    let strange = |d: &&str| d.starts_with('.') || ELSEWHERE.contains(d) || is_passed_over(d.as_ref()) || is_recreated(Kind::Plain, d.as_ref());
    if dirs.len() > DEPTH || dirs.iter().any(strange) || dirs.last().is_some_and(|d| !HOMES.contains(d)) {
        return None;
    }
    let sure = match stem {
        "logo" => 0,
        "icon" | "appicon" | "app-icon" | "app_icon" => 1,
        _ if stem == name => 1,
        "favicon" | "apple-touch-icon" => 3,
        _ if ["logo-", "logo_", "icon-", "icon_"].iter().any(|s| stem.starts_with(s)) => 2,
        _ => return None,
    };
    Some((sure, dirs.len(), format))
}

/// Logos d'un dépôt de cette machine. Lit le disque.
pub(super) fn find(name: &str, root: &Path) -> Vec<PathBuf> {
    // En largeur : le logo est rarement au fond.
    let (mut paths, mut todo, mut read) = (Vec::new(), VecDeque::from([(root.to_path_buf(), String::new(), 0)]), 0);
    while read < MOST
        && let Some((dir, inside, depth)) = todo.pop_front()
    {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            read += 1;
            // Un lien n'est ni un dossier ni un fichier : il peut mener hors du projet.
            let (Ok(kind), Ok(file)) = (entry.file_type(), entry.file_name().into_string()) else { continue };
            let path = format!("{inside}{file}");
            if kind.is_file() {
                paths.push(path);
            } else if kind.is_dir() && depth < DEPTH {
                let skipped =
                    file.starts_with('.') || ELSEWHERE.contains(&file.to_lowercase().as_str()) || is_passed_over(file.as_ref()) || is_recreated(Kind::Plain, file.as_ref());
                // Un autre dépôt a son propre logo.
                if !skipped && !entry.path().join(".git").exists() {
                    todo.push_back((entry.path(), path + "/", depth + 1));
                }
            }
        }
    }
    among(name, paths.iter().map(String::as_str)).into_iter().map(|p| root.join(p)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_logo_mais_pas_une_image_quelconque() {
        let paths = [
            "assets/logo-hd.png",
            "assets/WorkTable.ico",
            "assets/logo.ico",
            "crates/console/assets/logo.png",
            "Assets/Logo.png",
            "assets/capture.png",
            "assets/logo.svg",
            "docs/images/logo.png",
            "src/logo.png",
            "node_modules/a/assets/logo.png",
            ".github/assets/logo.png",
            "public/favicon.ico",
            "assets/logos.png",
        ];
        let expected = ["Assets/Logo.png", "assets/logo.ico", "crates/console/assets/logo.png", "assets/WorkTable.ico", "assets/logo-hd.png", "public/favicon.ico"];
        assert_eq!(among("WorkTable", paths.into_iter()), expected);
    }

    #[test]
    fn cherche_sur_le_disque_sans_les_autres_depots() {
        let dir = tempfile::tempdir().unwrap();
        for p in ["app/assets/logo.png", "outil/.git/HEAD", "outil/assets/logo.png", "target/assets/logo.png", "assets/photo.png"] {
            let p = dir.path().join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        assert_eq!(find("App", dir.path()), [dir.path().join("app/assets/logo.png")]);
    }
}
