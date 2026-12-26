//! Mises à jour de l'app depuis ses versions publiées sur GitHub : recherche, téléchargement vérifié, remplacement.
//! Sans compte ni jeton : le dépôt est public. Tout bloque : hors du fil de l'interface.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::{Error, Result, github};

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// Archive publiée pour ce système par `.github/workflows/compilation.yml`.
const ARCHIVE: &str = if cfg!(windows) { "git-medulla-x86_64-pc-windows-msvc.zip" } else { "git-medulla-x86_64-unknown-linux-gnu.tar.gz" };
/// Programmes de l'app, côte à côte ; l'app elle-même en dernier. Le plugin Unreal se sert du premier.
const PROGRAMS: [&str; 2] = if cfg!(windows) { ["hub-cli.exe", "git-medulla.exe"] } else { ["hub-cli", "git-medulla"] };

const MAX_ANSWER: u64 = 8 * 1024 * 1024;
const MAX_ARCHIVE: u64 = 300 * 1024 * 1024;

/// Tenu pendant le remplacement : l'app ne se ferme pas au milieu.
static REPLACING: Mutex<()> = Mutex::new(());

/// Version publiée.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// Sa page sur GitHub.
    pub page: String,
    archive: Option<String>,
    checksum: Option<String>,
}

/// Raison de ne pas remplacer l'app d'ici.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    System,
    /// Compilée sur place : `cargo` s'en charge.
    Development,
}

/// `exe` : l'app en cours.
pub fn blocked(exe: &Path) -> Option<Blocked> {
    if !cfg!(all(any(windows, target_os = "linux"), target_arch = "x86_64")) {
        return Some(Blocked::System);
    }
    let built = exe.ancestors().any(|d| d.file_name().is_some_and(|n| n == "target") && d.with_file_name("Cargo.toml").is_file());
    built.then_some(Blocked::Development)
}

/// Dernière version publiée, si elle est plus récente que celle-ci.
pub fn newer() -> Result<Option<Release>> {
    let path = REPOSITORY.trim_end_matches('/').trim_start_matches("https://github.com/");
    let answer = fetch(&format!("https://api.github.com/repos/{path}/releases/latest"), 20, MAX_ANSWER)?;
    let release = serde_json::from_slice(&answer).ok().as_ref().and_then(parse).ok_or_else(|| Error::new("Réponse de GitHub illisible. Réessaie plus tard.", "releases/latest"))?;
    Ok(Some(release).filter(|r| is_newer(&r.version, CURRENT)))
}

fn parse(json: &serde_json::Value) -> Option<Release> {
    // Seulement les fichiers de ce dépôt.
    let ours = |url: &str| url.starts_with(&format!("{REPOSITORY}/releases/"));
    let asset = |name: &str| json["assets"].as_array()?.iter().find(|a| a["name"] == name)?["browser_download_url"].as_str().filter(|u| ours(u)).map(str::to_owned);
    Some(Release {
        version: json["tag_name"].as_str()?.trim_start_matches('v').to_owned(),
        page: json["html_url"].as_str().filter(|u| ours(u)).unwrap_or(REPOSITORY).to_owned(),
        archive: asset(ARCHIVE),
        checksum: asset(&format!("{ARCHIVE}.sha256")),
    })
}

/// Versions « x.y.z ».
fn is_newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| {
        let mut n = v.split(['-', '+']).next().unwrap_or_default().split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        [(); 3].map(|()| n.next().unwrap_or(0))
    };
    parts(a) > parts(b)
}

/// Télécharge la version, la vérifie, puis remplace les programmes à côté de `exe`. Un échec laisse ceux d'avant.
/// La nouvelle version démarre au prochain lancement.
pub fn install(release: &Release, exe: &Path) -> Result<()> {
    if let Some(why) = blocked(exe) {
        return Err(Error::new("Git Medulla ne peut pas se mettre à jour ici.", format!("{why:?}")));
    }
    // Sans empreinte, rien ne dit que l'archive est la bonne.
    let (Some(archive), Some(checksum)) = (&release.archive, &release.checksum) else {
        return Err(Error::new(format!("La version {} n'est pas complète sur GitHub. Réessaie plus tard.", release.version), format!("{ARCHIVE} ou son empreinte absents")));
    };
    let archive = fetch(archive, 600, MAX_ARCHIVE)?;
    verify(&archive, &fetch(checksum, 20, MAX_ANSWER)?)?;
    replace(exe, extract(&archive)?).map_err(|e| {
        let message = match e.kind() {
            io::ErrorKind::PermissionDenied => "Ce dossier demande des droits d'administrateur. Installe la nouvelle version depuis sa page GitHub.",
            io::ErrorKind::ResourceBusy => "Une autre fenêtre de Git Medulla installe déjà la mise à jour.",
            io::ErrorKind::StorageFull => "Le disque est plein. Libère de la place, puis réessaie.",
            _ => "La nouvelle version n'a pas pu être mise en place. L'ancienne reste installée.",
        };
        Error::new(message, e)
    })
}

fn verify(archive: &[u8], checksum: &[u8]) -> Result<()> {
    let text = String::from_utf8_lossy(checksum);
    let expected = text.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
    let found: String = Sha256::digest(archive).iter().map(|b| format!("{b:02x}")).collect();
    if found == expected {
        return Ok(());
    }
    Err(Error::new("Le téléchargement est abîmé : rien n'a été changé. Réessaie.", "empreinte SHA-256 différente"))
}

fn fetch(url: &str, seconds: u64, limit: u64) -> Result<Vec<u8>> {
    let agent: ureq::Agent = github::settings(true).timeout_global(Some(Duration::from_secs(seconds))).build().into();
    let network = |e: ureq::Error| {
        let message = if github::is_network(&e) { "GitHub ne répond pas. Vérifie ta connexion." } else { "Le téléchargement a échoué. Réessaie plus tard." };
        Error::new(message, e)
    };
    let mut answer = agent.get(url).call().map_err(network)?;
    let status = answer.status().as_u16();
    let message = match status {
        200 => return answer.body_mut().with_config().limit(limit).read_to_vec().map_err(network),
        404 => "Aucune version n'est encore publiée.",
        403 | 429 => "GitHub limite les vérifications. Réessaie dans une heure.",
        _ => "GitHub a un problème. Réessaie plus tard.",
    };
    Err(Error::new(message, format!("GitHub : {status}")))
}

/// Contenu des programmes, dans l'ordre de `PROGRAMS`, à la racine de l'archive ou dans un sous-dossier.
fn extract(archive: &[u8]) -> Result<[Vec<u8>; 2]> {
    let broken = |e: &dyn std::fmt::Display| Error::new("L'archive de la nouvelle version est illisible : rien n'a été changé.", e);
    let mut found = [const { Vec::new() }; 2];
    unpack(archive, |name, file| {
        if let Some(i) = PROGRAMS.iter().position(|p| *p == name) {
            file.take(MAX_ARCHIVE).read_to_end(&mut found[i])?;
        }
        Ok(())
    })
    .map_err(|e| broken(&e))?;
    match found.iter().position(Vec::is_empty) {
        Some(i) => Err(broken(&format!("{} absent", PROGRAMS[i]))),
        None => Ok(found),
    }
}

#[cfg(windows)]
fn unpack(archive: &[u8], mut each: impl FnMut(&str, &mut dyn Read) -> io::Result<()>) -> io::Result<()> {
    let mut zip = zip::ZipArchive::new(io::Cursor::new(archive)).map_err(io::Error::other)?;
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(io::Error::other)?;
        let name = file.name().map_err(io::Error::other)?.replace('\\', "/");
        if file.is_file() {
            each(name.rsplit('/').next().unwrap_or_default(), &mut file)?;
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn unpack(archive: &[u8], mut each: impl FnMut(&str, &mut dyn Read) -> io::Result<()>) -> io::Result<()> {
    for file in tar::Archive::new(flate2::read::GzDecoder::new(archive)).entries()? {
        let mut file = file?;
        let name = file.path()?.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if file.header().entry_type().is_file() {
            each(&name, &mut file)?;
        }
    }
    Ok(())
}

fn beside(dir: &Path, name: &str, end: &str) -> PathBuf {
    dir.join(format!(".{name}.{end}"))
}

/// Remplace `exe` et l'autre programme à côté, ou aucun des deux.
fn replace(exe: &Path, contents: [Vec<u8>; 2]) -> io::Result<()> {
    let _guard = lock();
    let dir = exe.parent().unwrap_or(Path::new(""));
    // Une autre fenêtre de l'app peut installer au même moment.
    let turn = beside(dir, PROGRAMS[1], "verrou");
    let held = std::fs::File::create(&turn)?;
    held.try_lock().map_err(|e| io::Error::new(io::ErrorKind::ResourceBusy, e.to_string()))?;
    let done = replace_all(&programs(exe), &contents);
    drop(held);
    let _ = std::fs::remove_file(turn);
    done
}

/// Les programmes en place, dans l'ordre de `PROGRAMS`. L'app garde le nom que l'utilisateur lui a donné.
fn programs(exe: &Path) -> [PathBuf; 2] {
    [exe.with_file_name(PROGRAMS[0]), exe.to_path_buf()]
}

fn replace_all(programs: &[PathBuf; 2], contents: &[Vec<u8>; 2]) -> io::Result<()> {
    let files = programs.each_ref().map(|f| {
        let (dir, name) = (f.parent().unwrap_or(Path::new("")), f.file_name().unwrap_or_default().to_string_lossy());
        (f, beside(dir, &name, "nouveau"), beside(dir, &name, "ancien"))
    });
    let clean = || files.iter().for_each(|(_, new, _)| _ = std::fs::remove_file(new));
    for ((_, new, _), content) in files.iter().zip(contents) {
        write(new, content).inspect_err(|_| clean())?;
    }
    let mut done = Vec::new();
    for (file, new, old) in &files {
        let had = file.exists();
        let _ = std::fs::remove_file(old);
        let kept = if had { set_aside(file, old) } else { Ok(()) };
        if let Err(e) = kept.and_then(|()| {
            done.push((file, old, had));
            std::fs::rename(new, file)
        }) {
            for (file, old, had) in done.into_iter().rev() {
                // Sans retour possible, `old` reste : c'est la seule copie.
                if !had {
                    let _ = std::fs::remove_file(file);
                } else if std::fs::rename(old, file).is_ok() {
                    let _ = std::fs::remove_file(old);
                }
            }
            clean();
            return Err(e);
        }
    }
    forget(programs);
    Ok(())
}

/// Le programme reste aussi à sa place : une coupure ne laisse jamais l'app absente.
#[cfg(not(windows))]
fn set_aside(file: &Path, old: &Path) -> io::Result<()> {
    std::fs::hard_link(file, old).or_else(|_| std::fs::copy(file, old).map(drop))
}

/// Windows interdit d'écraser un programme ouvert, mais pas de le renommer.
#[cfg(windows)]
fn set_aside(file: &Path, old: &Path) -> io::Result<()> {
    std::fs::rename(file, old)
}

fn write(file: &Path, content: &[u8]) -> io::Result<()> {
    let _ = std::fs::remove_file(file);
    let mut options = std::fs::File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o755);
    let mut out = options.open(file)?;
    io::Write::write_all(&mut out, content)?;
    out.sync_all()
}

/// Efface les programmes d'avant la mise à jour, une fois qu'ils sont fermés. À appeler au lancement.
pub fn forget_old(exe: &Path) {
    forget(&programs(exe));
}

fn forget(programs: &[PathBuf; 2]) {
    for file in programs {
        // Sans le programme en place, celui d'avant est la seule copie.
        if let (true, Some(dir), Some(name)) = (file.exists(), file.parent(), file.file_name()) {
            let _ = std::fs::remove_file(beside(dir, &name.to_string_lossy(), "ancien"));
        }
    }
}

/// À prendre avant de fermer l'app : attend la fin d'un remplacement.
pub fn lock() -> MutexGuard<'static, ()> {
    REPLACING.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_comparees() {
        for (a, b, newer) in
            [("0.2.1", "0.2.0", true), ("0.10.0", "0.9.9", true), ("1.0", "0.99.99", true), ("0.2.0", "0.2.0", false), ("0.1.9", "0.2.0", false), ("x", "0.1.0", false)]
        {
            assert_eq!(is_newer(a, b), newer, "{a} {b}");
        }
    }

    #[test]
    fn version_publiee_lue() {
        let read = |base: &str| {
            let asset = |name: String| serde_json::json!({ "browser_download_url": format!("{base}/releases/download/v0.3.0/{name}"), "name": name });
            parse(&serde_json::json!({ "tag_name": "v0.3.0", "html_url": format!("{base}/releases/tag/v0.3.0"), "assets": [asset(ARCHIVE.into()), asset(format!("{ARCHIVE}.sha256"))] })).unwrap()
        };
        let r = read(REPOSITORY);
        assert_eq!((r.version.as_str(), r.archive), ("0.3.0", Some(format!("{REPOSITORY}/releases/download/v0.3.0/{ARCHIVE}"))));
        assert!(r.checksum.is_some_and(|c| c.ends_with(".sha256")) && r.page.ends_with("/tag/v0.3.0"));
        let elsewhere = read("https://exemple.invalid/x");
        assert!(elsewhere.archive.is_none() && elsewhere.checksum.is_none() && elsewhere.page == REPOSITORY);
        assert!(parse(&serde_json::json!({})).is_none());
    }

    #[test]
    fn empreinte_exigee() {
        let good = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD  fichier\n";
        verify(b"abc", good.as_bytes()).unwrap();
        assert!(verify(b"abd", good.as_bytes()).is_err() && verify(b"abc", b"").is_err());
    }

    #[cfg(windows)]
    fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(&mut out);
        for (name, content) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            io::Write::write_all(&mut zip, content).unwrap();
        }
        zip.finish().unwrap();
        out.into_inner()
    }

    #[cfg(not(windows))]
    fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for (name, content) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            tar.append_data(&mut header, name, *content).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn archive_ouverte() {
        let [cli, app] = PROGRAMS.map(|p| format!("git-medulla/{p}"));
        let whole = pack(&[("git-medulla/LICENSE", b"MIT"), (&app, b"app"), (&cli, b"cli")]);
        assert_eq!(extract(&whole).unwrap(), [b"cli".to_vec(), b"app".to_vec()]);
        assert!(extract(&pack(&[(&app, b"app")])).unwrap_err().detail.contains(PROGRAMS[0]));
        assert!(extract(b"abime").is_err() && extract(&whole[..whole.len() / 2]).is_err());
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut n: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        n.sort();
        n
    }

    #[test]
    fn programmes_remplaces_ensemble_ou_pas_du_tout() {
        let tmp = tempfile::tempdir().unwrap();
        let [cli, app] = PROGRAMS.map(|p| tmp.path().join(p));
        std::fs::write(&app, "app 1").unwrap();
        // `hub-cli` absent d'une vieille installation : il est ajouté.
        replace(&app, [b"cli 2".to_vec(), b"app 2".to_vec()]).unwrap();
        assert_eq!((std::fs::read(&cli).unwrap(), std::fs::read(&app).unwrap()), (b"cli 2".to_vec(), b"app 2".to_vec()));
        assert_eq!(names(tmp.path()).len(), 2);
        #[cfg(unix)]
        assert!(std::os::unix::fs::PermissionsExt::mode(&app.metadata().unwrap().permissions()) & 0o100 != 0);

        // L'ancienne app ne peut pas être mise de côté : `hub-cli` revient aussi.
        std::fs::create_dir_all(beside(tmp.path(), PROGRAMS[1], "ancien").join("plein")).unwrap();
        assert!(replace(&app, [b"cli 3".to_vec(), b"app 3".to_vec()]).is_err());
        assert_eq!((std::fs::read(&cli).unwrap(), std::fs::read(&app).unwrap()), (b"cli 2".to_vec(), b"app 2".to_vec()));
        assert_eq!(names(tmp.path()).len(), 3, "aucun fichier provisoire oublié");
    }

    #[test]
    fn app_renommee_ou_installation_deja_en_cours() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("Ma Medulla.exe");
        std::fs::write(&exe, "app 1").unwrap();
        let held = std::fs::File::create(beside(tmp.path(), PROGRAMS[1], "verrou")).unwrap();
        held.lock().unwrap();
        let again = || replace(&exe, [b"cli 2".to_vec(), b"app 2".to_vec()]);
        assert_eq!(again().unwrap_err().kind(), io::ErrorKind::ResourceBusy);
        assert_eq!(std::fs::read(&exe).unwrap(), b"app 1");
        // Fermer ne suffit pas : un programme lancé au même instant par un autre test en garde une copie.
        held.unlock().unwrap();
        again().unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"app 2");
        assert_eq!(names(tmp.path()), ["Ma Medulla.exe", PROGRAMS[0]]);
    }

    #[test]
    fn programme_d_avant_garde_s_il_est_seul() {
        let tmp = tempfile::tempdir().unwrap();
        let olds = PROGRAMS.map(|p| beside(tmp.path(), p, "ancien"));
        olds.iter().for_each(|o| std::fs::write(o, "").unwrap());
        std::fs::write(tmp.path().join(PROGRAMS[1]), "").unwrap();
        forget_old(&tmp.path().join(PROGRAMS[1]));
        assert!(olds[0].exists() && !olds[1].exists());
    }

    #[test]
    fn app_compilee_sur_place_jamais_remplacee() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("target/release/git-medulla");
        assert_eq!(blocked(&exe), None);
        std::fs::write(tmp.path().join("Cargo.toml"), "").unwrap();
        assert_eq!(blocked(&exe), Some(Blocked::Development));
        assert_eq!(blocked(&tmp.path().join("bin/git-medulla")), None);
    }
}
