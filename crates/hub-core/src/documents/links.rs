//! Liens entre documents : où ils mènent, et leur correction quand un document change de place.

use std::ops::Range;
use std::path::{Component, Path, PathBuf};

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag};

use super::{Kind, TEXT_MAX, edit, index};
use crate::{Error, Result};

/// Fichier du projet désigné par une adresse relative. Tout ce qui en sort est refusé, notamment
/// `\\serveur\partage`, que Windows irait chercher sur le réseau. `dir` : dossier du document ;
/// `root` : celui du projet.
pub fn target(url: &str, dir: &Path, root: &Path) -> Option<PathBuf> {
    let path = url.split(['#', '?']).next().unwrap_or_default();
    let path = decoded(path)?.replace('\\', "/");
    if path.is_empty() || path.contains([':', '\0']) {
        return None;
    }
    // « / » en tête : depuis la racine du projet, comme sur GitHub.
    let (base, path) = match path.strip_prefix('/') {
        Some(p) => (root, p),
        None => (dir, path.as_str()),
    };
    let mut parts: Vec<_> = base.strip_prefix(root).ok()?.components().collect();
    for c in Path::new(path).components() {
        match c {
            Component::Normal(_) => parts.push(c),
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(root.join(parts.iter().collect::<PathBuf>()))
}

/// Remplace les `%20` et semblables.
fn decoded(url: &str) -> Option<String> {
    let bytes = url.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| bytes.get(i + 1..i + 3)).flatten();
        match hex.and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// Adresse de `file` à écrire dans un document du dossier `dir`.
pub fn relative(dir: &Path, file: &Path) -> String {
    let (from, to): (Vec<_>, Vec<_>) = (dir.components().collect(), file.components().collect());
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let up = std::iter::repeat_n("..".to_owned(), from.len() - common);
    up.chain(to[common..].iter().map(|c| encoded(&c.as_os_str().to_string_lossy()))).collect::<Vec<_>>().join("/")
}

/// Ce qui couperait l'adresse d'un lien.
fn encoded(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii() && !c.is_ascii_alphanumeric() && !"-_.~'!,+=@&".contains(c) { out += &format!("%{:02X}", c as u32) } else { out.push(c) }
    }
    out
}

/// Adresses du texte et leur place.
fn addresses(text: &str) -> Vec<(Range<usize>, String)> {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let parser = Parser::new_ext(text, options);
    let mut found: Vec<_> = parser.reference_definitions().iter().filter_map(|(_, d)| place(text, d.span.clone(), "]:", &d.dest)).collect();
    for (event, range) in parser.into_offset_iter() {
        if let Event::Start(Tag::Link { link_type: LinkType::Inline, dest_url, .. } | Tag::Image { link_type: LinkType::Inline, dest_url, .. }) = event {
            found.extend(place(text, range, "](", &dest_url));
        }
    }
    found.sort_by_key(|f| f.0.start);
    found
}

/// Place de l'adresse `url` dans un lien. La dernière convient : une image peut précéder, dans le mot du lien.
fn place(text: &str, link: Range<usize>, opening: &str, url: &str) -> Option<(Range<usize>, String)> {
    let part = text.get(link.clone())?;
    part.rmatch_indices(opening).find_map(|(at, _)| {
        let after = &part[at + opening.len()..];
        let start = after.len() - after.trim_start().len();
        let start = start + usize::from(after[start..].starts_with('<'));
        // Écrite avec des caractères protégés, l'adresse n'est pas reconnue : elle reste telle quelle.
        after[start..].starts_with(url).then(|| {
            let from = link.start + at + opening.len() + start;
            (from..from + url.len(), url.to_owned())
        })
    })
}

/// Document dont des liens ne mèneraient plus au bon endroit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    /// Chemin une fois le déplacement fait.
    pub file: PathBuf,
    before: String,
    after: String,
}

/// Documents à corriger parce que `old` est devenu `new`, à chercher une fois le déplacement fait.
pub fn broken_by(uproject: &Path, old: &Path, new: &Path) -> Vec<Fix> {
    let Some(root) = uproject.parent() else { return Vec::new() };
    let documents = index(uproject, || false).unwrap_or_default().documents;
    let mut list = Vec::new();
    for d in documents.into_iter().filter(|d| d.kind == Kind::Markdown && d.size <= TEXT_MAX) {
        let Ok(before) = std::fs::read_to_string(&d.path) else { continue };
        let after = corrected(&before, &d.path, old, new, root);
        if after != before {
            list.push(Fix { file: d.path, before, after });
        }
    }
    list
}

fn corrected(text: &str, file: &Path, old: &Path, new: &Path, root: &Path) -> String {
    let now = file.parent().unwrap_or(root);
    // Les liens du document déplacé partaient de son ancien dossier.
    let was = if file == new { old.parent().unwrap_or(root) } else { now };
    let mut out = text.to_owned();
    for (range, url) in addresses(text).into_iter().rev() {
        let Some(aim) = target(&url, was, root) else { continue };
        let goal = if aim == old { new } else { &aim };
        if target(&url, now, root).as_deref() == Some(goal) {
            continue;
        }
        let rest = url.find(['#', '?']).map_or("", |i| &url[i..]);
        let address = if url.starts_with('/') { format!("/{}", relative(root, goal)) } else { relative(now, goal) };
        out.replace_range(range, &(address + rest));
    }
    out
}

/// Écrit les corrections, après copie de secours. Un document changé entre-temps n'est pas touché.
pub fn relink(uproject: &Path, fixes: &[Fix], backups: &Path) -> Result<()> {
    let root = uproject.parent().unwrap_or(Path::new(""));
    let files: Vec<PathBuf> = fixes.iter().filter_map(|f| Some(f.file.strip_prefix(root).ok()?.to_path_buf())).collect();
    edit::keep(uproject, &files, backups)?;
    let mut left = Vec::new();
    for f in fixes {
        let write = || {
            let rights = f.file.metadata()?.permissions();
            if rights.readonly() || std::fs::read(&f.file)? != f.before.as_bytes() {
                return Err(std::io::Error::other("changé entre-temps, ou en lecture seule"));
            }
            edit::replace(&f.file, f.after.as_bytes(), rights)
        };
        if let Err(e) = write() {
            left.push(format!("{} : {e}", f.file.display()));
        }
    }
    if left.is_empty() { Ok(()) } else { Err(Error::new("Certains liens n'ont pas pu être corrigés.", left.join("\n"))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liens_suivent_le_document() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, project) = (tmp.path().to_path_buf(), tmp.path().join("Jeu.uproject"));
        let put = |file: &str, text: &str| {
            let file = root.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, text).unwrap();
            file
        };
        let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap();
        put("Docs/Images/a.png", "x");
        let old = put("Docs/Mon GDD.md", "![carte](Images/a.png) [soi](#haut) [web](https://a.fr/Mon%20GDD.md)");
        put(
            "Docs/index.md",
            "[GDD](Mon%20GDD.md#son \"titre\") [GDD](<Mon GDD.md>) [racine](/Docs/Mon%20GDD.md) [![i](Images/a.png)](Mon%20GDD.md) `[GDD](Mon%20GDD.md)`\n\n[voir][r]\n\n[r]: Mon%20GDD.md\n",
        );
        let alone = put("Docs/seul.md", "Mon GDD.md, sans lien");
        let new = super::super::move_to(&project, &super::super::rename(&project, &old, "Bible").unwrap(), "Conception (v1)").unwrap();
        let fixes = broken_by(&project, &old, &new);
        assert_eq!(fixes.len(), 2);
        assert!(fixes.iter().all(|f| f.file != alone));
        // Rien n'est écrit avant l'accord.
        assert!(read("Docs/index.md").starts_with("[GDD](Mon%20GDD.md#son"));
        relink(&project, &fixes, &tmp.path().join("secours")).unwrap();
        let to = "Conception%20%28v1%29/Bible.md";
        assert_eq!(
            read("Docs/index.md"),
            format!("[GDD]({to}#son \"titre\") [GDD](<{to}>) [racine](/Docs/{to}) [![i](Images/a.png)]({to}) `[GDD](Mon%20GDD.md)`\n\n[voir][r]\n\n[r]: {to}\n")
        );
        assert_eq!(read("Docs/Conception (v1)/Bible.md"), "![carte](../Images/a.png) [soi](#haut) [web](https://a.fr/Mon%20GDD.md)");
        assert!(broken_by(&project, &old, &new).iter().all(|f| f.file == new) && tmp.path().join("secours").exists());
        // Changé entre-temps : pas écrasé.
        std::fs::write(root.join("Docs/index.md"), "neuf").unwrap();
        assert!(relink(&project, &fixes, &tmp.path().join("secours")).is_err() && read("Docs/index.md") == "neuf");
    }

    #[test]
    fn adresse_relative_et_retour() {
        let root = Path::new("/jeu");
        for (dir, file) in [("Docs", "Docs/Été 100%.md"), ("Docs/a/b", "Docs/c/d e.png"), ("Docs", "Content/x#1.uasset")] {
            let (dir, file) = (root.join(dir), root.join(file));
            assert_eq!(target(&relative(&dir, &file), &dir, root), Some(file));
        }
        for out in ["../../x.md", "\\\\serveur\\x", "C:/x", "file:x", ""] {
            assert_eq!(target(out, &root.join("Docs"), root), None, "{out}");
        }
    }
}
