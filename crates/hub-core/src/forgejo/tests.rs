//! Contre un faux serveur sur cette machine, puis contre un vrai Forgejo (test ignoré).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::*;
use crate::vcs;

/// Coffre en mémoire ; `broken` : il refuse d'écrire.
#[derive(Clone, Default)]
struct Memory {
    secret: Arc<Mutex<Option<String>>>,
    broken: bool,
}

impl Vault for Memory {
    fn load(&self) -> std::result::Result<Option<String>, String> {
        Ok(self.secret.lock().unwrap().clone())
    }
    fn save(&self, secret: &str) -> std::result::Result<(), String> {
        if self.broken {
            return Err("coffre fermé".into());
        }
        *self.secret.lock().unwrap() = Some(secret.into());
        Ok(())
    }
    fn delete(&self) -> std::result::Result<(), String> {
        *self.secret.lock().unwrap() = None;
        Ok(())
    }
}

const VERSION: &str = r#"{"version":"15.0.15+gitea-1.22.0"}"#;
const USER: &str = r#"{"id":3,"login":"zoe","full_name":" ","avatar_url":"https://ailleurs.invalid/a"}"#;

type Request = (String, Option<String>);

struct Fake {
    hub: Forgejo,
    vault: Memory,
    origin: String,
    /// Première ligne et jeton de chaque requête.
    seen: Arc<Mutex<Vec<Request>>>,
    dir: tempfile::TempDir,
}

fn hub(agent: ureq::Agent, vault: &Memory, dir: &Path) -> Forgejo {
    Forgejo { agent, dir: dir.join("Git Medulla"), vault: Box::new(vault.clone()) }
}

/// Répond dans l'ordre donné, puis ferme.
fn fake(broken: bool, answers: &[(u16, &str)]) -> Fake {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", server.local_addr().unwrap());
    let answers: Vec<(u16, String)> = answers.iter().map(|(s, b)| (*s, b.to_string())).collect();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for (status, body) in answers {
            let (stream, _) = server.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let (mut line, mut auth, mut length) = (String::new(), None, 0);
            reader.read_line(&mut line).unwrap();
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                let Some((name, value)) = header.trim().split_once(": ") else { break };
                match name.to_lowercase().as_str() {
                    "authorization" => auth = Some(value.to_owned()),
                    "content-length" => length = value.parse().unwrap(),
                    _ => {}
                }
            }
            reader.read_exact(&mut vec![0; length]).unwrap();
            log.lock().unwrap().push((line, auth));
            let to = if status == 302 { "Location: http://127.0.0.1:1/vol\r\n" } else { "" };
            write!(reader.into_inner(), "HTTP/1.1 {status} X\r\n{to}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let vault = Memory { broken, ..Default::default() };
    // Sans mandataire : ces requêtes ne doivent pas quitter la machine.
    let agent = crate::github::settings(false).max_redirects(0).max_redirects_will_error(false).proxy(None).timeout_global(Some(Duration::from_secs(5))).build().into();
    Fake { hub: hub(agent, &vault, dir.path()), vault, origin, seen, dir }
}

/// Le jeton n'est dans aucun fichier du dossier.
fn nowhere(dir: &Path, secret: &str) {
    for e in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
        if e.is_dir() {
            nowhere(&e, secret);
        } else {
            let bytes = std::fs::read(&e).unwrap();
            assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()), "{}", e.display());
        }
    }
}

#[test]
fn adresse_du_serveur() {
    for (text, expected) in [
        (" https://nas.exemple:8443/zoe/jeu ", Some("https://nas.exemple:8443")),
        ("nas.exemple", Some("https://nas.exemple")),
        ("https://NAS.exemple/", Some("https://nas.exemple")),
        ("http://nas.exemple", None),
        ("https://zoe:secret@nas.exemple", None),
        ("", None),
    ] {
        assert_eq!(address(text).as_deref(), expected, "{text}");
    }
}

#[test]
fn connexion_jeton_pour_ce_serveur_puis_deconnexion() {
    let f = fake(false, &[(200, VERSION), (200, USER)]);
    let server = f.hub.connect(&f.origin, " S3CR0T\n").unwrap();
    assert_eq!((server.account.display_name(), f.hub.server()), ("zoe", Some(server.clone())));
    // L'adresse est vérifiée avant de lui confier le jeton.
    {
        let seen = f.seen.lock().unwrap();
        assert!(seen[0].1.is_none() && seen[1].1.as_deref() == Some("Bearer S3CR0T"));
    }
    assert_eq!(f.hub.token(&f.origin).unwrap().as_deref(), Some("S3CR0T"));
    for other in ["https://github.com", "http://127.0.0.1", ""] {
        assert_eq!(f.hub.token(other).unwrap(), None);
    }
    nowhere(f.dir.path(), "S3CR0T");
    f.hub.disconnect().unwrap();
    assert!(f.hub.server().is_none() && f.vault.secret.lock().unwrap().is_none() && f.hub.token(&f.origin).unwrap().is_none());
}

#[test]
fn serveur_ferme_aux_visiteurs() {
    let f = fake(false, &[(403, "{}"), (200, r#"{"status":"pass","checks":{"database:ping":[{"status":"pass"}]}}"#), (200, USER)]);
    f.hub.connect(&f.origin, "S3CR0T").unwrap();
    let seen = f.seen.lock().unwrap();
    assert!(seen[1].0.starts_with("GET /api/healthz ") && seen[..2].iter().all(|r| r.1.is_none()) && seen[2].1.is_some());
}

#[test]
fn echecs_de_connexion_sans_rien_garder() {
    let cases: [(&[(u16, &str)], Kind); 9] = [
        (&[(403, "{}"), (404, "")], Kind::Address),
        (&[(403, "{}"), (200, "{}")], Kind::Address),
        (&[(200, "<html>")], Kind::Address),
        (&[(200, "{}")], Kind::Address),
        (&[(302, "")], Kind::Address),
        (&[(200, VERSION), (302, "")], Kind::Address),
        (&[(200, VERSION), (401, r#"{"message":"S3CR0T"}"#)], Kind::SignedOut),
        (&[(200, VERSION), (403, "{}")], Kind::Scope),
        (&[(502, "")], Kind::Offline),
    ];
    for (answers, kind) in cases {
        let f = fake(false, answers);
        let e = f.hub.connect(&f.origin, "S3CR0T").unwrap_err();
        assert_eq!(e.kind, kind, "{answers:?} : {e:?}");
        assert!(!format!("{e:?}").contains("S3CR0T") && f.hub.server().is_none() && f.vault.secret.lock().unwrap().is_none());
    }
    // Serveur éteint, jeton illisible, coffre fermé.
    let f = fake(false, &[]);
    let closed = { TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap() };
    assert_eq!(f.hub.connect(&format!("http://{closed}"), "x").unwrap_err().kind, Kind::Offline);
    assert_eq!(f.hub.connect(&f.origin, "a b").unwrap_err().kind, Kind::SignedOut);
    let f = fake(true, &[(200, VERSION), (200, USER)]);
    assert_eq!(f.hub.connect(&f.origin, "x").unwrap_err().kind, Kind::Vault);
    assert!(f.hub.server().is_none());
}

#[test]
fn depots_page_par_page() {
    let item = |name: &str, date: &str| {
        format!(r#"{{"name":"{name}","owner":{{"login":"zoe"}},"private":true,"updated_at":"{date}","clone_url":"http://mal-regle:3000/zoe/{name}.git"}}"#)
    };
    let (one, two) = (format!("[{}]", item("vieux", "2026-01-01T00:00:00+01:00")), format!("[{}]", item("neuf", "2026-12-01T00:00:00+01:00")));
    let f = fake(false, &[(200, VERSION), (200, USER), (200, &one), (200, &two), (200, "[]"), (409, "{}")]);
    f.hub.connect(&f.origin, "x").unwrap();
    let (list, cut) = f.hub.repositories(&AtomicBool::new(false)).unwrap();
    assert_eq!((list.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), cut), (vec!["neuf", "vieux"], false));
    // Adresse du serveur connecté, même si le sien est mal réglé.
    assert_eq!(list[0].address, format!("{}/zoe/neuf.git", f.origin));
    assert_eq!(f.hub.create("neuf").unwrap_err().kind, Kind::Exists);
}

fn wait<T>(op: std::result::Result<vcs::Operation<T>, vcs::Failure>) -> std::result::Result<T, vcs::Failure> {
    let mut op = op?;
    loop {
        if let Some(done) = op.poll() {
            return done;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn files(dir: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, all: &mut std::collections::BTreeMap<PathBuf, Vec<u8>>) {
        for path in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
            let name = path.strip_prefix(root).unwrap().to_owned();
            if [".git", "Saved", "Intermediate", "DerivedDataCache"].iter().any(|i| name.starts_with(i)) {
            } else if path.is_dir() {
                walk(root, &path, all);
            } else {
                all.insert(name, std::fs::read(&path).unwrap());
            }
        }
    }
    let mut all = Default::default();
    walk(dir, dir, &mut all);
    all
}

/// Relaie vers Forgejo, et coupe tout une fois `left` octets passés vers le client.
fn relay(from: &str, to: String, left: Arc<AtomicI64>) {
    let entry = TcpListener::bind(from).unwrap();
    let copy = |mut from: TcpStream, mut to: TcpStream, left: Option<Arc<AtomicI64>>| {
        std::thread::spawn(move || {
            let mut buffer = [0; 16384];
            while let Ok(n @ 1..) = from.read(&mut buffer) {
                let enough = left.as_ref().is_none_or(|l| l.fetch_sub(n as i64, Ordering::Relaxed) >= n as i64);
                if !enough || to.write_all(&buffer[..n]).is_err() {
                    break;
                }
            }
            let _ = (from.shutdown(std::net::Shutdown::Both), to.shutdown(std::net::Shutdown::Both));
        });
    };
    std::thread::spawn(move || {
        for client in entry.incoming().flatten() {
            if left.load(Ordering::Relaxed) < 20_000 {
                continue;
            }
            let Ok(server) = TcpStream::connect(&to) else { continue };
            copy(client.try_clone().unwrap(), server.try_clone().unwrap(), None);
            copy(server, client, Some(left.clone()));
        }
    });
}

/// Cycle complet. À préparer à la main : `UEHUB_FORGEJO` = dossier avec `cert.pem` et les jetons, `UEHUB_PROJET` =
/// copie d'un projet, `GIT_SSL_CAINFO` = `cert.pem`. Forgejo écoute sur 38443 et s'annonce sur 38444.
#[test]
#[ignore = "demande un vrai Forgejo"]
fn vrai_forgejo() {
    let base = PathBuf::from(std::env::var_os("UEHUB_FORGEJO").unwrap());
    let project = PathBuf::from(std::env::var_os("UEHUB_PROJET").unwrap());
    let secret = |name: &str| std::fs::read_to_string(base.join(name)).unwrap().trim().to_owned();
    let left = Arc::new(AtomicI64::new(i64::MAX));
    relay("127.0.0.1:38444", "127.0.0.1:38443".into(), left.clone());
    let origin = "https://localhost:38444";
    let tmp = tempfile::tempdir().unwrap();

    // Certificat inconnu : le jeton ne part pas.
    let e = hub(agent(), &Memory::default(), tmp.path()).connect(origin, "x").unwrap_err();
    assert_eq!(e.kind, Kind::Certificate, "{e:?}");

    let pem = ureq::tls::Certificate::from_pem(&std::fs::read(base.join("cert.pem")).unwrap()).unwrap();
    let person = |name: &str| {
        let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::new_with_certs(std::slice::from_ref(&pem))).build();
        let agent = crate::github::settings(true).max_redirects(0).max_redirects_will_error(false).tls_config(tls).build().into();
        Arc::new(hub(agent, &Memory::default(), &tmp.path().join(name)))
    };
    let (zoe, leo) = (person("zoe"), person("leo"));
    assert_eq!(zoe.connect(origin, "0123456789012345678901234567890123456789").unwrap_err().kind, Kind::SignedOut);
    assert_eq!(zoe.connect(origin, &secret("tok-sansuser")).unwrap_err().kind, Kind::Scope);
    zoe.connect(origin, &secret("tok-reponly")).unwrap();
    assert_eq!(zoe.create("refuse").unwrap_err().kind, Kind::Scope);
    zoe.connect(origin, &secret("tok-complet")).unwrap();
    leo.connect(origin, &secret("tok-leo")).unwrap();
    let token = |f: &Arc<Forgejo>| crate::accounts::Accounts { github: None, forgejo: Some(f.clone()) }.token(true);

    // Créer, mettre sous Git, envoyer.
    let name = format!("essai-{}", std::process::id());
    let made = zoe.create(&name).unwrap();
    assert_eq!((made.address.as_str(), made.private), (format!("{origin}/zoe/{name}.git").as_str(), true));
    assert_eq!(zoe.create(&name).unwrap_err().kind, Kind::Exists);
    let place = |dir: &Path, who: &str| vcs::ReceivePlace {
        project: std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).find(|p| p.extension().is_some_and(|e| e == "uproject")).unwrap(),
        backups: tmp.path().join("secours"),
        signature: crate::config::Signature { name: who.into(), email: format!("{who}@example.invalid") },
        in_use: |_| false,
    };
    let here = place(&project, "zoe");
    let additions = vcs::inspect(&here, true).unwrap().additions;
    let order = vcs::Setup { team: true, address: Some(vcs::Address::parse(&made.address).unwrap()), additions, message: "Première version".into() };
    wait(vcs::setup(here.clone(), order, || {})).unwrap();
    let state = vcs::overview(&project).unwrap().unwrap();
    assert_eq!(state.origin.as_deref(), Some(origin));
    // Sans compte, le serveur refuse.
    assert!(wait(vcs::check(&project, Box::new(|_| Ok(None)), || {})).is_err());
    wait(vcs::send(here.clone(), vcs::Order { files: vec![], message: String::new() }, token(&zoe), || {})).unwrap();

    // Cloner ailleurs, après une coupure au milieu des gros fichiers.
    let address = vcs::Address::parse(&zoe.repositories(&AtomicBool::new(false)).unwrap().0.iter().find(|r| r.name == name).unwrap().address).unwrap();
    let (target, resume) = (tmp.path().join("Copie d'été"), vcs::Resume::default());
    let weight: i64 = files(&project).values().map(|b| b.len() as i64).sum();
    left.store(weight / 2, Ordering::Relaxed);
    let e = wait(vcs::clone(&address, &target, token(&zoe), &resume, || {})).unwrap_err();
    println!("coupure : {e:?}");
    assert!(e.kind == vcs::Kind::Offline && resume.is_some() && !target.exists(), "{e:?}");
    left.store(i64::MAX, Ordering::Relaxed);
    wait(vcs::clone(&address, &target, token(&zoe), &resume, || {})).unwrap();
    println!("reprise : {} Ko reçus pour {} Ko", (i64::MAX - left.load(Ordering::Relaxed)) / 1000, weight / 1000);
    assert_eq!(files(&target), files(&project));

    // Personne d'autre n'y a accès, puis Léo est invité.
    let other = tmp.path().join("Léo");
    assert_eq!(wait(vcs::clone(&address, &other, token(&leo), &Default::default(), || {})).unwrap_err().kind, vcs::Kind::Denied);
    let invite = zoe.agent.put(format!("{origin}/api/v1/repos/zoe/{name}/collaborators/leo")).header("Authorization", format!("Bearer {}", secret("tok-complet")));
    assert_eq!(invite.header("Content-Type", "application/json").send(r#"{"permission":"write"}"#).unwrap().status().as_u16(), 204);
    wait(vcs::clone(&address, &other, token(&leo), &Default::default(), || {})).unwrap();

    // Réserver.
    let asset = files(&project).into_keys().find(|f| f.extension().is_some_and(|e| e == "uasset" || e == "umap")).unwrap();
    let mine = wait(vcs::reserve(&project, vec![asset.clone()], token(&zoe), || {}));
    println!("réserver : {mine:?}");
    let seen = wait(vcs::reservations(&other, token(&leo), || {}));
    println!("vu par Léo : {seen:?}");
    println!("Léo réserve : {:?}", wait(vcs::reserve(&other, vec![asset], token(&leo), || {})));
    let id = mine.unwrap().list[0].id.clone();
    println!("Léo libère : {:?}", wait(vcs::release(&other, vec![id.clone()], false, token(&leo), || {})));
    println!("Zoé libère : {:?}", wait(vcs::release(&project, vec![id], false, token(&zoe), || {})));
    for name in ["tok-complet", "tok-leo"] {
        nowhere(tmp.path(), &secret(name));
        nowhere(&project, &secret(name));
    }
}
