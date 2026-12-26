//! Passage de relais : le plugin Unreal demande au Hub de s'ouvrir sur un projet, qu'il soit déjà lancé ou non.
//! Une demande est un petit fichier dans le dossier des réglages. Elle ne fait que montrer une page : rien n'est exécuté.

use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::paths;

const TICK: Duration = Duration::from_millis(250);
/// Une demande restée sans réponse ne doit pas surgir au prochain lancement.
const LIFE: Duration = Duration::from_secs(60);
const LIMIT: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Panel {
    Project,
    Receive,
    Send,
    Reservations,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    /// Le `.uproject`.
    pub project: PathBuf,
    pub panel: Panel,
    /// Assets à cocher dans les réservations, depuis la racine du dépôt.
    #[serde(default)]
    pub assets: Vec<PathBuf>,
    /// Document à ouvrir.
    #[serde(default)]
    pub document: Option<PathBuf>,
}

fn request_file(dir: &Path) -> PathBuf {
    dir.join("demande.json")
}

fn lock(dir: &Path) -> io::Result<Option<File>> {
    std::fs::create_dir_all(dir)?;
    let file = File::options().create(true).truncate(false).write(true).open(dir.join("hub.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

/// Dépose la demande dans `dir`, le dossier des réglages. Vrai si un Hub ouvert va la lire ; sinon, il reste à le lancer.
pub fn ask(dir: &Path, request: &Request) -> io::Result<bool> {
    paths::write_atomic(&request_file(dir), &serde_json::to_vec(request)?)?;
    Ok(lock(dir)?.is_none())
}

/// Écoute les demandes tant qu'elle existe. Si un autre Hub écoute déjà, prend sa suite quand il se ferme.
pub struct Listener {
    requests: Receiver<Request>,
    stop: Arc<AtomicBool>,
}

impl Listener {
    pub fn start(dir: PathBuf, notify: impl Fn() + Send + 'static) -> Listener {
        let (tx, requests) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::spawn(move || {
            let mut held = None;
            while !stopped.load(Ordering::Relaxed) {
                if held.is_none() {
                    held = lock(&dir).unwrap_or_default();
                }
                if held.is_some()
                    && let Some(request) = take(&dir)
                {
                    if tx.send(request).is_err() {
                        return;
                    }
                    notify();
                }
                std::thread::sleep(TICK);
            }
        });
        Listener { requests, stop }
    }

    pub fn next(&self) -> Option<Request> {
        self.requests.try_iter().last()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn take(dir: &Path) -> Option<Request> {
    let file = request_file(dir);
    let there = file.symlink_metadata().ok()?;
    let bytes = (there.is_file() && there.len() <= LIMIT).then(|| std::fs::read(&file).ok()).flatten();
    std::fs::remove_file(&file).ok()?;
    let fresh = there.modified().ok().is_none_or(|t| SystemTime::now().duration_since(t).is_ok_and(|age| age < LIFE) || t > SystemTime::now());
    serde_json::from_slice(&bytes?).ok().filter(|r: &Request| fresh && r.project.is_absolute() && r.project.extension().is_some_and(|e| e == "uproject"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(l: &Listener) -> Option<Request> {
        (0..100).find_map(|_| {
            std::thread::sleep(Duration::from_millis(20));
            l.next()
        })
    }

    #[test]
    fn demande_lue_une_fois_par_un_seul_hub() {
        let dir = tempfile::tempdir().unwrap();
        let project = std::path::absolute(dir.path().join("Forêt/Forêt.uproject")).unwrap();
        let request = Request { project, panel: Panel::Reservations, assets: vec!["Content/A.uasset".into()], document: None };
        assert!(!ask(dir.path(), &request).unwrap(), "aucun Git Medulla ouvert");
        let first = Listener::start(dir.path().into(), || {});
        assert_eq!(wait(&first), Some(request.clone()), "lue au lancement");
        let second = Listener::start(dir.path().into(), || {});
        assert!(ask(dir.path(), &request).unwrap());
        assert_eq!(wait(&first), Some(request.clone()));
        assert!(second.next().is_none() && !request_file(dir.path()).exists());
        // Le premier se ferme : le second prend la suite.
        drop(first);
        ask(dir.path(), &request).unwrap();
        assert_eq!(wait(&second), Some(request.clone()));
    }

    #[test]
    fn demande_abimee_ou_ancienne_oubliee() {
        let dir = tempfile::tempdir().unwrap();
        for text in ["pas du json", r#"{"project":"relatif.uproject","panel":"send"}"#, r#"{"project":"/a/lance.sh","panel":"send"}"#] {
            std::fs::write(request_file(dir.path()), text).unwrap();
            assert!(take(dir.path()).is_none() && !request_file(dir.path()).exists(), "{text}");
        }
        let project = std::path::absolute(dir.path().join("a.uproject")).unwrap();
        ask(dir.path(), &Request { project, panel: Panel::Send, assets: vec![], document: None }).unwrap();
        File::options().write(true).open(request_file(dir.path())).unwrap().set_modified(SystemTime::now() - 2 * LIFE).unwrap();
        assert!(take(dir.path()).is_none());
    }
}
