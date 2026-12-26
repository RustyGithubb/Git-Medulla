//! Commandes du Hub pour le plugin Unreal : une commande, une réponse JSON sur une ligne.
//! Même compte et mêmes protections que l'app. Ce qui demande un choix est refusé, avec le panneau du Hub à ouvrir.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hub_core::accounts::Accounts;
use hub_core::config::Config;
use hub_core::handoff::{self, Panel, Request};
use hub_core::projects::running;
use hub_core::vcs::{self, Failure, Kind, Operation, Order, Overview, ReceivePlace, Reservation, Reservations};
use hub_core::{Error, documents, paths};
use serde::Deserialize;
use serde_json::{Value, json};

/// Format des réponses. À augmenter si un champ change de sens ou disparaît.
const SCHEMA: u32 = 1;

const PATIENCE: Duration = Duration::from_secs(15);

const USAGE: &str = "hub-cli <status|receive|send|lock|unlock|open|version> --project <dossier ou .uproject>
  status   [--server]                       état du projet ; --server interroge le serveur
  receive                                   récupère les nouveautés
  send     --message <texte> [--file <f>]…  envoie les fichiers changés, ou seulement ceux-ci
           [--release]                      libère ensuite les réservations des fichiers envoyés
  lock     --file <f>…                      réserve des assets
  unlock   --file <f>…                      libère ses propres réservations
  open     [--panel project|receive|send|reservations] [--file <f>]… [--documentation <asset>]
  --input <fichier.json>                    { \"project\": …, \"message\": …, \"files\": […] }, au lieu des options";

#[derive(Debug, Default, PartialEq)]
struct Args {
    command: String,
    project: PathBuf,
    files: Vec<PathBuf>,
    message: String,
    panel: Option<Panel>,
    documentation: Option<PathBuf>,
    server: bool,
    release: bool,
}

/// Longue liste ou message sur plusieurs lignes : une ligne de commande ne suffit pas toujours.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Input {
    project: PathBuf,
    message: String,
    files: Vec<PathBuf>,
}

/// Refus : pour l'utilisateur, et pour le plugin.
#[derive(Debug)]
struct Refusal {
    kind: &'static str,
    error: Error,
    /// Panneau du Hub où continuer.
    open: Option<Panel>,
}

impl From<Failure> for Refusal {
    fn from(f: Failure) -> Refusal {
        let (kind, open) = match f.kind {
            Kind::Cancelled => ("cancelled", None),
            Kind::Busy => ("busy", None),
            Kind::Offline => ("offline", None),
            Kind::Denied => ("denied", None),
            Kind::DiskFull => ("disk_full", None),
            Kind::MissingLfs => ("missing_lfs", None),
            Kind::Quota => ("quota", None),
            Kind::Changed => ("changed", None),
            Kind::Conflict => ("conflict", Some(Panel::Receive)),
            Kind::InUse => ("in_use", Some(Panel::Receive)),
            Kind::Signature => ("signature", Some(Panel::Send)),
            Kind::Taken => ("taken", Some(Panel::Reservations)),
            Kind::Outdated => ("outdated", Some(Panel::Receive)),
            Kind::Unsent => ("unsent", Some(Panel::Send)),
            Kind::Account => ("account", Some(Panel::Project)),
            Kind::Other => ("other", None),
        };
        Refusal { kind, error: f.error, open }
    }
}

impl From<Error> for Refusal {
    fn from(error: Error) -> Refusal {
        Refusal { kind: "other", error, open: None }
    }
}

fn refuse<T>(kind: &'static str, message: impl Into<String>, open: Option<Panel>) -> Result<T, Refusal> {
    Err(Refusal { kind, error: Error::new(message, kind), open })
}

fn main() -> ExitCode {
    let all: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if all.is_empty() || all.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let done = parse(all).and_then(|a| patiently(&a));
    let (answer, code) = match done {
        Ok(data) => (json!({ "schema": SCHEMA, "ok": true, "data": data }), ExitCode::SUCCESS),
        Err(r) => {
            let error = json!({ "kind": r.kind, "message": r.error.message, "detail": r.error.detail, "open": r.open });
            (json!({ "schema": SCHEMA, "ok": false, "error": error }), ExitCode::FAILURE)
        }
    };
    println!("{}", ascii(&answer));
    code
}

/// Unreal lit les réponses octet par octet sous Linux, et selon la langue du système sous Windows : que de l'ASCII.
fn ascii(answer: &Value) -> String {
    let mut units = [0; 2];
    let mut text = String::new();
    for c in answer.to_string().chars() {
        if c.is_ascii() {
            text.push(c);
        } else {
            c.encode_utf16(&mut units).iter().for_each(|u| text += &format!("\\u{u:04x}"));
        }
    }
    text
}

fn parse(all: Vec<std::ffi::OsString>) -> Result<Args, Refusal> {
    let mut args = Args::default();
    let mut rest = all.into_iter();
    args.command = rest.next().unwrap_or_default().to_string_lossy().into_owned();
    while let Some(name) = rest.next() {
        let name = name.to_string_lossy().into_owned();
        let mut value = || match rest.next() {
            Some(v) => Ok(v),
            None => refuse("usage", format!("Il manque une valeur après {name}."), None),
        };
        match name.as_str() {
            "--project" => args.project = value()?.into(),
            "--file" => args.files.push(value()?.into()),
            "--message" => args.message = value()?.to_string_lossy().into_owned(),
            "--documentation" => args.documentation = Some(value()?.into()),
            "--panel" => {
                let text = value()?.to_string_lossy().into_owned();
                match serde_json::from_value(Value::String(text.clone())) {
                    Ok(p) => args.panel = Some(p),
                    Err(_) => return refuse("usage", format!("Panneau inconnu : {text}."), None),
                }
            }
            "--input" => {
                let file = PathBuf::from(value()?);
                let read = std::fs::read(&file).map_err(|e| e.to_string()).and_then(|b| serde_json::from_slice::<Input>(&b).map_err(|e| e.to_string()));
                match read {
                    Ok(input) => {
                        args.message = input.message;
                        if !input.project.as_os_str().is_empty() {
                            args.project = input.project;
                        }
                        args.files.extend(input.files);
                    }
                    Err(e) => return Err(Error::new("La demande du plugin est illisible.", format!("{} : {e}", file.display())).into()),
                }
            }
            "--server" => args.server = true,
            "--release" => args.release = true,
            // Toujours en JSON.
            "--json" => {}
            _ => return refuse("usage", format!("Option inconnue : {name}."), None),
        }
    }
    Ok(args)
}

/// Une simple lecture, d'ici ou du Hub, ne doit pas faire échouer une action : elle attend un peu.
/// Un projet occupé est refusé avant tout changement, recommencer est donc sans risque.
fn patiently(args: &Args) -> Result<Value, Refusal> {
    let end = Instant::now() + PATIENCE;
    loop {
        match run(args) {
            Err(r) if r.kind == "busy" && matches!(args.command.as_str(), "lock" | "unlock" | "send") && Instant::now() < end => std::thread::sleep(Duration::from_millis(500)),
            done => return done,
        }
    }
}

fn run(args: &Args) -> Result<Value, Refusal> {
    if args.command == "version" {
        return Ok(json!({ "version": env!("CARGO_PKG_VERSION") }));
    }
    let project = project(&args.project)?;
    let dir = project.parent().unwrap_or(Path::new("/")).to_path_buf();
    match args.command.as_str() {
        "status" => status(&dir, args.server),
        "receive" => receive(&project),
        "send" => send(&project, &dir, args),
        "lock" => {
            let files = chosen(&dir, &args.files)?;
            let list = wait(vcs::reserve(&dir, files, token(), || {})?)?;
            Ok(json!({ "reservations": reservations(&list.list) }))
        }
        "unlock" => {
            let files = chosen(&dir, &args.files)?;
            let known = wait(vcs::reservations(&dir, token(), || {})?)?;
            if let Some(f) = known.offline {
                return Err(f.into());
            }
            // Celles des autres ne se libèrent que dans le Hub, après une question.
            if let Some(r) = known.list.iter().find(|r| !r.mine && files.contains(&r.path)) {
                return refuse("taken", format!("« {} » est réservé par {}.", r.path.display(), owner(r)), Some(Panel::Reservations));
            }
            let list = release(&dir, &known, &files)?;
            Ok(json!({ "reservations": reservations(&list.list) }))
        }
        "open" => open(&project, &dir, args),
        other => refuse("usage", format!("Commande inconnue : {other}."), None),
    }
}

/// Le `.uproject`, donné lui-même ou par son dossier.
fn project(given: &Path) -> Result<PathBuf, Refusal> {
    let none = || Error::new("Ce projet Unreal est introuvable.", given.display());
    let is_project = |f: &Path| f.extension().is_some_and(|e| e == "uproject");
    let given = std::path::absolute(given).map_err(|_| none())?;
    if is_project(&given) && given.is_file() {
        return Ok(given);
    }
    let mut found: Vec<PathBuf> = std::fs::read_dir(&given).map_err(|_| none())?.flatten().map(|e| e.path()).filter(|f| is_project(f)).collect();
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(none().into()),
        _ => refuse("usage", "Ce dossier contient plusieurs projets : indique le fichier .uproject.", None),
    }
}

/// Le jeton ne sort jamais d'ici : il va du coffre du système à Git, par le cœur.
fn token() -> vcs::Token {
    Accounts::new().token(false)
}

fn wait<T>(mut operation: Operation<T>) -> Result<T, Failure> {
    loop {
        if let Some(done) = operation.poll() {
            return done;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn place(project: &Path) -> Result<ReceivePlace, Refusal> {
    let signature = Config::load(&paths::config_file()?)?.config.signature;
    Ok(ReceivePlace { project: project.to_path_buf(), backups: paths::backups_dir()?, signature, in_use: running::is_open })
}

/// Chemins depuis la racine du dépôt.
fn chosen(dir: &Path, files: &[PathBuf]) -> Result<Vec<PathBuf>, Refusal> {
    if files.is_empty() {
        return refuse("usage", "Choisis au moins un fichier.", None);
    }
    inside(dir, files)
}

fn inside(dir: &Path, files: &[PathBuf]) -> Result<Vec<PathBuf>, Refusal> {
    files
        .iter()
        .map(|f| match vcs::in_repository(dir, f) {
            Some(path) => Ok(path),
            None => refuse("usage", format!("« {} » n'est pas dans ce projet.", f.display()), None),
        })
        .collect()
}

fn seconds(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn owner(r: &Reservation) -> &str {
    if r.owner.is_empty() { "quelqu'un d'autre" } else { &r.owner }
}

fn reservations(list: &[Reservation]) -> Vec<Value> {
    list.iter().map(|r| json!({ "path": r.path.to_string_lossy().replace('\\', "/"), "owner": r.owner, "mine": r.mine, "since": r.since.map(seconds) })).collect()
}

fn state(o: &Overview, known: &Reservations) -> Value {
    json!({
        "git": true,
        "branch": o.branch(),
        "local_changes": o.changed,
        "ahead": o.unsent,
        "behind": o.incoming,
        "remote": o.remote,
        "interrupted": o.interrupted,
        "checked": o.fetched.map(seconds),
        "team": !known.assets.is_empty(),
        "locks": known.list.iter().filter(|r| r.mine).count(),
        "reservations": reservations(&known.list),
    })
}

fn status(dir: &Path, server: bool) -> Result<Value, Refusal> {
    let mut problem = None;
    let mut read = None;
    if server {
        match wait(vcs::check(dir, token(), || {})?) {
            Ok(o) => read = o,
            Err(f) => problem = Some(Refusal::from(f)),
        }
    }
    let read = match read {
        Some(o) => Some(o),
        None => vcs::overview(dir)?,
    };
    let Some(overview) = read else { return Ok(json!({ "git": false })) };
    let mut known = vcs::known_reservations(dir)?;
    if server && problem.is_none() && overview.remote && !known.assets.is_empty() {
        match wait(vcs::reservations(dir, token(), || {})?) {
            Ok(list) => known = list,
            Err(f) => problem = Some(f.into()),
        }
    }
    let mut data = state(&overview, &known);
    // L'état d'ici reste juste, même sans le serveur.
    data["server_error"] = problem.map_or(Value::Null, |r| json!({ "kind": r.kind, "message": r.error.message }));
    Ok(data)
}

fn receive(project: &Path) -> Result<Value, Refusal> {
    let place = place(project)?;
    let ready = wait(vcs::prepare(place.clone(), token(), || {})?)?;
    let Some(plan) = ready.plan else { return Ok(json!({ "versions": 0, "files": 0 })) };
    if !plan.conflicts.is_empty() || !plan.in_the_way.is_empty() || !plan.blocked.is_empty() {
        return refuse("conflict", "Des fichiers ont changé ici et sur le serveur. Choisis lesquels garder dans Git Medulla.", Some(Panel::Receive));
    }
    if ready.in_use {
        return refuse("in_use", "Récupérer remplace des fichiers ouverts dans Unreal. Continue dans Git Medulla, puis ferme l'éditeur.", Some(Panel::Receive));
    }
    let done = wait(vcs::receive(place, plan, Default::default(), token(), || {})?)?;
    Ok(json!({ "versions": done.versions, "files": done.files }))
}

fn send(project: &Path, dir: &Path, args: &Args) -> Result<Value, Refusal> {
    let place = place(project)?;
    let ready = wait(vcs::changes(place.clone(), token(), || {})?)?;
    if let Some(f) = ready.unreachable {
        return Err(f.into());
    }
    let only = inside(dir, &args.files)?;
    let files: Vec<PathBuf> = ready.files.iter().filter(|f| only.is_empty() || only.contains(&f.path)).map(|f| f.path.clone()).collect();
    if files.is_empty() && (ready.state.unsent == 0 || !only.is_empty()) {
        return Ok(json!({ "files": 0, "received": 0, "released": 0 }));
    }
    if ready.files.iter().any(|f| f.heavy && files.contains(&f.path)) {
        return refuse("heavy", "Un fichier est trop lourd pour le serveur sans Git LFS. Décide dans Git Medulla.", Some(Panel::Send));
    }
    if let Some(plan) = &ready.plan {
        let choice = !plan.conflicts.is_empty() || !plan.in_the_way.is_empty() || !plan.blocked.is_empty();
        if choice || ready.in_use {
            return refuse("outdated", "Le serveur a des nouveautés à récupérer d'abord. Continue dans Git Medulla.", Some(Panel::Receive));
        }
    }
    let known = wait(vcs::reservations(dir, token(), || {})?)?;
    if let Some(r) = known.list.iter().find(|r| !r.mine && files.contains(&r.path)) {
        return refuse("taken", format!("« {} » est réservé par {}. Décide dans Git Medulla.", r.path.display(), owner(r)), Some(Panel::Send));
    }
    let done = wait(vcs::send(place, Order { files: files.clone(), message: args.message.clone() }, token(), || {})?)?;
    let mut data = json!({ "files": done.files, "received": done.received, "released": 0 });
    if args.release {
        // L'envoi est fait : un échec ici se dit, sans passer pour un envoi raté.
        let before = known.list.iter().filter(|r| r.mine && files.contains(&r.path)).count();
        match release(dir, &known, &files) {
            Ok(_) => data["released"] = before.into(),
            Err(r) => data["release_error"] = r.error.message.into(),
        }
    }
    Ok(data)
}

/// Libère les réservations de ce compte sur `files`.
fn release(dir: &Path, known: &Reservations, files: &[PathBuf]) -> Result<Reservations, Refusal> {
    let ids: Vec<String> = known.list.iter().filter(|r| r.mine && files.contains(&r.path)).map(|r| r.id.clone()).collect();
    if ids.is_empty() {
        return Ok(known.clone());
    }
    Ok(wait(vcs::release(dir, ids, false, token(), || {})?)?)
}

fn open(project: &Path, dir: &Path, args: &Args) -> Result<Value, Refusal> {
    // Un document au même nom que l'asset ; sinon la page du projet, où ils sont tous.
    let document = args.documentation.as_deref().and_then(Path::file_stem).and_then(|asset| {
        let name = asset.to_string_lossy().to_lowercase();
        let all = documents::index(project, || false)?.documents;
        all.into_iter().find(|d| d.path.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase() == name)).map(|d| d.path)
    });
    let found = document.is_some();
    let request = Request { project: project.to_path_buf(), panel: args.panel.unwrap_or(Panel::Project), assets: inside(dir, &args.files)?, document };
    let config = paths::config_file()?;
    let settings = config.parent().unwrap_or(&config);
    let fail = |e: std::io::Error| Error::new("Git Medulla n'a pas pu s'ouvrir. Lance-le, puis recommence.", e);
    let already = handoff::ask(settings, &request).map_err(fail)?;
    if !already {
        let hub = std::env::current_exe().map_err(fail)?.with_file_name(if cfg!(windows) { "git-medulla.exe" } else { "git-medulla" });
        let mut command = Command::new(&hub);
        command.current_dir(settings).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // Unreal peut se fermer sans emporter le Hub.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        command.spawn().map_err(|e| Error::new("Git Medulla n'a pas pu s'ouvrir. Lance-le, puis recommence.", format!("{} : {e}", hub.display())))?;
    }
    Ok(json!({ "started": !already, "document": found }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(all: &[&str]) -> Result<Args, Refusal> {
        parse(all.iter().map(Into::into).collect())
    }

    #[test]
    fn reponse_en_ascii() {
        let answer = json!({ "Forêt": "« 🌲 »" });
        let text = ascii(&answer);
        assert!(text.is_ascii());
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), answer);
    }

    #[test]
    fn options_lues() {
        let a = read(&["send", "--project", "/jeux/Forêt d'hiver", "--message", "Deux\nlignes", "--file", "a.uasset", "--file", "b.uasset", "--release", "--json"]).unwrap();
        assert!(a.command == "send" && a.message == "Deux\nlignes" && a.files.len() == 2 && a.release && !a.server);
        assert_eq!(read(&["open", "--panel", "reservations"]).unwrap().panel, Some(Panel::Reservations));
        for bad in [&["open", "--panel", "autre"][..], &["status", "--project"], &["status", "--jeton"]] {
            assert_eq!(read(bad).unwrap_err().kind, "usage", "{bad:?}");
        }
    }
}
