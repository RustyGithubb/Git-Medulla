//! Scan des projets, sur les faux projets de `tests/fixtures`.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use hub_core::projects::{Scan, scan};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/projets")
}

fn run(dirs: &[PathBuf]) -> Scan {
    scan(dirs, |_| false)
}

fn names(s: &Scan) -> Vec<&str> {
    s.projects.iter().map(|p| p.name.as_str()).collect()
}

fn add_project(dir: &Path, name: &str) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let file = dir.join(format!("{name}.uproject"));
    fs::write(&file, r#"{ "EngineAssociation": "5.7" }"#).unwrap();
    file
}

/// Date et contenu de chaque fichier et dossier.
fn fingerprint(dir: &Path) -> BTreeMap<PathBuf, (SystemTime, Option<Vec<u8>>)> {
    let mut out = BTreeMap::from([(dir.to_path_buf(), (fs::metadata(dir).unwrap().modified().unwrap(), None))]);
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(fingerprint(&p));
        } else {
            out.insert(p.clone(), (fs::metadata(&p).unwrap().modified().unwrap(), Some(fs::read(&p).unwrap())));
        }
    }
    out
}

#[test]
fn liste_exacte_sans_rien_modifier() {
    let dir = fixtures();
    let before = fingerprint(&dir);
    let s = run(std::slice::from_ref(&dir));

    let found: Vec<_> =
        s.projects.iter().map(|p| (p.name.as_str(), p.file.strip_prefix(&dir).unwrap().to_path_buf(), p.engine_association.as_deref(), p.problem.is_some())).collect();
    assert_eq!(
        found,
        [
            ("Abîmé", PathBuf::from("Abîmé/Abîmé.uproject"), None, true),
            ("Compilé", PathBuf::from("Compilé/Compilé.uproject"), Some("{0A1B2C3D-0000-4000-8000-000000000001}"), false),
            ("Forêt d'hiver", PathBuf::from("Été 2026/Forêt d'hiver/Forêt d'hiver.uproject"), Some("5.6"), false),
            ("Simple", PathBuf::from("Simple/Simple.uproject"), Some("5.7"), false),
        ]
    );
    assert!(s.warnings.is_empty() && !s.cancelled);
    assert_eq!(fingerprint(&dir), before);
}

#[test]
fn dossier_inexistant_signale_sans_arreter() {
    let dir = tempfile::tempdir().unwrap();
    add_project(&dir.path().join("Jeu"), "Jeu");
    let missing = dir.path().join("Disque débranché");
    let s = run(&[missing.clone(), dir.path().join("Jeu")]);
    assert_eq!(names(&s), ["Jeu"]);
    assert_eq!(s.warnings.len(), 1);
    assert!(s.warnings[0].message.contains(&missing.display().to_string()));
}

#[test]
fn dossiers_choisis_qui_se_recouvrent() {
    let dir = tempfile::tempdir().unwrap();
    add_project(&dir.path().join("Jeu"), "Jeu");
    let root = dir.path().to_path_buf();
    assert_eq!(names(&run(&[root.join("Jeu"), root.clone(), root])), ["Jeu"]);
}

#[test]
fn chemin_long() {
    let dir = tempfile::tempdir().unwrap();
    let mut deep = dir.path().to_path_buf();
    for _ in 0..12 {
        deep.push("un dossier au nom assez long");
    }
    let file = add_project(&deep, "Loin");
    assert!(file.as_os_str().len() > 260);
    let s = run(&[dir.path().to_path_buf()]);
    assert_eq!(s.projects[0].file, file);
    assert!(s.warnings.is_empty());
}

#[test]
fn annulation_en_cours_de_scan() {
    let dir = tempfile::tempdir().unwrap();
    let dirs: Vec<_> = (0..5).map(|i| dir.path().join(format!("Jeu {i}"))).collect();
    for (i, d) in dirs.iter().enumerate() {
        add_project(d, &format!("Jeu {i}"));
    }
    let calls = Cell::new(0);
    let s = scan(&dirs, |_| {
        calls.set(calls.get() + 1);
        calls.get() > 2
    });
    assert!(s.cancelled);
    assert_eq!(names(&s), ["Jeu 0", "Jeu 1"]);
}

#[cfg(unix)]
#[test]
fn liens_non_suivis_sauf_dossier_choisi() {
    use std::os::unix::fs::symlink;
    let (dir, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let root = dir.path();
    add_project(&root.join("Jeu"), "Jeu");
    symlink(root, root.join("Jeu/boucle")).unwrap();
    symlink(root.join("absent"), root.join("cassé")).unwrap();
    add_project(outside.path(), "Ailleurs");
    let link = root.join("raccourci");
    symlink(outside.path(), &link).unwrap();

    let s = run(&[root.to_path_buf()]);
    assert_eq!(names(&s), ["Jeu"]);
    assert!(s.warnings.is_empty());
    assert_eq!(names(&run(&[link])), ["Ailleurs"]);
}

/// Dossier listable mais non traversable : le projet est vu, et signalé illisible.
#[cfg(unix)]
#[test]
fn projet_inaccessible_reste_liste() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("Jeu");
    let file = add_project(&game, "Jeu");
    fs::set_permissions(&game, fs::Permissions::from_mode(0o400)).unwrap();
    // L'administrateur lit tout : rien à vérifier dans ce cas.
    let readable = fs::read(&file).is_ok();
    let s = run(&[dir.path().to_path_buf()]);
    fs::set_permissions(&game, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(names(&s), ["Jeu"]);
    assert_eq!(s.projects[0].problem.is_some(), !readable);
}

#[cfg(unix)]
#[test]
fn sous_dossier_interdit_signale() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    add_project(&dir.path().join("Jeu"), "Jeu");
    let closed = dir.path().join("Fermé");
    fs::create_dir(&closed).unwrap();
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    // L'administrateur lit tout : rien à vérifier dans ce cas.
    let readable = fs::read_dir(&closed).is_ok();
    let s = run(&[dir.path().to_path_buf()]);
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(names(&s), ["Jeu"]);
    assert_eq!(s.warnings.len(), usize::from(!readable));
}

#[test]
fn unity_et_depots_sans_moteur() {
    use hub_core::projects::Kind;
    let tmp = tempfile::tempdir().unwrap();
    let write = |path: &str, text: &str| {
        let path = tmp.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    let repository = |path: &str| write(&format!("{path}/.git/HEAD"), "ref: refs/heads/main\n");
    let unity = |path: &str| write(&format!("{path}/ProjectSettings/ProjectVersion.txt"), "m_EditorVersion: 2022.3.10f1\n");

    unity("Phare");
    // Les paquets d'Unity contiennent des exemples.
    unity("Phare/Library/PackageCache/exemple");
    repository("Équipe");
    unity("Équipe/Client");
    repository("Jeu");
    add_project(&tmp.path().join("Jeu"), "Jeu");
    repository("Jeu/Plugins/Outil");
    repository("mon.app");
    write("mon.app/Cargo.toml", "");
    repository("mon.app/essais/copie");
    add_project(&tmp.path().join("mon.app/tests/fixtures/Faux"), "Faux");
    add_project(&tmp.path().join("mon.app/target/Copie"), "Copie");
    // Un sous-module, et les outils d'un dossier caché.
    write("module/.git", "gitdir: ../mon.app/.git/modules/module\n");
    repository(".outils/extension");
    fs::create_dir_all(tmp.path().join("faux/.git")).unwrap();

    let s = run(&[tmp.path().into(), tmp.path().join("mon.app")]);
    let found: Vec<_> = s.projects.iter().map(|p| (p.kind(), p.name.as_str(), p.engine_association.as_deref())).collect();
    assert_eq!(
        found,
        [(Kind::Unity, "Client", Some("2022.3.10f1")), (Kind::Unreal, "Jeu", Some("5.7")), (Kind::Plain, "mon.app", None), (Kind::Unity, "Phare", Some("2022.3.10f1"))]
    );
    assert!(s.projects.iter().all(|p| p.problem.is_none()) && s.warnings.is_empty());
}
