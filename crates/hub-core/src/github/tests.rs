//! Contre un faux GitHub, sur cette machine.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use super::*;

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

/// Une requête reçue : première ligne, jeton éventuel, corps.
struct Request {
    line: String,
    auth: Option<String>,
    body: String,
}

struct Fake {
    hub: Github,
    vault: Memory,
    seen: Arc<Mutex<Vec<Request>>>,
    _dir: tempfile::TempDir,
}

const CODE: &str = r#"{"device_code":"APPAREIL","user_code":"ABCD-1234","verification_uri":"https://mechant.example","expires_in":900,"interval":0}"#;
const PENDING: &str = r#"{"error":"authorization_pending"}"#;
const TOKEN: &str = r#"{"access_token":"gho_SECRET1","refresh_token":"ghr_SECRET2","expires_in":28800,"token_type":"bearer","scope":"repo"}"#;
const RENEWED: &str = r#"{"access_token":"gho_SECRET3","refresh_token":"ghr_SECRET4","expires_in":28800}"#;
const IMAGE: &str = "image";

fn user() -> String {
    r#"{"id":7,"login":"forêt","name":"Été","avatar_url":"AVATARS/u/7?v=4"}"#.into()
}

/// Répond dans l'ordre donné, puis ferme.
fn fake(broken: bool, answers: impl IntoIterator<Item = (u16, String)>) -> Fake {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    let mut answers: VecDeque<_> = answers.into_iter().map(|(s, b)| (s, b.replace("AVATARS", &format!("{base}/avatars")))).collect();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        while let Some((status, body)) = answers.pop_front() {
            serve(server.accept().unwrap().0, &log, |_| (status, body));
        }
    });
    hub(base, broken, seen)
}

/// Répond selon l'adresse demandée, dans n'importe quel ordre ; 404 si elle est inconnue.
fn routed(answers: Vec<(&'static str, u16, String)>) -> Fake {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    let (seen, site) = (Arc::new(Mutex::new(Vec::new())), base.clone());
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            serve(stream.unwrap(), &log, |line| {
                let path = line.split(' ').nth(1).unwrap();
                answers.iter().find(|a| a.0 == path).map_or((404, "{}".into()), |a| (a.1, a.2.replace("SITE", &site)))
            });
        }
    });
    hub(base, false, seen)
}

fn serve(stream: std::net::TcpStream, log: &Mutex<Vec<Request>>, answer: impl FnOnce(&str) -> (u16, String)) {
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
    let mut content = vec![0; length];
    reader.read_exact(&mut content).unwrap();
    let (status, body) = answer(&line);
    log.lock().unwrap().push(Request { line, auth, body: String::from_utf8(content).unwrap() });
    let mut stream = reader.into_inner();
    write!(stream, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
}

fn hub(base: String, broken: bool, seen: Arc<Mutex<Vec<Request>>>) -> Fake {
    let dir = tempfile::tempdir().unwrap();
    let vault = Memory { broken, ..Memory::default() };
    // Sans mandataire : ces requêtes ne doivent pas quitter la machine.
    let agent = ureq::Agent::config_builder().http_status_as_error(false).proxy(None).timeout_global(Some(Duration::from_secs(5))).build().into();
    let hub = Github {
        agent,
        site: base.clone(),
        api: base.clone(),
        avatars: format!("{base}/avatars/"),
        client_id: "public".into(),
        dir: dir.path().join("Git Medulla"),
        vault: Box::new(vault.clone()),
    };
    Fake { hub, vault, seen, _dir: dir }
}

fn ok(bodies: &[&str]) -> Vec<(u16, String)> {
    bodies.iter().map(|b| (200, b.to_string())).collect()
}

fn connect(fake: &Fake) -> Result<Account> {
    fake.hub.connect(&AtomicBool::new(false), |_| {})
}

/// Range un jeton qui finit dans `seconds`.
fn signed_in(fake: &Fake, seconds: u64) {
    *fake.vault.secret.lock().unwrap() = Some(format!(r#"{{"client":"public","access":"gho_VIEUX","refresh":"ghr_VIEUX","expires":{}}}"#, now() + seconds));
}

#[test]
fn connexion_profil_avatar_puis_deconnexion() {
    let f = fake(false, ok(&[CODE, PENDING, r#"{"error":"slow_down","interval":0}"#, TOKEN, &user(), IMAGE]));
    let mut code = None;
    let account = f.hub.connect(&AtomicBool::new(false), |c| code = Some(c)).unwrap();
    assert_eq!(code.unwrap().text, "ABCD-1234");
    assert_eq!(account, Account { id: 7, login: "forêt".into(), name: Some("Été".into()) });
    assert_eq!(f.hub.account(), Some(account));
    assert_eq!(std::fs::read(f.hub.avatar_file()).unwrap(), IMAGE.as_bytes());
    assert_eq!(f.hub.token().unwrap(), "gho_SECRET1");

    let seen = f.seen.lock().unwrap();
    assert!(seen[0].body.contains("client_id=public") && seen[0].body.contains("repo"));
    assert!(seen[1].body.contains("device_code=APPAREIL"));
    assert_eq!(seen[4].auth.as_deref(), Some("Bearer gho_SECRET1"));
    assert!(seen[5].line.starts_with("GET /avatars/u/7?v=4&s=256 "));
    assert_eq!(seen[5].auth, None, "l'image se demande sans le jeton");
    // Aucun jeton dans les fichiers.
    for file in std::fs::read_dir(&f.hub.dir).unwrap() {
        assert!(!String::from_utf8_lossy(&std::fs::read(file.unwrap().path()).unwrap()).contains("SECRET"));
    }

    f.hub.disconnect().unwrap();
    assert!(f.hub.account().is_none() && !f.hub.avatar_file().exists() && f.vault.secret.lock().unwrap().is_none());
    assert_eq!(f.hub.token().unwrap_err().kind, Kind::SignedOut);
    f.hub.disconnect().unwrap();
}

#[test]
fn echecs_de_la_connexion() {
    let expired = CODE.replace("900", "0");
    let refused = r#"{"error":"access_denied"}"#;
    for (answers, kind) in [
        (ok(&[CODE, PENDING, refused]), Kind::Refused),
        (ok(&[CODE, r#"{"error":"expired_token"}"#]), Kind::CodeExpired),
        (ok(&[&expired]), Kind::CodeExpired),
        (ok(&[r#"{"error":"device_flow_disabled"}"#]), Kind::Other),
        (vec![(400, r#"{"error":"device_flow_disabled"}"#.into())], Kind::Other),
        (vec![(503, String::new())], Kind::Offline),
        (ok(&["<html>"]), Kind::Other),
    ] {
        let f = fake(false, answers);
        let e = connect(&f).unwrap_err();
        assert_eq!(e.kind, kind, "{e:?}");
        assert!(f.hub.account().is_none() && f.vault.secret.lock().unwrap().is_none());
    }
}

#[test]
fn hors_ligne_et_sans_identifiant() {
    let mut f = fake(false, []);
    f.hub.site = "http://127.0.0.1:1".into();
    assert_eq!(connect(&f).unwrap_err().kind, Kind::Offline);
    f.hub.client_id.clear();
    assert_eq!(connect(&f).unwrap_err().kind, Kind::NotConfigured);
}

#[test]
fn annuler_pendant_l_attente() {
    let f = fake(false, ok(&[&CODE.replace(r#""interval":0"#, r#""interval":60"#)]));
    let cancel = AtomicBool::new(false);
    let start = Instant::now();
    let e = f.hub.connect(&cancel, |_| cancel.store(true, Ordering::Relaxed)).unwrap_err();
    assert_eq!(e.kind, Kind::Cancelled);
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn coffre_indisponible_rien_n_est_garde() {
    let f = fake(true, ok(&[CODE, TOKEN, &user(), IMAGE]));
    let e = connect(&f).unwrap_err();
    assert_eq!(e.kind, Kind::Vault);
    assert!(!format!("{e:?}").contains("SECRET"));
    assert!(f.hub.account().is_none() && !f.hub.avatar_file().exists());
}

#[test]
fn renouvellement_refuse_avant_de_perdre_la_session() {
    let f = fake(true, []);
    signed_in(&f, 0);
    assert_eq!(f.hub.token().unwrap_err().kind, Kind::Vault);
    assert!(f.seen.lock().unwrap().is_empty(), "GitHub aurait annulé l'ancien jeton");
}

#[test]
fn jamais_le_nom_d_un_compte_avec_le_jeton_d_un_autre() {
    let other = user().replace("7", "8");
    let f = fake(false, ok(&[CODE, TOKEN, &user(), IMAGE, CODE, RENEWED, &other, IMAGE]));
    connect(&f).unwrap();
    // L'enregistrement du second profil échoue : un dossier est à la place de l'image.
    let blocked = f.hub.avatar_file();
    let cancel = AtomicBool::new(false);
    std::fs::remove_file(&blocked).unwrap();
    std::fs::create_dir_all(blocked.join("plein")).unwrap();
    f.hub.connect(&cancel, |_| {}).unwrap_err();
    // Le premier compte entier, ou aucun.
    let secret = f.vault.secret.lock().unwrap().clone();
    match f.hub.account() {
        Some(a) => assert!(a.id == 7 && secret.unwrap().contains("SECRET1")),
        None => assert!(secret.is_none()),
    }
}

#[test]
fn coupure_apres_l_accord() {
    let mut answers = ok(&[CODE, TOKEN]);
    answers.push((503, String::new()));
    answers.extend(ok(&[&user(), IMAGE]));
    assert_eq!(connect(&fake(false, answers)).unwrap().id, 7);
}

#[test]
fn annuler_pendant_qu_un_autre_hub_attend_le_coffre() {
    let f = fake(false, ok(&[CODE, TOKEN, &user(), IMAGE]));
    let held = f.hub.lock(&AtomicBool::new(false)).unwrap();
    let cancel = AtomicBool::new(false);
    std::thread::scope(|s| {
        let t = s.spawn(|| f.hub.connect(&cancel, |_| {}));
        while f.seen.lock().unwrap().len() < 4 {
            std::thread::sleep(Duration::from_millis(5));
        }
        cancel.store(true, Ordering::Relaxed);
        assert_eq!(t.join().unwrap().unwrap_err().kind, Kind::Cancelled);
    });
    drop(held);
    assert!(f.hub.account().is_none() && f.vault.secret.lock().unwrap().is_none());
}

#[test]
fn image_d_un_autre_serveur_ignoree() {
    let f = fake(false, ok(&[CODE, TOKEN, &user().replace("AVATARS", "http://127.0.0.1:1"), IMAGE]));
    connect(&f).unwrap();
    assert!(!f.hub.avatar_file().exists());
    assert_eq!(f.seen.lock().unwrap().len(), 3);
}

#[test]
fn jeton_renouvele_une_seule_fois() {
    let f = fake(false, ok(&[RENEWED]));
    signed_in(&f, 60);
    // Ensemble : le second attend, puis relit le jeton du premier.
    std::thread::scope(|s| {
        for t in [s.spawn(|| f.hub.token()), s.spawn(|| f.hub.token())] {
            assert_eq!(t.join().unwrap().unwrap(), "gho_SECRET3");
        }
    });
    let seen = f.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].body.contains("refresh_token=ghr_VIEUX"));
    assert!(f.vault.secret.lock().unwrap().as_ref().unwrap().contains("ghr_SECRET4"));
}

#[test]
fn session_a_refaire() {
    let f = fake(false, ok(&[r#"{"error":"bad_refresh_token"}"#]));
    signed_in(&f, 0);
    assert_eq!(f.hub.token().unwrap_err().kind, Kind::SignedOut);
    // Accès retiré chez GitHub.
    let f = fake(false, [(401, "{}".into())]);
    signed_in(&f, 10_000);
    assert_eq!(f.hub.refresh().unwrap_err().kind, Kind::SignedOut);
}

#[test]
fn profil_relu_sans_faire_revenir_un_compte_efface() {
    let changed = user().replace("Été", "Hiver");
    let f = fake(false, ok(&[CODE, TOKEN, &user(), IMAGE, &changed, "neuve", &changed, "neuve"]));
    connect(&f).unwrap();
    f.hub.refresh().unwrap();
    assert_eq!(f.hub.account().unwrap().name.as_deref(), Some("Hiver"));
    assert_eq!(std::fs::read(f.hub.avatar_file()).unwrap(), b"neuve");
    // Effacé pendant la relecture.
    std::fs::remove_file(f.hub.profile_file()).unwrap();
    f.hub.refresh().unwrap();
    assert!(f.hub.account().is_none());
}

#[test]
fn liste_des_depots_sur_plusieurs_pages() {
    let item = |n: usize| format!(r#"{{"name":"d{n}","owner":{{"login":"forêt"}},"private":true,"pushed_at":"2024-02-29T01:02:03Z","clone_url":"https://github.com/f/d{n}.git"}}"#);
    let page = |n: std::ops::Range<usize>| format!("[{}]", n.map(item).collect::<Vec<_>>().join(","));
    let f = fake(false, ok(&[CODE, TOKEN, &user(), IMAGE, &page(0..100), &page(100..103)]));
    connect(&f).unwrap();
    let (list, cut) = f.hub.repositories(&AtomicBool::new(false)).unwrap();
    assert_eq!((list.len(), cut), (103, false));
    assert_eq!((list[102].name.as_str(), list[102].owner.as_str(), list[102].private), ("d102", "forêt", true));
    assert_eq!(list[0].updated, Some(UNIX_EPOCH + Duration::from_secs(1_709_168_523)));
    let seen = f.seen.lock().unwrap();
    assert!(seen[5].line.contains("page=2") && seen[5].auth.as_deref() == Some("Bearer gho_SECRET1"));
}

#[test]
fn dates_de_github() {
    for (text, secs) in [("1970-01-01T00:00:00Z", Some(0)), ("2000-03-01T00:00:00Z", Some(951_868_800)), ("2026-13-01T00:00:00Z", None), ("hier", None)] {
        assert_eq!(date(text), secs.map(|s| UNIX_EPOCH + Duration::from_secs(s)), "{text}");
    }
}

#[test]
fn jeton_long_renouvele_avant_l_heure() {
    let short = TOKEN.replace("28800", "7200");
    let f = fake(false, ok(&[CODE, &short, &user(), IMAGE, RENEWED]));
    connect(&f).unwrap();
    assert_eq!(f.hub.token().unwrap(), "gho_SECRET1");
    assert_eq!(f.hub.long_token().unwrap(), "gho_SECRET3");
    assert_eq!(f.hub.long_token().unwrap(), "gho_SECRET3");
}

#[test]
fn jeton_d_une_ancienne_app_refuse() {
    let f = fake(false, []);
    *f.vault.secret.lock().unwrap() = Some(r#"{"access":"gho_VIEUX","refresh":null,"expires":null}"#.into());
    assert_eq!(f.hub.token().unwrap_err().kind, Kind::SignedOut);
}

#[test]
fn depot_cree_ou_nom_deja_pris() {
    let made = r#"{"name":"Foret","owner":{"login":"forêt"},"private":true,"clone_url":"https://github.com/f/Foret.git"}"#;
    let f = fake(false, [(201, made.to_owned()), (422, r#"{"message":"Repository creation failed."}"#.to_owned())]);
    signed_in(&f, 9999);
    assert_eq!(f.hub.create("Foret").unwrap().address, "https://github.com/f/Foret.git");
    assert_eq!(f.hub.create("Foret").unwrap_err().kind, Kind::Exists);
    let seen = f.seen.lock().unwrap();
    assert!(seen[0].line.starts_with("POST /user/repos ") && seen[0].body.contains(r#""private":true"#));
}

#[test]
fn nom_de_depot_accepte_partout() {
    for (project, expected) in [("Forêt d'hiver", "Foret-d-hiver"), ("Cœur_2.0", "Coeur_2.0"), (" -- ", ""), ("ゲーム Jeu", "Jeu"), ("a & b", "a-b"), ("fin.", "fin")] {
        assert_eq!(repository_name(project), expected, "{project}");
    }
    assert!(["Foret-d-hiver", "a", "Jeu_2.0"].iter().all(|n| is_repository_name(n)));
    assert!(!["", "a b", "é", ".a", "-a", "a..b", "a.git", "a/b"].iter().any(|n| is_repository_name(n)));
}

#[test]
fn date_avec_un_decalage() {
    assert_eq!(date("2026-12-25T14:07:31+01:00"), date("2026-12-25T13:07:31Z"));
    assert_eq!(date("2026-12-24T22:00:00-03:30"), date("2026-12-25T01:30:00Z"));
    assert!(["2026-12-25T14:07:31", "2026-12-25T14:07:31é01:00", "2026-12-25T"].iter().all(|t| date(t).is_none()));
}

#[test]
fn images_des_auteurs() {
    let author = r#"[{"sha":"a1","author":{"id":7}}]"#;
    let f = fake(false, [(200, IMAGE.into()), (200, author.into()), (404, r#"{"message":"Not Found"}"#.into()), (200, IMAGE.into()), (404, String::new())]);
    let project = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| assert!(std::process::Command::new("git").current_dir(project.path()).args(args).status().unwrap().success());
    git(&["init", "-q"]);
    git(&["remote", "add", "origin", "https://github.com/zoe/Jeu.git"]);
    let want = |list: &[(&str, &str)]| f.hub.faces(project.path(), &list.iter().map(|(e, v)| ((*e).into(), (*v).into())).collect::<Vec<_>>());
    assert_eq!(want(&[("a@example.invalid", "a1")]).unwrap_err().kind, Kind::SignedOut, "sans compte, aucune demande");

    signed_in(&f, 9000);
    f.hub.keep(&Account { id: 1, login: "moi".into(), name: None }, None).unwrap();
    // L'adresse anonyme dit le compte : une seule demande, et sans le jeton.
    let private = "9+max@users.noreply.github.com";
    assert!(is_private(private) && !is_private("max@users.noreply.github.com"));
    let found = want(&[(private, "")]).unwrap();
    assert_eq!(std::fs::read(found[0].1.as_ref().unwrap()).unwrap(), IMAGE.as_bytes());

    let found = want(&[("zoe@example.invalid", "a1"), ("inconnu@example.invalid", "b2")]).unwrap();
    assert!(found[0].1.is_some() && found[1].1.is_none());
    // Déjà connue : plus aucune demande, même hors ligne.
    assert_eq!(want(&[("zoe@example.invalid", "a1")]).unwrap()[0].1, found[0].1);

    // Compte supprimé : les autres gardent leur image.
    let found = want(&[("3+parti@users.noreply.github.com", ""), (private, "")]).unwrap();
    assert!(found[0].1.is_none() && found[1].1.is_some());
    // Plus de réponse : à redemander plus tard.
    assert!(want(&[("4+x@users.noreply.github.com", "")]).is_err());

    let seen = f.seen.lock().unwrap();
    let lines: Vec<&str> = seen.iter().map(|r| r.line.split(' ').nth(1).unwrap()).collect();
    assert_eq!(
        lines,
        ["/avatars/u/9?v=4&s=256", "/repos/zoe/Jeu/commits?sha=a1&per_page=1", "/repos/zoe/Jeu/commits?sha=b2&per_page=1", "/avatars/u/7?v=4&s=256", "/avatars/u/3?v=4&s=256"]
    );
    assert!(seen[0].auth.is_none() && seen[1].auth.is_some() && seen[3].auth.is_none());
    assert!(seen.iter().all(|r| !r.line.contains("example.invalid")), "aucune adresse ne part");
    drop(seen);
    f.hub.disconnect().unwrap();
    assert!(!f.hub.faces_dir().exists());
}

#[test]
fn projets_en_ligne_et_leur_image() {
    use sha2::{Digest, Sha256};
    let sha = |c: &str| c.repeat(40);
    let repository = |owner: &str, name: &str, day: u32| {
        format!(r#"{{"name":"{name}","owner":{{"login":"{owner}"}},"private":true,"pushed_at":"2026-12-{day:02}T10:00:00Z","clone_url":"https://github.com/{owner}/{name}.git"}}"#)
    };
    let list = [("zoe", "Jeu"), ("moi", "Ici"), ("moi", "Outil"), ("moi", "Vide"), ("moi", "Simple")].iter().enumerate().map(|(n, (o, r))| repository(o, r, 20 - n as u32));
    let tree = |files: &[(&str, &str, u32)]| {
        let files: Vec<_> = files.iter().map(|(path, c, size)| format!(r#"{{"path":"{path}","type":"blob","sha":"{}","size":{size}}}"#, sha(c))).collect();
        format!(r#"{{"tree":[{}],"truncated":false}}"#, files.join(","))
    };
    let oid: String = Sha256::digest(IMAGE).iter().map(|b| format!("{b:02x}")).collect();
    let blob = |repository: &str, c: &str| -> &'static str { format!("/repos/{repository}/git/blobs/{}", sha(c)).leak() };
    let f = routed(vec![
        ("/user/repos?sort=pushed&per_page=100&page=1", 200, format!("[{}]", list.collect::<Vec<_>>().join(","))),
        ("/repos/zoe/Jeu/git/trees/HEAD?recursive=1", 200, tree(&[("Forêt.uproject", "1", 300), ("Content/Splash/EdSplash.bmp", "a", 130), ("Content/A.uasset", "2", 130)])),
        ("/repos/moi/Ici/git/trees/HEAD?recursive=1", 200, tree(&[("Ici.uproject", "1", 300)])),
        ("/repos/moi/Outil/git/trees/HEAD?recursive=1", 200, tree(&[("Cargo.toml", "1", 300)])),
        ("/repos/moi/Vide/git/trees/HEAD?recursive=1", 409, r#"{"message":"Git Repository is empty."}"#.into()),
        ("/repos/moi/Simple/git/trees/HEAD?recursive=1", 200, tree(&[("Simple.uproject", "1", 300), ("Simple.png", "b", 5)])),
        (blob("zoe/Jeu", "a"), 200, format!("version https://git-lfs.github.com/spec/v1\noid sha256:{oid}\nsize {}\n", IMAGE.len())),
        ("/zoe/Jeu.git/info/lfs/objects/batch", 200, r#"{"objects":[{"actions":{"download":{"href":"SITE/ailleurs/image","header":{"X-Test":"1"}}}}]}"#.into()),
        ("/ailleurs/image", 200, IMAGE.into()),
        (blob("moi/Simple", "b"), 200, IMAGE.into()),
    ]);
    let here = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| assert!(std::process::Command::new("git").current_dir(here.path()).args(args).status().unwrap().success());
    git(&["init", "-q"]);
    git(&["remote", "add", "origin", "https://github.com/Moi/ici"]);
    let online = || f.hub.online(&[here.path().to_path_buf()], &AtomicBool::new(false));
    assert_eq!(online().unwrap_err().kind, Kind::SignedOut);
    assert!(f.seen.lock().unwrap().is_empty(), "sans compte, aucune demande");

    signed_in(&f, 9000);
    f.hub.keep(&Account { id: 1, login: "moi".into(), name: None }, None).unwrap();
    let found = online().unwrap();
    use crate::projects::Kind::{Plain, Unreal};
    assert_eq!(
        found.iter().map(|p| (p.kind, p.name.as_str(), p.repository.name.as_str(), p.size)).collect::<Vec<_>>(),
        [(Unreal, "Forêt", "Jeu", None), (Plain, "Outil", "Outil", Some(300)), (Unreal, "Simple", "Simple", Some(305))]
    );
    assert_eq!(f.hub.picture(&found[1]), Ok(None), "sans moteur, sans image");
    for project in [&found[0], &found[2]] {
        let file = f.hub.picture(project).unwrap().unwrap();
        assert_eq!(std::fs::read(file).unwrap(), IMAGE.as_bytes());
    }
    let count = |part: &str| f.seen.lock().unwrap().iter().filter(|r| r.line.contains(part)).count();
    assert_eq!((count("/trees/"), count("/blobs/"), count("/ailleurs/")), (5, 2, 1));
    assert!(f.seen.lock().unwrap().iter().all(|r| r.auth.is_none() == r.line.contains("/ailleurs/")), "le jeton ne va qu'à GitHub");

    // Rien n'a changé : ni les fichiers ni les images ne sont redemandés, et une image orpheline est retirée.
    let orphan = f.hub.online_dir().join("images").join("vieille");
    std::fs::write(&orphan, "x").unwrap();
    assert_eq!(online().unwrap(), found);
    assert!(f.hub.picture(&found[0]).unwrap().is_some() && !orphan.exists());
    assert_eq!((count("/trees/"), count("/blobs/")), (5, 2));

    f.hub.disconnect().unwrap();
    assert!(!f.hub.online_dir().exists());
}

#[test]
fn projets_en_ligne_gardes_malgre_un_refus() {
    let sha = "c".repeat(40);
    let list =
        |day: u32| format!(r#"[{{"name":"Jeu","owner":{{"login":"zoe"}},"private":true,"pushed_at":"2026-12-{day:02}T10:00:00Z","clone_url":"https://github.com/zoe/Jeu.git"}}]"#);
    let tree = format!(r#"{{"tree":[{{"path":"Jeu.uproject","type":"blob","sha":"{sha}","size":3}},{{"path":"Jeu.png","type":"blob","sha":"{sha}","size":3}}]}}"#);
    let f = fake(
        false,
        [
            (200, list(1)),
            (403, r#"{"message":"Resource protected by organization SAML enforcement."}"#.into()),
            (200, list(1)),
            (200, tree),
            (404, "{}".into()),
            // Un nouvel envoi, et GitHub limite les demandes.
            (200, list(2)),
            (403, r#"{"message":"You have exceeded a secondary rate limit."}"#.into()),
            // Puis un autre refus.
            (200, list(2)),
            (404, "{}".into()),
        ],
    );
    signed_in(&f, 9000);
    f.hub.keep(&Account { id: 1, login: "moi".into(), name: None }, None).unwrap();
    let online = || f.hub.online(&[], &AtomicBool::new(false));
    assert!(online().unwrap().is_empty());
    let found = online().unwrap();
    assert_eq!(found.len(), 1, "un refus n'est pas retenu");
    assert_eq!(f.hub.picture(&found[0]), Ok(None));
    assert_eq!(f.hub.picture(&found[0]), Ok(None), "sans rien redemander");
    assert_eq!(online().unwrap_err().kind, Kind::Offline);
    assert_eq!(online().unwrap().len(), 1, "l'ancienne lecture sert encore");
    assert_eq!(f.seen.lock().unwrap().len(), 9);
}
