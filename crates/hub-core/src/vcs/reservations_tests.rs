//! Un dossier sert de dépôt, et un petit serveur HTTP garde les réservations de deux comptes. Demande `git` et `git-lfs`.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::super::operation::tests::{git, wait};
use super::super::receive::tests::{Trio, read as text, send, trio, write};
use super::*;

const HERO: &str = "Content/Héros.uasset";
const OLD: &str = "Content/Vieux.uasset";

#[derive(Default)]
struct State {
    locks: Vec<Value>,
    next: u32,
    /// Réponse de toutes les demandes, à la place de la vraie.
    broken: Option<(u16, &'static str)>,
    /// Compte qui réserve juste avant la prochaine demande de réservation.
    faster: Option<&'static str>,
}

/// L'adresse contient le nom du compte.
struct Server {
    address: String,
    state: Arc<Mutex<State>>,
}

impl Server {
    fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(State::default()));
        let shared = state.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = answer(stream, &shared);
            }
        });
        Server { address, state }
    }

    fn connect(&self, dir: &Path, who: &str) {
        git(dir, &["config", "lfs.url", &format!("{}/{who}", self.address)]);
    }

    fn broken(&self, how: Option<(u16, &'static str)>) {
        self.state.lock().unwrap().broken = how;
    }
}

fn answer(stream: std::net::TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    let mut input = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    input.read_line(&mut first)?;
    let mut length = 0;
    loop {
        let mut line = String::new();
        input.read_line(&mut line)?;
        if line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    input.read_exact(&mut body)?;
    let mut s = state.lock().unwrap();
    let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
    let (code, reply) = match s.broken {
        Some((code, text)) => (code, text.to_owned()),
        None => {
            let (code, value) = reply(&mut s, &path, &serde_json::from_slice(&body).unwrap_or_default());
            (code, value.to_string())
        }
    };
    let mut out = stream;
    write!(out, "HTTP/1.1 {code} x\r\nContent-Type: application/vnd.git-lfs+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len())
}

fn reply(s: &mut State, path: &str, body: &Value) -> (u16, Value) {
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let who = parts[0];
    let owned = |l: &Value| l["owner"]["name"] == who;
    let add = |s: &mut State, who: &str| {
        s.next += 1;
        let lock = json!({ "id": format!("n{}", s.next), "path": body["path"], "locked_at": "2026-12-25T10:00:00Z", "owner": { "name": who } });
        s.locks.push(lock.clone());
        lock
    };
    match parts[1..] {
        ["locks", "verify"] => {
            let (ours, theirs): (Vec<Value>, Vec<Value>) = s.locks.iter().cloned().partition(owned);
            (200, json!({ "ours": ours, "theirs": theirs }))
        }
        ["locks", id, "unlock"] => match s.locks.iter().position(|l| l["id"] == id) {
            None => (404, json!({ "message": "lock not found" })),
            Some(i) if !owned(&s.locks[i]) && body["force"] != true => (403, json!({ "message": "not yours" })),
            Some(i) => (200, json!({ "lock": s.locks.remove(i) })),
        },
        ["locks"] => {
            if let Some(other) = s.faster.take() {
                add(s, other);
            }
            match s.locks.iter().find(|l| l["path"] == body["path"]) {
                Some(l) => (409, json!({ "lock": l, "message": "already created lock" })),
                None => (201, json!({ "lock": add(s, who) })),
            }
        }
        _ => (404, json!({ "message": path })),
    }
}

/// Projet en mode équipe, chez Zoé (`mine`) et Sacha (`other`).
fn team() -> (Trio, Server) {
    let t = trio();
    write(&t.mine, ".gitattributes", "*.uasset filter=lfs diff=lfs merge=lfs -text lockable\n");
    send(&t.mine, "équipe");
    git(&t.other, &["pull", "-q", "origin", "main"]);
    let server = Server::start();
    server.connect(&t.mine, "zoe");
    server.connect(&t.other, "sacha");
    (t, server)
}

fn run(dir: &Path, work: impl FnOnce(&mut Context, &Path, Token) -> Result<Reservations, Failure> + Send + 'static) -> Result<Reservations, Failure> {
    let path = dir.to_owned();
    wait(&mut Operation::start(
        dir,
        || {},
        move |c| {
            c.protocols = "file";
            work(c, &path, Box::new(|_| panic!("jeton demandé hors HTTPS")))
        },
    )?)
}

fn see(dir: &Path) -> Result<Reservations, Failure> {
    run(dir, list)
}

fn lock(dir: &Path, files: &[&str]) -> Result<Reservations, Failure> {
    let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
    run(dir, move |c, dir, token| take(c, dir, &files, token))
}

fn unlock(dir: &Path, ids: &[String], force: bool) -> Result<Reservations, Failure> {
    let ids = ids.to_vec();
    run(dir, move |c, dir, token| free(c, dir, &ids, force, token))
}

fn ids(r: &Reservations) -> Vec<String> {
    r.list.iter().map(|r| r.id.clone()).collect()
}

fn writable(dir: &Path, name: &str) -> bool {
    !is_read_only(&dir.join(name).metadata().unwrap())
}

#[test]
fn deux_comptes_ne_reservent_pas_le_meme_fichier() {
    let (t, _server) = team();
    let empty = see(&t.mine).unwrap();
    assert_eq!((empty.list.len(), empty.offline), (0, None));
    assert_eq!(empty.assets, [PathBuf::from(HERO), OLD.into()]);
    assert!(!writable(&t.mine, HERO) && writable(&t.mine, "notes.txt"));
    assert_eq!(git(&t.mine, &["status", "--porcelain"]), "", "la lecture seule n'est pas un changement");

    let r = lock(&t.mine, &[HERO]).unwrap();
    assert_eq!((r.list[0].path.as_path(), r.list[0].owner.as_str(), r.list[0].mine), (Path::new(HERO), "zoe", true));
    assert!(r.list[0].since.is_some() && writable(&t.mine, HERO) && !writable(&t.mine, OLD));
    // Déjà à moi : rien à refaire.
    assert_eq!(lock(&t.mine, &[HERO]).unwrap().list.len(), 1);

    let e = lock(&t.other, &[OLD, HERO]).unwrap_err();
    assert!(e.kind == Kind::Taken && e.error.message.contains("zoe"), "{e:?}");
    let seen = see(&t.other).unwrap();
    assert!(seen.list.len() == 1 && !seen.list[0].mine, "refus : rien n'a été réservé en chemin");
    assert!(!writable(&t.other, HERO));

    // Celle d'un autre : seulement en forçant.
    assert_eq!(unlock(&t.other, &ids(&seen), false).unwrap_err().kind, Kind::Taken);
    assert!(unlock(&t.other, &ids(&seen), true).unwrap().list.is_empty());
    assert!(see(&t.mine).unwrap().list.is_empty() && !writable(&t.mine, HERO));
}

#[test]
fn pris_de_vitesse_par_quelqu_un() {
    let (t, server) = team();
    server.state.lock().unwrap().faster = Some("sacha");
    let e = lock(&t.mine, &[HERO]).unwrap_err();
    assert!(e.kind == Kind::Taken && e.error.message.contains("sacha"), "{e:?}");
}

#[test]
fn version_perimee_refusee() {
    let (t, server) = team();
    git(&t.other, &["config", "--unset", "lfs.url"]);
    // Git LFS l'a lui aussi mis en lecture seule.
    let hero = t.other.join(HERO);
    set_read_only(&hero, &hero.metadata().unwrap(), false).unwrap();
    t.news();
    let e = lock(&t.mine, &[HERO]).unwrap_err();
    assert!(e.kind == Kind::Outdated && server.state.lock().unwrap().locks.is_empty(), "{e:?}");
    assert_eq!(lock(&t.mine, &["notes.txt"]).unwrap_err().kind, Kind::Other);
}

#[test]
fn pas_de_liberation_avant_l_envoi() {
    let (t, _server) = team();
    let mine = ids(&lock(&t.mine, &[HERO, OLD]).unwrap());
    write(&t.mine, HERO, "héros 2");
    let e = unlock(&t.mine, &mine, false).unwrap_err();
    assert!(e.kind == Kind::Unsent && e.error.message.contains("Héros"), "{e:?}");
    git(&t.mine, &["commit", "-qam", "héros"]);
    assert_eq!(unlock(&t.mine, &mine, false).unwrap_err().kind, Kind::Unsent, "gardé ici, pas encore envoyé");
    assert_eq!(see(&t.mine).unwrap().list.len(), 2, "rien n'a été libéré");

    git(&t.mine, &["-c", "core.hooksPath=/dev/null", "push", "-q", "origin", "HEAD:main"]);
    git(&t.mine, &["fetch", "-q"]);
    assert!(unlock(&t.mine, &mine, false).unwrap().list.is_empty());
    assert!(!writable(&t.mine, HERO) && text(t.mine.join(HERO)) == "héros 2");
    // Déjà libres : rien à faire.
    assert!(unlock(&t.mine, &mine, false).unwrap().list.is_empty());
}

#[test]
fn fichier_modifie_sans_reservation_reste_modifiable() {
    let (t, _server) = team();
    write(&t.mine, HERO, "en cours");
    see(&t.mine).unwrap();
    assert!(writable(&t.mine, HERO) && !writable(&t.mine, OLD));
    assert_eq!(text(t.mine.join(HERO)), "en cours");
}

#[test]
fn panne_jamais_prise_pour_une_liste_vide() {
    let (t, server) = team();
    lock(&t.mine, &[HERO]).unwrap();
    for broken in [(500, "{}"), (404, "{}"), (403, r#"{"message":"You must have push access"}"#), (200, r#"{"ours": [{"#), (200, "<html>")] {
        server.broken(Some(broken));
        match see(&t.mine) {
            Err(f) => assert!(broken.0 != 403 || f.kind == Kind::Denied, "{broken:?} : {f:?}"),
            Ok(r) => assert!(r.offline.is_some() && r.list.len() == 1, "{broken:?} : {r:?}"),
        }
        assert!(writable(&t.mine, HERO), "{broken:?}");
        assert!(lock(&t.mine, &[OLD]).is_err(), "{broken:?}");
    }
    server.broken(None);

    // Serveur éteint : la dernière liste, avec sa date.
    let before = see(&t.mine).unwrap();
    let kept = super::known(&t.mine).unwrap();
    assert!(kept.list == before.list && kept.assets == before.assets);
    git(&t.mine, &["config", "lfs.url", "http://127.0.0.1:1/zoe"]);
    let old = see(&t.mine).unwrap();
    assert_eq!(old.offline.as_ref().map(|f| f.kind), Some(Kind::Offline));
    assert!(old.list == before.list && old.known <= before.known + Duration::from_secs(1));
    // Jamais vu : une erreur, pas une liste vide.
    git(&t.other, &["config", "lfs.url", "http://127.0.0.1:1/sacha"]);
    assert_eq!(see(&t.other).unwrap_err().kind, Kind::Offline);
    assert_eq!(lock(&t.mine, &[OLD]).unwrap_err().kind, Kind::Offline);
}

#[test]
fn mode_solo_inchange() {
    let t = trio();
    let server = Server::start();
    server.connect(&t.mine, "zoe");
    let r = see(&t.mine).unwrap();
    assert!(r.assets.is_empty() && writable(&t.mine, HERO));
    assert!(lock(&t.mine, &[HERO]).unwrap_err().error.message.contains("ne se réserve pas"));
}

#[test]
fn dates_des_serveurs() {
    let at = date("2026-12-25T10:00:00Z").unwrap();
    for same in ["2026-12-25T11:00:00+01:00", "2026-12-25T04:30:00.123456-05:30", "2026-12-25T10:00:00.9Z"] {
        assert_eq!(date(same), Some(at), "{same}");
    }
    for bad in ["", "hier", "2026-12-25", "2026-12-25T10:00:00", "2026-12-25T10:00:00+é"] {
        assert_eq!(date(bad), None, "{bad}");
    }
}

#[test]
fn travail_d_une_autre_branche_garde_la_reservation() {
    let (t, _server) = team();
    let mine = ids(&lock(&t.mine, &[HERO]).unwrap());
    git(&t.mine, &["switch", "-qc", "essai"]);
    write(&t.mine, HERO, "héros d'essai");
    git(&t.mine, &["commit", "-qam", "essai"]);
    git(&t.mine, &["switch", "-q", "main"]);
    assert_eq!(unlock(&t.mine, &mine, false).unwrap_err().kind, Kind::Unsent);
}

#[test]
fn branche_neuve_comparee_a_la_principale() {
    let (t, _server) = team();
    git(&t.mine, &["switch", "-qc", "port"]);
    assert_eq!(lock(&t.mine, &[OLD]).unwrap().list.len(), 1);
    git(&t.other, &["config", "--unset", "lfs.url"]);
    let hero = t.other.join(HERO);
    set_read_only(&hero, &hero.metadata().unwrap(), false).unwrap();
    t.news();
    assert_eq!(lock(&t.mine, &[HERO]).unwrap_err().kind, Kind::Outdated);
}

/// Le projet n'est qu'un dossier du dépôt, et l'utilisateur a demandé des chemins relatifs à Git.
#[test]
fn projet_dans_un_sous_dossier() {
    let (t, server) = team();
    write(&t.mine, "Jeux/Phare/Phare.uproject", "{}");
    write(&t.mine, "Jeux/Phare/Content/Lampe.uasset", "lampe");
    git(&t.mine, &["config", "--unset", "lfs.url"]);
    send(&t.mine, "phare");
    git(&t.mine, &["fetch", "-q"]);
    git(&t.mine, &["config", "diff.relative", "true"]);
    server.connect(&t.mine, "zoe");
    let project = t.mine.join("Jeux/Phare");
    let lamp = "Jeux/Phare/Content/Lampe.uasset";
    let mine = ids(&lock(&project, &[HERO, lamp]).unwrap());
    for name in [HERO, lamp] {
        write(&t.mine, name, "en cours");
        assert_eq!(unlock(&project, &mine, false).unwrap_err().kind, Kind::Unsent, "{name}");
        git(&t.mine, &["commit", "-qam", "x"]);
        assert_eq!(unlock(&project, &mine, false).unwrap_err().kind, Kind::Unsent, "{name}, dans une version");
        git(&t.mine, &["-c", "core.hooksPath=/dev/null", "push", "-q", "origin", "HEAD:main"]);
        git(&t.mine, &["fetch", "-q"]);
    }
    assert!(unlock(&project, &mine, false).unwrap().list.is_empty());
    assert!(!writable(&t.mine, HERO) && !writable(&t.mine, lamp));
}

#[test]
fn retour_en_solo_rend_les_fichiers() {
    let (t, _server) = team();
    see(&t.mine).unwrap();
    assert!(!writable(&t.mine, HERO));
    write(&t.mine, ".gitattributes", "*.uasset filter=lfs diff=lfs merge=lfs -text\n");
    see(&t.mine).unwrap();
    assert!(writable(&t.mine, HERO) && writable(&t.mine, OLD));
}

#[test]
fn adresse_non_protegee_du_dossier_de_travail_refusee() {
    let (t, _server) = team();
    write(&t.mine, ".lfsconfig", "[lfs]\n\turl = http://exemple.invalid/lfs\n");
    assert!(see(&t.mine).unwrap_err().error.message.contains("non protégé"));
}
