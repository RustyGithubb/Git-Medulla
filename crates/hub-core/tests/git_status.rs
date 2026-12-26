//! État Git lu sur de vrais dépôts, créés dans un dossier temporaire. Demande `git` et `git-lfs`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use hub_core::vcs::{Status, status};

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false"])
        // Sinon Git range le dépôt en arrière-plan après un commit, pendant qu'on le compare.
        .args(["-c", "maintenance.auto=false"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", if cfg!(windows) { "NUL" } else { "/dev/null" })
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git est nécessaire à ce test");
    assert!(out.status.success(), "git {args:?} : {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// Dépôt avec une version, dans un dossier au nom accentué.
fn repo() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Forêt d'hiver");
    std::fs::create_dir(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    std::fs::write(dir.join("Été.txt"), "un").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "un"]);
    (tmp, dir)
}

/// Serveur injoignable, dont on connaît la version `known`.
fn add_remote(dir: &Path, known: &str) {
    git(dir, &["remote", "add", "origin", "https://192.0.2.1/absent.git"]);
    git(dir, &["update-ref", "refs/remotes/origin/main", known]);
    git(dir, &["config", "branch.main.remote", "origin"]);
    git(dir, &["config", "branch.main.merge", "refs/heads/main"]);
}

fn read(dir: &Path) -> Status {
    status(dir).unwrap().expect("dépôt reconnu")
}

/// Contenu et date de tout l'arbre, `.git` compris.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, (Option<Vec<u8>>, SystemTime)> {
    let mut out = BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(p) = todo.pop() {
        let meta = std::fs::metadata(&p).unwrap();
        if meta.is_dir() {
            todo.extend(std::fs::read_dir(&p).unwrap().map(|e| e.unwrap().path()));
        }
        let content = meta.is_file().then(|| std::fs::read(&p).unwrap());
        out.insert(p, (content, meta.modified().unwrap()));
    }
    out
}

/// Change la date d'un fichier, pas son contenu.
fn touch(file: &Path) {
    std::fs::File::options().write(true).open(file).unwrap().set_modified(SystemTime::now() + Duration::from_secs(60)).unwrap();
}

#[test]
fn sans_depot() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(status(tmp.path()), Ok(None));
}

#[test]
fn depot_abime_signale() {
    let (_tmp, dir) = repo();
    std::fs::remove_file(dir.join(".git/HEAD")).unwrap();
    let e = status(&dir).unwrap_err();
    assert!(e.message.contains("Git") && !e.detail.is_empty());
}

#[test]
fn aucun_changement_puis_modifie_ajoute_supprime() {
    let (_tmp, dir) = repo();
    assert_eq!(read(&dir), Status::default());
    std::fs::write(dir.join("Été.txt"), "deux").unwrap();
    assert!(read(&dir).changed);
    std::fs::write(dir.join("Été.txt"), "un").unwrap();
    assert!(!read(&dir).changed);
    std::fs::write(dir.join("nouveau.txt"), "").unwrap();
    assert!(read(&dir).changed);
    std::fs::remove_file(dir.join("nouveau.txt")).unwrap();
    std::fs::remove_file(dir.join("Été.txt")).unwrap();
    assert!(read(&dir).changed);
}

#[test]
fn projet_en_sous_dossier() {
    let (_tmp, dir) = repo();
    let project = dir.join("Jeux/À moi");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(dir.join("Été.txt"), "modifié ailleurs").unwrap();
    assert!(!read(&project).changed, "seul le dossier du projet compte");
    std::fs::write(project.join("Jeu.uproject"), "{}").unwrap();
    assert!(read(&project).changed);
}

#[test]
fn versions_connues_du_serveur_sans_le_contacter() {
    let start = Instant::now();
    let (_tmp, dir) = repo();
    let first = git(&dir, &["rev-parse", "HEAD"]);
    git(&dir, &["commit", "-qm", "deux", "--allow-empty"]);
    let second = git(&dir, &["rev-parse", "HEAD"]);

    add_remote(&dir, &first);
    assert_eq!(read(&dir), Status { unsent: true, remote: true, compared: true, ..Status::default() });
    git(&dir, &["update-ref", "refs/remotes/origin/main", &second]);
    assert_eq!(read(&dir), Status { remote: true, compared: true, ..Status::default() });
    git(&dir, &["reset", "-q", "--hard", &first]);
    assert_eq!(read(&dir), Status { incoming: true, remote: true, compared: true, ..Status::default() });

    // Copie de travail jamais envoyée.
    git(&dir, &["checkout", "-qb", "essai"]);
    assert!(!read(&dir).unsent);
    git(&dir, &["commit", "-qm", "trois", "--allow-empty"]);
    assert!(read(&dir).unsent);
    assert!(start.elapsed() < Duration::from_secs(20), "aucune attente du réseau");
}

#[test]
fn depot_sans_aucune_version() {
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "-q"]);
    git(tmp.path(), &["remote", "add", "origin", "https://192.0.2.1/absent.git"]);
    assert_eq!(read(tmp.path()), Status { remote: true, ..Status::default() });
}

#[test]
fn fichier_touche_rien_n_est_ecrit() {
    let (_tmp, dir) = repo();
    touch(&dir.join("Été.txt"));
    let before = snapshot(&dir);
    assert!(!read(&dir).changed);
    assert!(before == snapshot(&dir), "le dépôt a changé");
}

#[test]
fn lfs_rien_n_est_ecrit_et_etat_juste() {
    let (_tmp, dir) = repo();
    git(&dir, &["lfs", "install", "--local"]);
    std::fs::write(dir.join(".gitattributes"), "*.uasset filter=lfs diff=lfs merge=lfs -text\n").unwrap();
    let assets = [dir.join("Forêt.uasset"), dir.join("b.uasset")];
    for (i, a) in assets.iter().enumerate() {
        std::fs::write(a, vec![i as u8; 5000]).unwrap();
    }
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "assets"]);
    assert!(git(&dir, &["cat-file", "blob", "HEAD:b.uasset"]).starts_with("version https://git-lfs"), "asset bien suivi par LFS");

    // Le cas où LFS écrirait : contenu inchangé, mais absent de sa réserve.
    std::fs::remove_dir_all(dir.join(".git/lfs/objects")).unwrap();
    assets.iter().for_each(|a| touch(a));
    let before = snapshot(&dir);
    assert!(!read(&dir).changed, "touché mais identique");
    assert!(before == snapshot(&dir), "le dépôt a changé");

    // Même taille, contenu différent.
    std::fs::write(&assets[1], vec![9; 5000]).unwrap();
    touch(&assets[1]);
    let before = snapshot(&dir);
    assert!(read(&dir).changed);
    assert!(before == snapshot(&dir), "le dépôt a changé");
}

/// Dépôt dont `b.uasset` est suivi par LFS, puis touché sans être modifié.
fn add_touched_lfs(dir: &Path) {
    git(dir, &["lfs", "install", "--local"]);
    std::fs::write(dir.join(".gitattributes"), "*.uasset filter=lfs -text\n").unwrap();
    std::fs::write(dir.join("b.uasset"), vec![1; 5000]).unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-qm", "asset"]);
    touch(&dir.join("b.uasset"));
}

#[test]
fn aucun_programme_du_depot_n_est_lance() {
    for name in ["x", "a=b"] {
        let (_tmp, dir) = repo();
        std::fs::write(dir.join(".gitattributes"), format!("*.txt filter={name}\n")).unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-qm", "filtre"]);
        let config = std::fs::read_to_string(dir.join(".git/config")).unwrap();
        std::fs::write(dir.join(".git/config"), format!("{config}[filter \"{name}\"]\n\tclean = touch lance; cat\n\trequired = true\n")).unwrap();
        touch(&dir.join("Été.txt"));
        let before = snapshot(&dir);
        status(&dir).unwrap();
        assert!(before == snapshot(&dir), "programme du filtre {name} lancé");
    }
}

#[test]
fn sous_module_avec_lfs() {
    let (_tmp, dir) = repo();
    let (_tmp2, plugin) = repo();
    let sub = dir.join("Plugins/À part");
    git(&dir, &["-c", "protocol.file.allow=always", "submodule", "--quiet", "add", plugin.to_str().unwrap(), "Plugins/À part"]);
    add_touched_lfs(&sub);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "plugin"]);
    touch(&sub.join("b.uasset"));
    let before = snapshot(&dir);
    assert!(!read(&dir).changed, "touché mais identique");
    assert!(before == snapshot(&dir), "le dépôt a changé");
    std::fs::write(sub.join("neuf.txt"), "").unwrap();
    assert!(read(&dir).changed);
}

#[test]
fn branche_suivie_locale_et_version_detachee() {
    let (_tmp, dir) = repo();
    let first = git(&dir, &["rev-parse", "HEAD"]);
    add_remote(&dir, &first);
    git(&dir, &["commit", "-qm", "deux", "--allow-empty"]);
    git(&dir, &["checkout", "-qb", "essai", "--track", "main"]);
    assert!(read(&dir).unsent, "au même point que main, mais jamais envoyé");
    git(&dir, &["checkout", "-q", "main"]);
    git(&dir, &["commit", "-qm", "trois", "--allow-empty"]);
    git(&dir, &["checkout", "-q", "essai"]);
    assert!(!read(&dir).incoming, "en retard sur une branche locale seulement");

    git(&dir, &["tag", "v1"]);
    git(&dir, &["checkout", "-q", "v1"]);
    assert!(!read(&dir).unsent);
}

#[test]
fn projet_ignore_par_le_depot_parent() {
    let (_tmp, dir) = repo();
    let project = dir.join("Jeux/Test");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("Jeu.uproject"), "{}").unwrap();
    std::fs::write(dir.join(".gitignore"), "/Jeux/\n").unwrap();
    assert_eq!(status(&project), Ok(None));
    git(&dir, &["add", "-f", "Jeux/Test/Jeu.uproject"]);
    assert!(status(&project).unwrap().is_some(), "suivi malgré tout");
}

#[test]
fn date_de_la_derniere_recuperation() {
    let (_tmp, dir) = repo();
    let first = git(&dir, &["rev-parse", "HEAD"]);
    add_remote(&dir, &first);
    assert_eq!(read(&dir).fetched, None);
    let project = dir.join("Jeux");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(dir.join(".git/FETCH_HEAD"), "").unwrap();
    let date = dir.join(".git/FETCH_HEAD").metadata().unwrap().modified().unwrap();
    assert_eq!(read(&project).fetched, Some(date));
}
