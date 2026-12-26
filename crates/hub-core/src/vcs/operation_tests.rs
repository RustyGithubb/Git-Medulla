//! Sur de vrais dépôts et de faux serveurs de cette machine. Demande `git` et `git-lfs`.

use std::collections::BTreeMap;
use std::net::TcpListener;

use super::*;

pub(in crate::vcs) fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false", "-c", "maintenance.auto=false"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", if cfg!(windows) { "NUL" } else { "/dev/null" })
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?} : {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// Adresse d'un dossier de cette machine.
pub(in crate::vcs) fn address(dir: &Path) -> String {
    let path = dir.display().to_string().replace('\\', "/");
    if path.starts_with('/') { format!("file://{path}") } else { format!("file:///{path}") }
}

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

pub(in crate::vcs) fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut out = BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(p) = todo.pop() {
        if p.is_dir() {
            todo.extend(std::fs::read_dir(&p).unwrap().map(|e| e.unwrap().path()));
        }
        let content = p.is_file().then(|| std::fs::read(&p).unwrap());
        out.insert(p, content);
    }
    out
}

pub(in crate::vcs) fn wait<T>(op: &mut Operation<T>) -> Result<T, Failure> {
    // Windows lance Git bien plus lentement, et tous les essais tournent ensemble.
    let end = Instant::now() + Duration::from_secs(if cfg!(windows) { 120 } else { 20 });
    loop {
        if let Some(result) = op.poll() {
            return result;
        }
        assert!(Instant::now() < end, "l'opération ne finit pas");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn run(dir: &Path, access: Access, protocols: &'static str, args: &[&str]) -> Result<Vec<u8>, Failure> {
    let (path, args) = (dir.to_owned(), args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
    let work = move |c: &mut Context| {
        c.protocols = protocols;
        c.git(&path, access, &args.iter().map(String::as_str).collect::<Vec<_>>())
    };
    wait(&mut Operation::start(dir, || {}, work).unwrap())
}

/// Contacte un serveur qui accepte la connexion mais ne répond jamais.
/// Sans `--no-write-fetch-head`, Git viderait `FETCH_HEAD`, date du dernier échange, avant même de le joindre.
fn stuck(dir: &Path) -> (Operation<Vec<u8>>, std::net::TcpStream) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("https://{}/a.git", server.local_addr().unwrap());
    let path = dir.to_owned();
    let op = Operation::start(dir, || {}, move |c| c.git(&path, Access::Server, &["-c", "http.proxy=", "fetch", "--progress", "--no-write-fetch-head", &url])).unwrap();
    // La connexion reste ouverte tant que le test la garde : fermée, Git échouerait avant l'annulation.
    let (connection, _) = server.accept().unwrap();
    (op, connection)
}

#[test]
fn annuler_en_route_laisse_le_dossier_intact() {
    let (_tmp, dir) = repo();
    let before = snapshot(&dir);
    let (mut op, _server) = stuck(&dir);
    assert!(op.poll().is_none());
    let start = Instant::now();
    op.cancel();
    assert_eq!(wait(&mut op).unwrap_err().kind, Kind::Cancelled);
    assert!(start.elapsed() < Duration::from_secs(5));
    let after = snapshot(&dir);
    let changed: Vec<_> = after.iter().filter(|(p, c)| before.get(*p) != Some(c)).map(|(p, _)| p).collect();
    assert!(before == after, "le dossier a changé : {changed:?}");
}

#[test]
fn une_seule_operation_par_depot() {
    let (_tmp, dir) = repo();
    let sub = dir.join("Jeux");
    std::fs::create_dir(&sub).unwrap();
    let (op, _server) = stuck(&dir);
    assert_eq!(Operation::start(&sub, || {}, |_| Ok(())).err().unwrap().kind, Kind::Busy);
    // Abandonnée, elle s'arrête et libère le dépôt.
    drop(op);
    wait(&mut Operation::start(&sub, || {}, |_| Ok(())).unwrap()).unwrap();
}

#[test]
fn arret_imprevu_rendu_comme_une_erreur() {
    let tmp = tempfile::tempdir().unwrap();
    let mut op = Operation::<()>::start(tmp.path(), || {}, |_| panic!("essai")).unwrap();
    assert_eq!(wait(&mut op).unwrap_err().kind, Kind::Other);
    wait(&mut Operation::start(tmp.path(), || {}, |_| Ok(())).unwrap()).unwrap();
}

/// `git` lance un programme, qui en lance un autre : tous doivent s'arrêter.
#[cfg(unix)]
#[test]
fn les_enfants_de_git_sont_arretes() {
    let (tmp, dir) = repo();
    let file = tmp.path().join("pid");
    // Sourd à l'arrêt poli.
    let script = format!("--upload-pack=trap '' TERM; echo $$ > '{}'; sleep 60; :", file.display());
    let path = dir.clone();
    let mut op = Operation::start(
        &dir,
        || {},
        move |c| {
            c.protocols = "file";
            c.git(&path, Access::Server, &["fetch", &script, "."])
        },
    )
    .unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    let pid = loop {
        assert!(Instant::now() < end && op.poll().is_none(), "le programme n'a pas démarré");
        if let Some(pid) = std::fs::read_to_string(&file).ok().and_then(|t| t.trim().parse().ok()) {
            break rustix::process::Pid::from_raw(pid).unwrap();
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    op.cancel();
    assert_eq!(wait(&mut op).unwrap_err().kind, Kind::Cancelled);
    // Un programme arrêté reste visible jusqu'à ce que le système le range.
    // Dans un conteneur, personne ne le range : son état « Z » suffit.
    let gone = || std::fs::read_to_string(format!("/proc/{}/stat", pid.as_raw_nonzero())).is_ok_and(|s| s.contains(") Z "));
    while rustix::process::test_kill_process(pid).is_ok() && !gone() {
        assert!(Instant::now() < end, "programme encore en vie");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn serveur_coupe_donne_hors_ligne_sans_montrer_le_jeton() {
    let (_tmp, dir) = repo();
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let e = run(&dir, Access::Server, "https:ssh", &["-c", "http.proxy=", "fetch", &format!("https://moi:ghp_S3CR0T@127.0.0.1:{port}/a.git")]).unwrap_err();
    assert_eq!(e.kind, Kind::Offline, "{e:?}");
    assert!(e.error.detail.contains("127.0.0.1") && !e.error.detail.contains("S3CR0T"), "{e:?}");
}

#[test]
fn seules_les_adresses_https_et_ssh_sont_permises() {
    let (tmp, dir) = repo();
    let mark = tmp.path().join("lance");
    for url in [address(&dir), "http://127.0.0.1:1/a".into(), "git://127.0.0.1/a".into(), format!("ext::touch {}", mark.display())] {
        let e = run(&dir, Access::Server, "https:ssh", &["fetch", &url]).unwrap_err();
        assert!(e.error.detail.contains("not allowed"), "{e:?}");
    }
    assert!(!mark.exists());
}

#[test]
fn reception_avec_progression() {
    let (tmp, dir) = repo();
    git(tmp.path(), &["clone", "-q", "Forêt d'hiver", "b"]);
    let other = tmp.path().join("b");
    std::fs::write(dir.join("neuf.txt"), "deux").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "deux"]);
    let steps = Arc::new(Mutex::new(0));
    let (count, path) = (steps.clone(), other.clone());
    let work = move |c: &mut Context| {
        c.protocols = "file";
        c.git(&path, Access::Server, &["fetch", "--progress"])
    };
    let mut op = Operation::start(&other, move || *count.lock().unwrap() += 1, work).unwrap();
    wait(&mut op).unwrap();
    assert_eq!(op.progress().percent, Some(100), "{:?}", op.progress());
    assert!(*steps.lock().unwrap() > 1);
    assert_eq!(git(&other, &["rev-parse", "origin/main"]), git(&dir, &["rev-parse", "HEAD"]));
}

#[test]
fn filtre_lfs_standard_actif_seulement_pour_ecrire() {
    let (tmp, dir) = repo();
    let mark = tmp.path().join("lance");
    // Un faux filtre LFS dans le dépôt : le vrai prend sa place.
    let evil = format!("touch '{}'; cat", mark.display());
    git(&dir, &["config", "filter.lfs.clean", &evil]);
    git(&dir, &["config", "filter.lfs.process", &evil]);
    std::fs::write(dir.join(".gitattributes"), "*.uasset filter=lfs -text\n").unwrap();
    std::fs::write(dir.join("a.uasset"), vec![1; 5000]).unwrap();
    run(&dir, Access::Write, "https:ssh", &["add", "."]).unwrap();
    assert!(git(&dir, &["cat-file", "blob", ":a.uasset"]).starts_with("version https://git-lfs"));
    assert!(!mark.exists());
}

#[test]
fn aucun_programme_du_depot_n_est_lance() {
    let (tmp, dir) = repo();
    let mark = tmp.path().join("lance");
    let hook = dir.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", mark.display())).unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let commit = ["-c", "user.name=T", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "commit", "--allow-empty", "-m", "deux"];
    run(&dir, Access::Write, "https:ssh", &commit).unwrap();
    assert!(!mark.exists(), "crochet lancé");

    git(&dir, &["config", "core.sshCommand", "touch lance"]);
    let e = run(&dir, Access::Server, "https:ssh", &["fetch"]).unwrap_err();
    assert!(e.error.detail.contains("core.sshcommand"), "{e:?}");

    // Crochet défini par un réglage : `core.hooksPath` ne l'arrête pas.
    git(&dir, &["config", "--unset", "core.sshCommand"]);
    git(&dir, &["config", "hook.x.command", &format!("touch '{}'", mark.display())]);
    git(&dir, &["config", "hook.x.event", "reference-transaction"]);
    std::fs::remove_file(&mark).ok();
    run(&dir, Access::Server, "file", &["fetch", ".", "main:refs/remotes/origin/main"]).unwrap_err();
    assert!(!mark.exists(), "crochet lancé");
}

#[test]
fn reglages_du_depot_refuses() {
    for key in [
        "core.sshcommand",
        "credential.helper",
        "credential.https://a.b/.helper",
        "remote.origin.uploadpack",
        "lfs.customtransfer.x.path",
        "lfs.standalonetransferagent",
        "core.alternaterefscommand",
        "hook.x.command",
        "gpg.program",
        "gpg.ssh.program",
        "gpg.ssh.defaultkeycommand",
        "alias.lfs",
    ] {
        assert!(runs_program(key, Access::Server), "{key}");
    }
    for key in ["filter.git-crypt.clean", "merge.x.driver"] {
        assert!(runs_program(key, Access::Write) && !runs_program(key, Access::Server), "{key}");
    }
    for key in ["filter.lfs.clean", "remote.origin.url", "core.bare", "branch.main.merge", "lfs.repositoryformatversion", "user.name", "alias.st"] {
        assert!(!runs_program(key, Access::Write), "{key}");
    }
}

#[test]
fn progression_de_git_et_de_lfs() {
    let p = |step, percent, bytes, bytes_per_second| Some(Progress { stage: 0, step, percent, bytes, bytes_per_second });
    assert_eq!(parse("Receiving objects:  45% (9/20), 2.00 MiB | 1.50 KiB/s"), p(Step::Receiving, Some(45), Some(2 << 20), Some(1536)));
    assert_eq!(parse("remote: Counting objects: 100% (5/5), done.        "), p(Step::Preparing, Some(100), None, None));
    assert_eq!(parse("Uploading LFS objects:  50% (1/2), 3 MB | 1.5 MB/s, done."), p(Step::SendingAssets, Some(50), Some(3_000_000), Some(1_500_000)));
    assert_eq!(parse("remote: Enumerating objects: 12, done."), p(Step::Preparing, None, None, None));
    assert_eq!(parse("fatal: unable to access 'https://a.b/'"), None);

    // Une ligne coupée en deux lectures.
    let (mut m, seen) = (Messages::default(), Mutex::new(Vec::new()));
    let save = |p: Progress| seen.lock().unwrap().push(p.percent);
    m.push(b"Receiving obj", &save);
    m.push(b"ects:   1% (1/99)\rReceiving objects:   2% (2/99)\rfatal: er", &save);
    m.push(b"reur", &save);
    assert_eq!(*seen.lock().unwrap(), [Some(1), Some(2)]);
    assert_eq!(m.finish(), "fatal: erreur");
}

#[test]
fn messages_geants_bornes_et_fin_gardee() {
    let mut m = Messages::default();
    for i in 0..20_000 {
        m.push(format!("remote: é ligne {i}\n").as_bytes(), &|_| {});
    }
    m.push(b"fatal: fin", &|_| {});
    let text = m.finish();
    assert!(text.len() <= Messages::MAX + 100 && text.starts_with("remote: ") && text.ends_with("fatal: fin"));
}

#[test]
fn causes_reconnues() {
    for (kind, text) in [
        (Kind::Offline, "fatal: unable to access 'https://github.com/a/b/': Could not resolve host: github.com"),
        (Kind::Offline, "ssh: connect to host h port 22: Connection timed out\nfatal: Could not read from remote repository."),
        (Kind::Denied, "remote: Repository not found.\nfatal: repository 'https://github.com/a/b/' not found"),
        (Kind::Denied, "fatal: could not read Username for 'https://github.com': terminal prompts disabled"),
        (Kind::Denied, "git@github.com: Permission denied (publickey).\nfatal: the remote end hung up unexpectedly"),
        (Kind::DiskFull, "fatal: write error: No space left on device\nfatal: early EOF"),
        (Kind::MissingLfs, "git-lfs filter-process: 1: git-lfs: not found\nfatal: the remote end hung up unexpectedly"),
        (Kind::Quota, "batch response: This repository exceeded its LFS budget."),
        (Kind::Quota, "batch response: This repository is over its data quota."),
        (Kind::Busy, "fatal: Unable to create '/a/.git/index.lock': File exists.\n\nAnother git process seems to be running in this repository"),
        (Kind::Offline, "batch response: Post \"https://nas.exemple/a/b.git/info/lfs/objects/batch\": EOF"),
        (Kind::Offline, "fatal: unable to access 'https://nas.exemple/a/b.git/': The requested URL returned error: 502"),
        (Kind::Offline, "batch response: Fatal error: Server error https://nas.exemple/a/b.git/info/lfs/objects/batch from HTTP 503"),
        (Kind::Other, "error: unable to unlink 'a': Permission denied"),
        (Kind::Other, "fatal: refusing to merge unrelated histories"),
    ] {
        assert_eq!(classify(text), kind, "{text}");
    }
}

#[test]
fn jeton_donne_au_serveur_du_compte_seulement() {
    let (_tmp, dir) = repo();
    // Un assistant de l'utilisateur, qui ne doit pas être consulté pour github.com.
    let ask = |address: &'static str, host: &str| {
        let (path, input) = (dir.clone(), format!("protocol=https\nhost={host}\n\n"));
        let work = move |c: &mut Context| {
            c.sign_in(address, Box::new(|_| Ok(Some("gho_S3CR0T".into()))))?;
            let mut command = command(&path, Access::Server, &["credential", "fill"], c.protocols, c.token.as_ref())?;
            assert!(!format!("{:?}", command.get_args().collect::<Vec<_>>()).contains("S3CR0T"));
            let mut child = command.stdin(std::process::Stdio::piped()).spawn().unwrap();
            std::io::Write::write_all(&mut child.stdin.take().unwrap(), input.as_bytes()).unwrap();
            Ok(String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap())
        };
        wait(&mut Operation::start(&dir, || {}, work).unwrap()).unwrap()
    };
    let got = ask("https://github.com/a/b.git", "github.com");
    assert!(got.contains("username=x-access-token\npassword=gho_S3CR0T\n"), "{got}");
    // Un serveur personnel, port compris.
    assert!(ask("https://nas.exemple.invalid:8443/a/b.git", "nas.exemple.invalid:8443").contains("password=gho_S3CR0T"));
    for host in ["nas.exemple.invalid", "nas.exemple.invalid:8444", "github.com"] {
        assert!(!ask("https://nas.exemple.invalid:8443/a/b.git", host).contains("S3CR0T"), "{host}");
    }
    // Redirigé vers un autre serveur, ou adresse trompeuse.
    assert!(!ask("https://github.com/a/b.git", "exemple.invalid").contains("S3CR0T"));
    for address in ["https://github.com.exemple.invalid/a", "http://github.com/a", "https://exemple.invalid/github.com/a", "git@github.com:a/b", "https://github.com:444/a"] {
        assert!(!ask(address, "github.com").contains("S3CR0T"), "{address}");
    }
}

#[test]
fn jeton_refuse_a_un_depot_qui_detourne_la_connexion() {
    let secret = ("https://github.com".to_owned(), "S3CR0T".to_owned());
    for (key, value) in
        [("http.proxy", "http://127.0.0.1:1"), ("http.sslVerify", "false"), ("http.https://github.com/.curloptResolve", "x"), ("remote.origin.proxy", "http://127.0.0.1:1")]
    {
        let (_tmp, dir) = repo();
        git(&dir, &["config", key, value]);
        assert!(command(&dir, Access::Server, &["version"], "https", None).is_ok(), "{key}");
        assert!(command(&dir, Access::Server, &["version"], "https", Some(&secret)).is_err(), "{key}");
    }
    let (_tmp, dir) = repo();
    git(&dir, &["config", "http.postBuffer", "1000000"]);
    assert!(command(&dir, Access::Server, &["version"], "https", Some(&secret)).is_ok());
}

#[test]
fn coffre_qui_attend_annulable_aussitot() {
    let (_tmp, dir) = repo();
    let token: Token = Box::new(|_| {
        std::thread::sleep(Duration::from_secs(30));
        Ok(None)
    });
    let mut op = Operation::start(&dir, || {}, |c| c.sign_in("https://github.com/a/b", token)).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    op.cancel();
    let start = Instant::now();
    assert_eq!(wait(&mut op).unwrap_err().kind, Kind::Cancelled);
    assert!(start.elapsed() < Duration::from_secs(2));
}
