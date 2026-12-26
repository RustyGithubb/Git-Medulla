//! Un dossier sert de serveur ; le protocole « file » n'est permis qu'ici.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use super::super::{Place, changed_on_server};
use super::*;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=Zoé Test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false", "-c", "maintenance.auto=false"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", if cfg!(windows) { "NUL" } else { "/dev/null" })
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?} : {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn commit(dir: &Path, name: &str) {
    std::fs::write(dir.join(name), name).unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-qm", name]);
}

/// Un serveur, ma copie et celle d'une autre personne, avec une version commune.
fn trio() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "-q", "--bare", "-b", "main", "serveur"]);
    git(tmp.path(), &["clone", "-q", "serveur", "Forêt d'hiver"]);
    let mine = tmp.path().join("Forêt d'hiver");
    commit(&mine, "début");
    git(&mine, &["push", "-q", "origin", "HEAD:main"]);
    git(tmp.path(), &["clone", "-q", "serveur", "autre"]);
    let other = tmp.path().join("autre");
    (tmp, mine, other)
}

fn check(dir: &Path) -> Result<Overview, Failure> {
    let project = dir.to_path_buf();
    let work = move |c: &mut Context| {
        c.protocols = "file";
        fetch(c, &project, Box::new(|_| panic!("jeton demandé hors HTTPS")))?;
        Ok(overview(&project)?.unwrap())
    };
    let mut op = Operation::start(dir, || {}, work)?;
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(result) = op.poll() {
            return result;
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn counts(o: &Overview) -> (usize, usize, usize) {
    (o.changed, o.unsent, o.incoming)
}

#[test]
fn a_jour_en_retard_en_avance_les_deux() {
    let (_tmp, mine, other) = trio();
    assert_eq!(counts(&check(&mine).unwrap()), (0, 0, 0));

    commit(&other, "brouillard");
    commit(&other, "sons");
    git(&other, &["push", "-q"]);
    assert_eq!(overview(&mine).unwrap().unwrap().incoming, 0, "lire l'état ne contacte pas le serveur");
    let before = (git(&mine, &["rev-parse", "HEAD"]), git(&mine, &["status", "--porcelain"]));
    let o = check(&mine).unwrap();
    assert_eq!(counts(&o), (0, 0, 2));
    assert_eq!((git(&mine, &["rev-parse", "HEAD"]), git(&mine, &["status", "--porcelain"])), before);
    assert!(!mine.join("sons").exists());

    commit(&mine, "phare");
    std::fs::create_dir(mine.join("Neuf")).unwrap();
    for name in ["Neuf/a", "Neuf/é", "début"] {
        std::fs::write(mine.join(name), "changé").unwrap();
    }
    let o = check(&mine).unwrap();
    assert_eq!(counts(&o), (3, 1, 2));
    let list: Vec<_> = o.versions.iter().map(|v| (v.message.as_str(), v.place)).collect();
    assert_eq!(list, [("sons", Place::Server), ("brouillard", Place::Server), ("phare", Place::Local), ("début", Place::Both)]);
    assert_eq!(o.versions[0].author, "Zoé Test");
    assert_eq!(o.status(), super::super::status(&mine).unwrap().unwrap());
}

#[test]
fn hors_ligne_l_etat_et_la_date_restent() {
    let (tmp, mine, other) = trio();
    commit(&other, "sons");
    git(&other, &["push", "-q"]);
    let known = check(&mine).unwrap();
    assert!(known.fetched.is_some_and(|d| d.elapsed().unwrap() < Duration::from_secs(20)));
    std::fs::rename(tmp.path().join("serveur"), tmp.path().join("parti")).unwrap();
    check(&mine).unwrap_err();
    assert_eq!(overview(&mine).unwrap().unwrap(), known);
}

#[test]
fn reglages_du_depot_sans_effet_sur_les_versions_d_ici() {
    let (_tmp, mine, other) = trio();
    git(&mine, &["branch", "essai"]);
    git(&mine, &["config", "remote.origin.fetch", "+refs/heads/*:refs/heads/*"]);
    git(&mine, &["config", "remote.origin.prune", "true"]);
    let before = git(&mine, &["for-each-ref", "refs/heads", "refs/tags"]);
    git(&other, &["checkout", "-q", "-b", "essai"]);
    commit(&other, "sons");
    git(&other, &["tag", "v1"]);
    git(&other, &["push", "-q", "origin", "essai", "v1"]);
    check(&mine).unwrap();
    assert_eq!(git(&mine, &["for-each-ref", "refs/heads", "refs/tags"]), before);
}

#[test]
fn serveur_vide_puis_sans_serveur_puis_sans_version() {
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "-q", "--bare", "serveur"]);
    git(tmp.path(), &["init", "-q", "-b", "main", "a"]);
    let dir = tmp.path().join("a");
    assert_eq!(counts(&check(&dir).unwrap()), (0, 0, 0));
    commit(&dir, "un");
    let o = check(&dir).unwrap();
    assert!(!o.remote && !o.empty_server && o.unsent == 0 && o.versions[0].place == Place::Both);
    git(&dir, &["remote", "add", "origin", "../serveur"]);
    let o = check(&dir).unwrap();
    assert!(o.empty_server && o.unsent == 1 && o.versions[0].place == Place::Local, "{o:?}");
}

#[test]
fn branche_jamais_reliee_comparee_a_celle_du_meme_nom() {
    let (_tmp, mine, other) = trio();
    git(&mine, &["branch", "--unset-upstream"]);
    commit(&other, "sons");
    git(&other, &["push", "-q"]);
    // Une adresse à la place d'un nom de serveur n'est pas suivie.
    git(&mine, &["config", "branch.main.remote", "https://exemple.invalid/x.git"]);
    assert_eq!(counts(&check(&mine).unwrap()), (0, 0, 1));
}

#[test]
fn jamais_a_jour_sans_rien_a_comparer() {
    let (tmp, mine, other) = trio();
    assert!(check(&mine).unwrap().compared);
    commit(&other, "sons");
    git(&other, &["push", "-q"]);
    // Copie de travail neuve, absente du serveur, puis version précise.
    for args in [&["checkout", "-q", "-b", "neuve"][..], &["checkout", "-q", "--detach"]] {
        git(&mine, args);
        let o = check(&mine).unwrap();
        assert!(!o.compared && !o.status().compared, "{args:?}");
        assert_eq!(super::super::status(&mine).unwrap().unwrap(), o.status());
    }
    // Envoyée ailleurs que sur le serveur suivi.
    git(&mine, &["checkout", "-q", "main"]);
    git(tmp.path(), &["init", "-q", "--bare", "copie"]);
    git(&mine, &["remote", "add", "copie", "../copie"]);
    commit(&mine, "phare");
    git(&mine, &["push", "-q", "copie", "main"]);
    let o = check(&mine).unwrap();
    assert_eq!((o.unsent, o.incoming), (1, 1));
    assert_eq!(super::super::status(&mine).unwrap().unwrap(), o.status());
}

#[test]
fn document_change_sur_le_serveur() {
    let (_tmp, mine, other) = trio();
    let changed = |name: &str| changed_on_server(&mine, &mine.join(name)).unwrap();
    commit(&mine, "ici seulement.md");
    commit(&other, "GDD [été].md");
    git(&other, &["push", "-q"]);
    assert!(!changed("GDD [été].md"), "rien n'est su avant une vérification");
    check(&mine).unwrap();
    assert!(changed("GDD [été].md") && !changed("ici seulement.md") && !changed("début"));
}
