//! Un dossier sert de serveur ; le protocole « file » n'est permis qu'ici. Demande `git` et `git-lfs`.

use std::time::{Duration, Instant};

use super::super::operation::tests::{git, snapshot, wait};
use super::*;

#[test]
fn adresses() {
    for (text, name) in [
        ("https://github.com/nom/lanterne-creuse", "lanterne-creuse"),
        (" https://github.com/nom/lanterne.git/ ", "lanterne"),
        ("git@github.com:nom/lanterne.git", "lanterne"),
        ("ssh://git@exemple.fr:2222/nom/Forêt.git", "Forêt"),
    ] {
        assert_eq!(Address::parse(text).unwrap().name(), name, "{text}");
    }
    for text in [
        "",
        "http://github.com/a/b",
        "file:///tmp/a",
        "ext::sh -c touch% x",
        "ext::sh",
        "/tmp/a",
        "C:\\Jeux\\a",
        "C:/Jeux/a",
        "../a",
        "--upload-pack=x",
        "https://",
        "https://github.com",
        "https:///a",
        "https://moi:SECRET@github.com/a/b",
        "https://exemple.fr/a/b?private_token=SECRET",
        "ssh://git:SECRET@exemple.fr/a/b",
        "git:SECRET@exemple.fr:a/b",
        "ssh://-oProxyCommand=x/a",
        "-oProxyCommand=x:a",
        "git@-oProxyCommand=x:a",
        "https://github.com/a b",
        "https://github.com/a\nb",
    ] {
        let e = Address::parse(text).unwrap_err();
        assert!(!format!("{e:?}").contains("SECRET"), "{text}");
    }
}

#[test]
fn dossiers_acceptes_et_refuses() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir(tmp.path().join("vide")).unwrap();
    std::fs::create_dir_all(tmp.path().join("pris/x")).unwrap();
    std::fs::write(tmp.path().join("fichier"), "a").unwrap();
    for name in ["neuf", "vide", "Forêt d'hiver", "UE5.7", "comète", "com10"] {
        assert_eq!(destination(tmp.path(), name).unwrap(), tmp.path().join(name));
    }
    for name in ["pris", "fichier", "", ".", "..", "a/b", "a\\b", "C:", "nul", "NUL.txt", "com1", "fin.", "fin ", ".git", "-x", "a\nb"] {
        assert!(destination(tmp.path(), name).is_err(), "{name:?}");
    }
    assert!(destination(&tmp.path().join("absent"), "a").is_err() && destination(Path::new("."), "a").is_err());
    assert!(!tmp.path().join("neuf").exists());
}

/// Un serveur avec un fichier ordinaire et un asset confié à LFS.
fn server(tmp: &Path) -> PathBuf {
    let dir = tmp.join("serveur");
    std::fs::create_dir(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["lfs", "install", "--local", "--skip-repo"]);
    std::fs::write(dir.join(".gitattributes"), "*.uasset filter=lfs diff=lfs merge=lfs -text\n").unwrap();
    // Ne doit pas laisser les assets à moitié reçus.
    std::fs::write(dir.join(".lfsconfig"), "[lfs]\n\tfetchexclude = Content\n").unwrap();
    std::fs::write(dir.join("Été.uproject"), "{}").unwrap();
    std::fs::create_dir(dir.join("Content")).unwrap();
    std::fs::write(dir.join("Content/Héros.uasset"), [7u8; 5000]).unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "un"]);
    dir
}

fn start(address: &str, target: &Path) -> Operation<()> {
    let (address, dir) = (address.to_owned(), target.to_path_buf());
    let work = move |c: &mut Context| {
        c.protocols = "file";
        run(c, &address, &dir, &Resume::default())
    };
    Operation::start_new(target, || {}, work).unwrap()
}

fn names(dir: &Path) -> Vec<String> {
    let mut n: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    n.sort();
    n
}

#[test]
fn fichiers_identiques_assets_compris() {
    let tmp = tempfile::tempdir().unwrap();
    let from = server(tmp.path());
    let parent = tmp.path().join("Mes jeux d'été");
    for (name, exists) in [("Forêt", false), ("Déjà là", true)] {
        let target = parent.join(name);
        std::fs::create_dir_all(if exists { &target } else { &parent }).unwrap();
        wait(&mut start(&format!("file://{}", from.display()), &target)).unwrap();
        let files = |dir: &Path| snapshot(dir).into_iter().map(|(p, c)| (p.strip_prefix(dir).unwrap().to_owned(), c)).filter(|(p, _)| !p.starts_with(".git")).collect::<Vec<_>>();
        assert_eq!(files(&target), files(&from));
        let state = super::super::overview(&target).unwrap().unwrap();
        assert_eq!((state.changed, state.unsent, state.incoming, state.remote), (0, 0, 0, true));
        assert!(git(&target, &["config", "--local", "filter.lfs.required"]) == "true" && target.join(".git/hooks/pre-push").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |d: &Path| d.metadata().unwrap().permissions().mode();
            assert_eq!(mode(&target), mode(&from), "dossier privé");
        }
    }
    assert_eq!(names(&parent), ["Déjà là", "Forêt"]);
}

#[test]
fn echec_ou_annulation_sans_reste() {
    let tmp = tempfile::tempdir().unwrap();
    let from = server(tmp.path());
    let parent = tmp.path().join("jeux");
    std::fs::create_dir(&parent).unwrap();

    wait(&mut start("file:///absent/x", &parent.join("a"))).unwrap_err();
    assert!(names(&parent).is_empty());

    // Asset perdu par le serveur : pas de projet à moitié complet.
    std::fs::remove_dir_all(from.join(".git/lfs/objects")).unwrap();
    wait(&mut start(&format!("file://{}", from.display()), &parent.join("a"))).unwrap_err();
    assert!(names(&parent).is_empty());

    // Le serveur accepte la connexion, puis se tait.
    let mute = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = Address::parse(&format!("https://{}/a/b.git", mute.local_addr().unwrap())).unwrap();
    let mut op = clone(&address, &parent.join("a"), Box::new(|_| Ok(None)), &Resume::default(), || {}).unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while names(&parent).is_empty() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    op.cancel();
    assert_eq!(wait(&mut op).unwrap_err().kind, Kind::Cancelled);
    assert!(names(&parent).is_empty());
}

#[test]
fn depot_vide() {
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "-q", "--bare", "serveur"]);
    let target = tmp.path().join("a");
    wait(&mut start(&format!("file://{}", tmp.path().join("serveur").display()), &target)).unwrap();
    assert_eq!(names(&target), [".git"]);
}

#[test]
fn version_principale_absente_ou_assets_sans_protection_refuses() {
    let tmp = tempfile::tempdir().unwrap();
    let from = server(tmp.path());
    let address = format!("file://{}", from.display());
    std::fs::write(from.join(".lfsconfig"), "[lfs]\n\turl = http://exemple.invalid/lfs\n").unwrap();
    git(&from, &["commit", "-qam", "deux"]);
    let e = wait(&mut start(&address, &tmp.path().join("a"))).unwrap_err();
    assert!(e.error.message.contains("non protégé"), "{e:?}");
    git(&from, &["symbolic-ref", "HEAD", "refs/heads/absente"]);
    let e = wait(&mut start(&address, &tmp.path().join("a"))).unwrap_err();
    assert!(e.error.message.contains("version principale"), "{e:?}");
    assert_eq!(names(tmp.path()), ["serveur"]);
}

#[test]
fn dans_un_dossier_deja_sous_git() {
    let tmp = tempfile::tempdir().unwrap();
    let from = server(tmp.path());
    git(tmp.path(), &["init", "-q"]);
    // Réglage du dépôt qui entoure : sans rapport avec le clone.
    git(tmp.path(), &["config", "core.sshCommand", "x"]);
    let address = format!("file://{}", from.display());
    let mut ops: Vec<_> = ["a", "b"].iter().map(|n| start(&address, &tmp.path().join(n))).collect();
    ops.iter_mut().for_each(|op| wait(op).unwrap());
}

#[test]
fn serveur_ecrit_d_une_seule_facon() {
    for (address, expected) in [
        ("https://github.com/a/b.git", Some("https://github.com")),
        ("https://GitHub.com:443/a/b", Some("https://github.com")),
        ("https://nas.exemple:8443/a/b", Some("https://nas.exemple:8443")),
        ("https://[fd00::1]:3000/a", Some("https://[fd00::1]:3000")),
        ("http://nas.exemple/a", None),
        ("https://zoe@nas.exemple/a", None),
        ("https://nas.exemple:/a", None),
        ("https://nas.exemple:99999/a", None),
        ("https://nas_x\nhelper=x/a", None),
        ("https://nas=x/a", None),
        ("https://nas.exemple", None),
        ("git@nas.exemple:a/b", None),
    ] {
        assert_eq!(origin(address).as_deref(), expected, "{address}");
    }
}

#[test]
fn clonage_coupe_repris() {
    let tmp = tempfile::tempdir().unwrap();
    let from = server(tmp.path());
    let parent = tmp.path().join("jeux");
    let half = parent.join("moitie");
    std::fs::create_dir_all(half.join(".git/lfs")).unwrap();
    let resume = Resume::default();
    let folder = || tempfile::Builder::new().prefix(crate::vcs::TEMPORARY).tempdir_in(&parent).unwrap();
    let address = format!("file://{}", from.display());
    // Rien d'arrivé : rien à garder.
    assert!(!resume.keep(&address, folder(), &half) && !resume.is_some());
    // L'asset est arrivé avant la coupure ; depuis, le serveur ne l'a plus : seul ce qui est gardé peut servir.
    std::fs::rename(from.join(".git/lfs/objects"), half.join(".git/lfs/objects")).unwrap();
    assert!(resume.keep(&address, folder(), &half) && resume.is_some() && !half.exists());
    let (again, target) = (resume.clone(), parent.join("a"));
    let dir = target.clone();
    let work = move |c: &mut Context| {
        c.protocols = "file";
        run(c, &address, &dir, &again)
    };
    wait(&mut Operation::start_new(&target, || {}, work).unwrap()).unwrap();
    assert_eq!(std::fs::read(target.join("Content/Héros.uasset")).unwrap(), [7u8; 5000]);
    assert_eq!((names(&parent), resume.is_some()), (vec!["a".to_owned()], false));
}

#[test]
fn reprise_ratee_garde_ce_qui_etait_arrive() {
    let tmp = tempfile::tempdir().unwrap();
    let from = server(tmp.path());
    let parent = tmp.path().join("jeux");
    let half = parent.join("moitie");
    std::fs::create_dir_all(half.join(".git/lfs/incomplete")).unwrap();
    std::fs::write(half.join(".git/lfs/incomplete/debut"), "x").unwrap();
    let resume = Resume::default();
    let address = format!("file://{}", from.display());
    let folder = tempfile::Builder::new().prefix(crate::vcs::TEMPORARY).tempdir_in(&parent).unwrap();
    assert!(resume.keep(&address, folder, &half));
    // L'asset manque sur le serveur : l'essai échoue sans que le réseau soit en cause.
    std::fs::remove_dir_all(from.join(".git/lfs/objects")).unwrap();
    let (again, target) = (resume.clone(), parent.join("a"));
    let dir = target.clone();
    let work = move |c: &mut Context| {
        c.protocols = "file";
        run(c, &address, &dir, &again)
    };
    let e = wait(&mut Operation::start_new(&target, || {}, work).unwrap()).unwrap_err();
    assert!(e.kind != Kind::Offline && e.error.message.contains("sont gardés") && resume.is_some() && !target.exists(), "{e:?}");
    resume.clear();
    assert!(names(&parent).is_empty());
}
