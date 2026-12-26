//! Écriture des documents : créer, enregistrer, renommer, ranger, supprimer. Rien n'est jamais remplacé en silence.

use std::fs::Permissions;
use std::io::{ErrorKind, Write};
use std::path::{Component, Path, PathBuf};

use super::{Kind, docs_dir, folder, is_missing_lfs, kind};
use crate::projects::scan::is_ignored;
use crate::{Error, Result, vcs};

/// Au-delà, la mise en page figerait la fenêtre.
pub const TEXT_MAX: u64 = 1 << 20;

/// Images ajoutées aux documents, dans `Docs`.
const IMAGES: &str = "Images";

/// Document ouvert pour être modifié, tel qu'il est sur le disque.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// Fins de ligne simples, quelles que soient celles du fichier.
    pub text: String,
    raw: Vec<u8>,
    /// Une copie de secours du texte d'avant existe.
    kept: bool,
}

impl Source {
    /// Même contenu sur le disque.
    pub fn same_file(&self, other: &Source) -> bool {
        self.raw == other.raw
    }
}

#[derive(Debug)]
pub enum Saved {
    Done(Source),
    /// Le document avait changé ailleurs : il est intact, et le texte est dans ce nouveau fichier.
    Both(PathBuf, Source),
}

fn failed(path: &Path, cause: impl std::fmt::Display) -> Error {
    Error::new("Le document n'a pas pu être écrit. Vérifie la place sur le disque et les droits du dossier.", format!("{} : {cause}", path.display()))
}

fn taken(path: &Path) -> Error {
    Error::new("Un document porte déjà ce nom. Choisis-en un autre.", path.display())
}

/// Chemin de `file` depuis le dossier du projet, s'il est dans `Docs` sans passer par un lien.
fn inside(uproject: &Path, file: &Path) -> Result<PathBuf> {
    let refused = || Error::new("Ce document n'est pas dans le dossier Docs du projet. Git Medulla n'y touche pas.", file.display());
    let root = uproject.parent().unwrap_or(Path::new(""));
    let docs = docs_dir(root).ok().flatten().ok_or_else(refused)?;
    let rest = file.strip_prefix(&docs).map_err(|_| refused())?;
    let plain = rest.components().next().is_some() && rest.components().all(|c| matches!(c, Component::Normal(_)));
    let link = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.is_symlink());
    if !plain || file.ancestors().take_while(|p| *p != docs).any(link) {
        return Err(refused());
    }
    file.strip_prefix(root).map(Path::to_path_buf).map_err(|_| refused())
}

/// Vrai pour un document que le Hub sait modifier.
pub fn is_editable(uproject: &Path, file: &Path) -> bool {
    kind(file) == Some(Kind::Markdown) && inside(uproject, file).is_ok()
}

/// Lit un document à modifier. À lancer hors du fil de l'interface.
pub fn load(uproject: &Path, file: &Path) -> Result<Source> {
    inside(uproject, file)?;
    let unreadable = |cause: String| Error::new("Ce document est illisible.", format!("{} : {cause}", file.display()));
    let size = file.metadata().map_err(|e| unreadable(e.to_string()))?.len();
    if size > TEXT_MAX {
        return Err(Error::new("Texte trop long pour Git Medulla. Ouvre-le avec une autre application.", format!("{} : {size} octets", file.display())));
    }
    if is_missing_lfs(file) {
        return Err(Error::new("Ce document n'est pas encore récupéré. Récupère le projet, puis réessaie.", file.display()));
    }
    let raw = std::fs::read(file).map_err(|e| unreadable(e.to_string()))?;
    source(raw).ok_or_else(|| Error::new("Ce texte n'est pas en UTF-8 : le modifier ici l'abîmerait. Ouvre-le avec une autre application.", file.display()))
}

fn source(raw: Vec<u8>) -> Option<Source> {
    let text = std::str::from_utf8(&raw).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let text = if is_crlf(text) { text.replace("\r\n", "\n") } else { text.to_owned() };
    Some(Source { text, raw, kept: false })
}

/// Toutes les fins de ligne sont celles de Windows. Mélangées, elles restent telles quelles.
fn is_crlf(text: &str) -> bool {
    let all = text.matches('\n').count();
    all > 0 && text.matches("\r\n").count() == all
}

/// Octets de `text`, avec la marque de début et les fins de ligne de `old`.
fn bytes(old: &[u8], text: &str) -> Vec<u8> {
    let before = std::str::from_utf8(old).unwrap_or_default();
    let (mark, before) = before.strip_prefix('\u{feff}').map_or(("", before), |rest| ("\u{feff}", rest));
    let text = if is_crlf(before) { text.replace("\r\n", "\n").replace('\n', "\r\n") } else { text.to_owned() };
    [mark.as_bytes(), text.as_bytes()].concat()
}

/// Enregistre `text`. Le texte d'avant l'ouverture est copié une fois dans `backups`. Changé par un autre
/// programme depuis `seen`, le document n'est pas touché : `text` va dans un fichier voisin.
pub fn save(uproject: &Path, file: &Path, seen: &Source, text: &str, backups: &Path) -> Result<Saved> {
    let place = inside(uproject, file)?;
    let raw = bytes(&seen.raw, text);
    let done = |raw: Vec<u8>, kept| Source { text: text.to_owned(), raw, kept };
    match std::fs::read(file) {
        Ok(now) if now == raw => return Ok(Saved::Done(done(raw, seen.kept))),
        Ok(now) if now == seen.raw => {}
        // Effacé ailleurs : le texte ouvert est la seule version qui reste.
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let dir = file.parent().unwrap_or(uproject);
            std::fs::create_dir_all(dir).map_err(|e| failed(dir, e))?;
            write_new(file, &raw).map_err(|e| failed(file, e))?;
            return Ok(Saved::Done(done(raw, seen.kept)));
        }
        Err(e) => return Err(failed(file, e)),
        Ok(_) => {
            let other = write_beside(file, "ma version", &raw)?;
            return Ok(Saved::Both(other, done(raw, true)));
        }
    }
    let rights = file.metadata().map_err(|e| failed(file, e))?.permissions();
    if rights.readonly() {
        return Err(Error::new("Ce document est en lecture seule. Git Medulla ne l'a pas modifié.", file.display()));
    }
    if !seen.kept {
        keep(uproject, &[place], backups)?;
    }
    replace(file, &raw, rights).map_err(|e| failed(file, e))?;
    Ok(Saved::Done(done(raw, true)))
}

/// Copie de secours de `files`, donnés depuis le dossier du projet.
pub(super) fn keep(uproject: &Path, files: &[PathBuf], backups: &Path) -> Result<()> {
    let root = uproject.parent().unwrap_or(Path::new(""));
    let project = root.file_name().unwrap_or_default().to_string_lossy();
    let refused = |e| Error::new("La copie de secours a échoué. Rien n'a été modifié.", format!("{} : {e}", backups.display()));
    vcs::keep_copy(backups, &project, root, files).map(drop).map_err(refused)
}

/// Écrit à part, à côté de la cible : jamais de document à moitié écrit.
fn prepared(file: &Path, bytes: &[u8], rights: Option<Permissions>) -> std::io::Result<tempfile::NamedTempFile> {
    let mut temporary = tempfile::NamedTempFile::with_prefix_in(".uehub-", file.parent().unwrap_or(Path::new("")))?;
    temporary.write_all(bytes)?;
    temporary.as_file().sync_all()?;
    // Un fichier provisoire n'est lisible que par son auteur.
    #[cfg(unix)]
    let rights = rights.or_else(|| Some(std::os::unix::fs::PermissionsExt::from_mode(0o644)));
    if let Some(rights) = rights {
        temporary.as_file().set_permissions(rights)?;
    }
    Ok(temporary)
}

pub(super) fn replace(file: &Path, bytes: &[u8], rights: Permissions) -> std::io::Result<()> {
    prepared(file, bytes, Some(rights))?.persist(file)?;
    Ok(())
}

/// Échoue avec `AlreadyExists` plutôt que de remplacer un fichier.
fn write_new(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    prepared(file, bytes, None)?.persist_noclobber(file)?;
    Ok(())
}

/// Écrit dans un nouveau fichier voisin de `file` : « nom (suffixe) », puis « nom (suffixe 2) »…
fn write_beside(file: &Path, suffix: &str, bytes: &[u8]) -> Result<PathBuf> {
    let (stem, ext) = (file.file_stem().unwrap_or_default().to_string_lossy(), file.extension().unwrap_or_default().to_string_lossy());
    let mut n = 1;
    loop {
        let number = if n == 1 { String::new() } else { format!(" {n}") };
        let other = file.with_file_name(format!("{stem} ({suffix}{number}).{ext}"));
        match write_new(&other, bytes) {
            Ok(()) => return Ok(other),
            Err(e) if e.kind() == ErrorKind::AlreadyExists && n < 1000 => n += 1,
            Err(e) => return Err(failed(&other, e)),
        }
    }
}

/// Sous-dossier `place` de `Docs`, créé s'il manque.
fn subfolder(uproject: &Path, place: &str) -> Result<PathBuf> {
    let mut dir = folder(uproject)?;
    for part in place.split('/').map(str::trim).filter(|p| !p.is_empty()) {
        // Un dossier que la liste des documents ne parcourt pas les ferait disparaître.
        if !vcs::is_name(part) || is_ignored(part.as_ref()) {
            return Err(Error::new("Ce nom de dossier n'est pas possible. Choisis des lettres, des chiffres et des tirets.", part));
        }
        dir.push(part);
        match std::fs::create_dir(&dir) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(failed(&dir, e)),
            _ => {}
        }
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err(Error::new("Ce nom n'est pas celui d'un vrai dossier. Choisis-en un autre.", dir.display()));
        }
    }
    Ok(dir)
}

fn checked<'a>(name: &'a str, ext: &str) -> Result<&'a str> {
    let name = name.trim();
    let ending = name.len().checked_sub(ext.len() + 1).filter(|at| name.is_char_boundary(*at) && name[*at..].eq_ignore_ascii_case(&format!(".{ext}")));
    let name = ending.map_or(name, |at| &name[..at]).trim_end();
    if vcs::is_name(name) { Ok(name) } else { Err(Error::new("Ce nom n'est pas possible. Choisis des lettres, des chiffres et des tirets.", name)) }
}

/// Crée un document Markdown dans le sous-dossier `place` de `Docs` et rend son chemin.
pub fn create(uproject: &Path, place: &str, name: &str, text: &str) -> Result<PathBuf> {
    let name = checked(name, "md")?;
    let file = subfolder(uproject, place)?.join(format!("{name}.md"));
    match write_new(&file, text.as_bytes()) {
        Ok(()) => Ok(file),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Err(taken(&file)),
        Err(e) => Err(failed(&file, e)),
    }
}

/// Change le nom d'un document, sans son extension, et rend son nouveau chemin.
pub fn rename(uproject: &Path, file: &Path, name: &str) -> Result<PathBuf> {
    inside(uproject, file)?;
    let ext = file.extension().unwrap_or_default().to_string_lossy();
    let name = checked(name, &ext)?;
    put_at(file, file.with_file_name(format!("{name}.{ext}")))
}

/// Range un document dans le sous-dossier `place` de `Docs`, créé s'il manque.
pub fn move_to(uproject: &Path, file: &Path, place: &str) -> Result<PathBuf> {
    inside(uproject, file)?;
    put_at(file, subfolder(uproject, place)?.join(file.file_name().unwrap_or_default()))
}

fn put_at(from: &Path, to: PathBuf) -> Result<PathBuf> {
    if from == to {
        return Ok(to);
    }
    // Seule la casse change : sur un disque qui l'ignore, la cible est le document lui-même.
    let same = || matches!((from.canonicalize(), to.canonicalize()), (Ok(a), Ok(b)) if a == b);
    if to.symlink_metadata().is_ok() && !same() {
        return Err(taken(&to));
    }
    std::fs::rename(from, &to).map_err(|e| failed(from, e))?;
    Ok(to)
}

/// Supprime un document, après copie dans les copies de secours.
pub fn delete(uproject: &Path, file: &Path, backups: &Path) -> Result<()> {
    let place = inside(uproject, file)?;
    keep(uproject, &[place], backups)?;
    std::fs::remove_file(file).map_err(|e| Error::new("Le document n'a pas pu être supprimé.", format!("{} : {e}", file.display())))
}

/// Copie une image dans `Docs/Images` et rend son chemin. Déjà dans `Docs`, elle y reste.
pub fn import_image(uproject: &Path, image: &Path) -> Result<PathBuf> {
    if kind(image) != Some(Kind::Image) {
        return Err(Error::new("Ce fichier n'est pas une image que Git Medulla sait montrer.", image.display()));
    }
    if inside(uproject, image).is_ok() {
        return Ok(image.to_path_buf());
    }
    let bytes = std::fs::read(image).map_err(|e| Error::new("Cette image est illisible.", format!("{} : {e}", image.display())))?;
    let ext = image.extension().unwrap_or_default().to_string_lossy();
    let stem = image.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let stem = if vcs::is_name(&stem) { stem } else { "image".to_owned() };
    let dir = subfolder(uproject, IMAGES)?;
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} {n}.{ext}") };
        let file = dir.join(name);
        match write_new(&file, &bytes) {
            Ok(()) => return Ok(file),
            // La même image, déjà copiée.
            Err(e) if e.kind() == ErrorKind::AlreadyExists && std::fs::read(&file).is_ok_and(|b| b == bytes) => return Ok(file),
            Err(e) if e.kind() == ErrorKind::AlreadyExists && n < 1000 => n += 1,
            Err(e) => return Err(failed(&file, e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Here {
        _tmp: tempfile::TempDir,
        project: PathBuf,
        docs: PathBuf,
        backups: PathBuf,
    }

    fn here() -> Here {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Forêt");
        std::fs::create_dir_all(root.join("Docs")).unwrap();
        Here { project: root.join("Jeu.uproject"), docs: root.join("Docs"), backups: tmp.path().join("secours"), _tmp: tmp }
    }

    fn read(file: &Path) -> String {
        std::fs::read_to_string(file).unwrap()
    }

    fn copies(h: &Here) -> usize {
        std::fs::read_dir(h.backups.join("Forêt")).map_or(0, Iterator::count)
    }

    #[test]
    fn document_cree_sans_rien_remplacer() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("Forêt.uproject");
        let file = create(&project, "", " Idées de niveau.md ", "# Port\n").unwrap();
        assert_eq!(file, dir.path().join("Docs").join("Idées de niveau.md"));
        assert!(create(&project, "", "Idées de niveau", "autre").is_err());
        assert_eq!(read(&file), "# Port\n");
        for bad in ["", "  ", "../fuite", "a/b", "con", ".cache", "a:b"] {
            assert!(create(&project, "", bad, "").is_err(), "{bad}");
        }
        assert_eq!(std::fs::read_dir(dir.path().join("Docs")).unwrap().count(), 1);
        assert_eq!(create(&project, "Niveaux/Port", "Quai", "").unwrap(), dir.path().join("Docs/Niveaux/Port/Quai.md"));
        for bad in ["../x", "Saved", "a/.git"] {
            assert!(create(&project, bad, "Quai", "").is_err(), "{bad}");
        }
        assert_eq!(super::super::index(&project, || false).unwrap().documents.len(), 2);

        // Le dossier existant sert, même en minuscules.
        let other = tempfile::tempdir().unwrap();
        std::fs::create_dir(other.path().join("docs")).unwrap();
        assert_eq!(create(&other.path().join("a.uproject"), "", "note", "").unwrap(), other.path().join("docs").join("note.md"));
    }

    #[test]
    fn enregistrer_garde_la_forme_et_une_copie_de_l_origine() {
        let h = here();
        let file = h.docs.join("Été.md");
        std::fs::write(&file, "\u{feff}un\r\ndeux\r\n").unwrap();
        let seen = load(&h.project, &file).unwrap();
        assert_eq!(seen.text, "un\ndeux\n");
        // Rien de changé : rien d'écrit.
        assert!(matches!(save(&h.project, &file, &seen, &seen.text, &h.backups), Ok(Saved::Done(_))) && copies(&h) == 0);
        let Ok(Saved::Done(seen)) = save(&h.project, &file, &seen, "un\ntrois\n", &h.backups) else { panic!() };
        assert_eq!(read(&file), "\u{feff}un\r\ntrois\r\n");
        let Ok(Saved::Done(_)) = save(&h.project, &file, &seen, "quatre", &h.backups) else { panic!() };
        assert_eq!((read(&file).as_str(), copies(&h)), ("\u{feff}quatre", 1));
        assert_eq!(std::fs::read_dir(&h.docs).unwrap().count(), 1, "aucun fichier provisoire oublié");
    }

    #[test]
    fn change_ailleurs_garde_les_deux_versions() {
        let h = here();
        let file = h.docs.join("GDD.md");
        std::fs::write(&file, "avant").unwrap();
        let seen = load(&h.project, &file).unwrap();
        std::fs::write(&file, "ailleurs").unwrap();
        let Ok(Saved::Both(mine, now)) = save(&h.project, &file, &seen, "ici", &h.backups) else { panic!() };
        assert_eq!((read(&file).as_str(), read(&mine).as_str()), ("ailleurs", "ici"));
        assert_eq!(mine, h.docs.join("GDD (ma version).md"));
        // La suite s'écrit dans le nouveau fichier.
        assert!(matches!(save(&h.project, &mine, &now, "ici aussi", &h.backups), Ok(Saved::Done(_))));
        let Ok(Saved::Both(second, _)) = save(&h.project, &file, &seen, "encore", &h.backups) else { panic!() };
        assert_eq!(second, h.docs.join("GDD (ma version 2).md"));
        // Effacé ailleurs : le texte revient.
        std::fs::remove_file(&file).unwrap();
        assert!(matches!(save(&h.project, &file, &seen, "seul", &h.backups), Ok(Saved::Done(_))));
        assert_eq!(read(&file), "seul");
    }

    #[test]
    fn echec_laisse_le_document_intact() {
        let h = here();
        let file = h.docs.join("a.md");
        std::fs::write(&file, "avant").unwrap();
        let seen = load(&h.project, &file).unwrap();
        // Copie de secours impossible, comme sur un disque plein.
        let blocked = h.docs.parent().unwrap().join("fichier");
        std::fs::write(&blocked, "").unwrap();
        assert!(save(&h.project, &file, &seen, "après", &blocked).is_err() && delete(&h.project, &file, &blocked).is_err());
        let mut rights = file.metadata().unwrap().permissions();
        rights.set_readonly(true);
        std::fs::set_permissions(&file, rights).unwrap();
        assert!(save(&h.project, &file, &seen, "après", &h.backups).unwrap_err().message.contains("lecture seule"));
        assert_eq!(read(&file), "avant");
    }

    /// `UEHUB_PETIT_DISQUE` : dossier vide d'un disque de moins de 1 Mo, ou programme limité à cette taille de fichier
    /// (`trap '' XFSZ; ulimit -f 500`).
    #[test]
    #[ignore = "demande un petit disque"]
    fn vrai_disque_plein() {
        let mut h = here();
        let disk = PathBuf::from(std::env::var_os("UEHUB_PETIT_DISQUE").unwrap()).join("Forêt");
        std::fs::create_dir(&disk).unwrap();
        (h.project, h.docs) = (disk.join("Jeu.uproject"), disk.join("Docs"));
        let file = create(&h.project, "", "GDD", "avant").unwrap();
        let seen = load(&h.project, &file).unwrap();
        let huge = "x".repeat(TEXT_MAX as usize);
        assert!(save(&h.project, &file, &seen, &huge, &h.backups).is_err());
        assert!(create(&h.project, "", "Autre", &huge).is_err());
        assert_eq!((read(&file).as_str(), std::fs::read_dir(&h.docs).unwrap().count()), ("avant", 1));
        assert!(matches!(save(&h.project, &file, &seen, "après", &h.backups), Ok(Saved::Done(_))));
    }

    #[test]
    fn hors_de_docs_refuse() {
        let h = here();
        let root = h.docs.parent().unwrap();
        std::fs::write(root.join("README.md"), "x").unwrap();
        for file in [root.join("README.md"), h.docs.join("../README.md"), h.docs.clone()] {
            assert!(load(&h.project, &file).is_err() && delete(&h.project, &file, &h.backups).is_err() && !is_editable(&h.project, &file), "{file:?}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("README.md"), h.docs.join("lien.md")).unwrap();
            std::os::unix::fs::symlink(root, h.docs.join("dehors")).unwrap();
            for file in ["lien.md", "dehors/README.md"] {
                assert!(load(&h.project, &h.docs.join(file)).is_err() && rename(&h.project, &h.docs.join(file), "b").is_err(), "{file}");
            }
            assert!(create(&h.project, "dehors", "b", "").is_err());
        }
        assert_eq!(read(&root.join("README.md")), "x");
    }

    #[test]
    fn renommer_ranger_supprimer() {
        let h = here();
        let file = create(&h.project, "", "GDD", "texte").unwrap();
        create(&h.project, "", "Autre", "autre").unwrap();
        assert!(rename(&h.project, &file, "Autre").is_err() && rename(&h.project, &file, "../GDD").is_err());
        let file = rename(&h.project, &file, "Bible d'été.md").unwrap();
        assert_eq!(file, h.docs.join("Bible d'été.md"));
        let file = rename(&h.project, &file, "bible d'été").unwrap();
        let file = move_to(&h.project, &file, "Conception").unwrap();
        assert_eq!((file.as_path(), read(&file).as_str()), (h.docs.join("Conception/bible d'été.md").as_path(), "texte"));
        create(&h.project, "", "bible d'été", "").unwrap();
        assert!(move_to(&h.project, &file, "").is_err());
        delete(&h.project, &file, &h.backups).unwrap();
        assert!(!file.exists() && copies(&h) == 1);
    }

    #[test]
    fn image_copiee_une_fois() {
        let h = here();
        let outside = h.backups.with_file_name("carte été.png");
        std::fs::write(&outside, "image").unwrap();
        let first = import_image(&h.project, &outside).unwrap();
        assert_eq!(first, h.docs.join("Images/carte été.png"));
        assert_eq!((import_image(&h.project, &outside).unwrap(), import_image(&h.project, &first).unwrap()), (first.clone(), first));
        std::fs::write(&outside, "autre").unwrap();
        assert_eq!(import_image(&h.project, &outside).unwrap(), h.docs.join("Images/carte été 2.png"));
        assert!(import_image(&h.project, &h.project).is_err());
    }
}
