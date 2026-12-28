//! Opérations longues : en arrière-plan, une seule à la fois par dépôt, avec progression et annulation.

use std::collections::HashSet;
use std::io::{self, Read};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::git::{Git, start_error};
use super::redact::redact;
use crate::Error;

const TICK: Duration = Duration::from_millis(50);

/// Ce que l'interface doit distinguer ; le reste est dans le message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Cancelled,
    /// Une autre opération est en cours sur ce dépôt, ici ou dans un autre outil.
    Busy,
    Offline,
    Denied,
    DiskFull,
    MissingLfs,
    Quota,
    /// Le projet a changé depuis ce qui a été montré.
    Changed,
    /// Fichiers changés ici et sur le serveur.
    Conflict,
    /// Le projet est ouvert dans son éditeur.
    InUse,
    /// Nom ou e-mail manquant pour signer une version.
    Signature,
    /// Fichier réservé par quelqu'un d'autre.
    Taken,
    /// Version d'ici plus ancienne que celle du serveur.
    Outdated,
    /// Changements d'ici pas encore envoyés.
    Unsent,
    /// Jeton du compte illisible, ou session à refaire.
    Account,
    Other,
}

/// Donne le jeton du compte pour ce serveur, écrit comme par `origin` ; `None` : aucun compte. Peut bloquer.
pub type Token = Box<dyn FnOnce(&str) -> Result<Option<String>, Failure> + Send>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: Kind,
    pub error: Error,
}

impl Failure {
    pub(super) fn new(kind: Kind, detail: impl std::fmt::Display) -> Failure {
        let message = match kind {
            Kind::Cancelled => "Opération annulée.",
            Kind::Busy => "Une autre opération est en cours sur ce projet. Attends qu'elle se termine, puis réessaie.",
            Kind::Offline => "Le serveur est injoignable. Vérifie ta connexion, puis réessaie.",
            Kind::Denied => "Le serveur refuse l'accès, ou ce dépôt n'existe pas. Vérifie l'adresse et ton compte.",
            Kind::DiskFull => "Le disque est plein. Libère de la place, puis réessaie.",
            Kind::MissingLfs => "Git LFS est introuvable. Installe-le, puis relance Git Medulla.",
            Kind::Quota => "L'espace réservé aux gros fichiers est épuisé sur le serveur. Augmente-le ou libère de la place.",
            Kind::Changed => "Le projet a changé entre-temps. Vérifie la liste, puis recommence.",
            Kind::Conflict => "Des fichiers ont changé ici et sur le serveur. Récupère d'abord : rien n'a été remplacé.",
            Kind::InUse => "Ce projet est ouvert dans son éditeur. Ferme-le, puis réessaie.",
            Kind::Signature => "Ton nom ou ton e-mail manque pour signer les versions. Remplis-les dans le Compte.",
            Kind::Taken => "Ce fichier est réservé par quelqu'un d'autre.",
            Kind::Outdated => "Le serveur a une version plus récente. Récupère d'abord.",
            Kind::Unsent => "Des changements ne sont pas encore envoyés. Envoie-les d'abord.",
            Kind::Account => "Git Medulla n'a pas pu utiliser ton compte. Ouvre le Compte pour te reconnecter.",
            Kind::Other => "L'opération a échoué. Copie le détail pour chercher la cause.",
        };
        Failure { kind, error: Error::new(message, detail) }
    }
}

impl Failure {
    pub(super) fn from_io(e: io::Error, what: &str) -> Failure {
        let kind = if matches!(e.kind(), io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded) { Kind::DiskFull } else { Kind::Other };
        Failure::new(kind, format!("{what} : {e}"))
    }
}

impl From<crate::github::Failure> for Failure {
    fn from(f: crate::github::Failure) -> Failure {
        let kind = if f.kind == crate::github::Kind::Offline { Kind::Offline } else { Kind::Account };
        Failure { kind, error: f.error }
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Failure {
        Failure { kind: Kind::Other, error: Error { detail: redact(&error.detail, &[]), ..error } }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    Connecting,
    /// Le serveur, ou cette machine, prépare l'envoi.
    Preparing,
    Receiving,
    Sending,
    /// Reconstitution de ce qui a été reçu.
    Assembling,
    /// Écriture des fichiers du projet.
    Files,
    ReceivingAssets,
    SendingAssets,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// Pour une opération en plusieurs temps : 1, 2, 3. Sinon 0.
    pub stage: u8,
    pub step: Step,
    /// Avancement de l'étape, pas de l'opération entière.
    pub percent: Option<u8>,
    /// Octets échangés pendant l'étape.
    pub bytes: Option<u64>,
    pub bytes_per_second: Option<u64>,
}

/// Ce que Git a le droit de faire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Access {
    /// Comme `Server`, dans un dossier qui n'est pas un dépôt.
    Outside,
    /// Parler au serveur, sans toucher aux fichiers du projet.
    Server,
    /// Écrire aussi les fichiers du projet : le filtre standard de LFS est actif.
    Write,
}

enum Event<T> {
    Progress(Progress),
    Done(Result<T, Failure>),
}

/// Opération en cours. L'abandonner l'annule, et attend que Git soit arrêté.
pub struct Operation<T> {
    events: Receiver<Event<T>>,
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    progress: Progress,
}

impl<T: Send + 'static> Operation<T> {
    /// Lance `work` dans un fil à part. `notify` est appelé à chaque nouveauté à lire.
    pub(super) fn start(dir: &Path, notify: impl Fn() + Send + 'static, work: impl FnOnce(&mut Context) -> Result<T, Failure> + Send + 'static) -> Result<Operation<T>, Failure> {
        let root = Busy::root(dir);
        Operation::launch(root, notify, work)
    }

    /// Pour un dossier qui n'existe pas encore : un dépôt qui l'entoure reste libre.
    pub(super) fn start_new(
        dir: &Path,
        notify: impl Fn() + Send + 'static,
        work: impl FnOnce(&mut Context) -> Result<T, Failure> + Send + 'static,
    ) -> Result<Operation<T>, Failure> {
        Operation::launch(dir.to_path_buf(), notify, work)
    }

    fn launch(root: PathBuf, notify: impl Fn() + Send + 'static, work: impl FnOnce(&mut Context) -> Result<T, Failure> + Send + 'static) -> Result<Operation<T>, Failure> {
        let busy = Busy::take(root)?;
        let (tx, events) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let thread = std::thread::Builder::new()
            .name("operation".into())
            .spawn(move || {
                let notify = &notify;
                let progress = tx.clone();
                let stage = Arc::new(AtomicU8::new(0));
                let current = stage.clone();
                let send = move |p| {
                    let _ = progress.send(Event::Progress(Progress { stage: current.load(Ordering::Relaxed), ..p }));
                    notify();
                };
                let mut context = Context { stage, cancel: flag, progress: Box::new(send), secrets: Vec::new(), token: None, protocols: "https:ssh", lock: None };
                let done = catch_unwind(AssertUnwindSafe(|| work(&mut context))).unwrap_or_else(|_| Err(Failure::new(Kind::Other, "arrêt imprévu de l'opération")));
                drop(context);
                // Libéré avant d'annoncer la fin : l'interface peut enchaîner aussitôt.
                drop(busy);
                let _ = tx.send(Event::Done(done));
                notify();
            })
            .map_err(|e| Failure::new(Kind::Other, e))?;
        Ok(Operation { events, cancel, thread: Some(thread), progress: Progress::default() })
    }
}

impl<T> Operation<T> {
    /// Le résultat, une seule fois ; `None` tant que l'opération continue.
    pub fn poll(&mut self) -> Option<Result<T, Failure>> {
        loop {
            match self.events.try_recv() {
                Ok(Event::Progress(p)) => self.progress = p,
                Ok(Event::Done(result)) => return Some(result),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return None,
            }
        }
    }

    /// Dernière progression lue par `poll`.
    pub fn progress(&self) -> Progress {
        self.progress
    }

    /// Demande l'arrêt. `poll` rend ensuite `Kind::Cancelled`, ou le résultat si tout était déjà fini.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl<T> Drop for Operation<T> {
    fn drop(&mut self) {
        self.cancel();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Dépôts occupés par ce Hub.
static BUSY: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

struct Busy(PathBuf);

impl Busy {
    fn root(dir: &Path) -> PathBuf {
        let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        // Deux projets d'un même dépôt partagent son `.git`.
        dir.ancestors().find(|d| d.join(".git").exists()).unwrap_or(&dir).to_path_buf()
    }

    fn take(root: PathBuf) -> Result<Busy, Failure> {
        let mut busy = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
        if !busy.get_or_insert_default().insert(root.clone()) {
            return Err(Failure::new(Kind::Busy, format!("{} : opération déjà en cours", root.display())));
        }
        Ok(Busy(root))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        if let Some(busy) = BUSY.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            busy.remove(&self.0);
        }
    }
}

/// Ce dont dispose une opération pendant son travail.
pub(super) struct Context<'a> {
    stage: Arc<AtomicU8>,
    cancel: Arc<AtomicBool>,
    progress: Box<dyn Fn(Progress) + 'a>,
    /// À retirer de tout détail d'erreur.
    secrets: Vec<String>,
    /// Serveur et jeton : Git ne le donne qu'à ce serveur.
    token: Option<(String, String)>,
    pub(super) protocols: &'static str,
    /// Verrou entre plusieurs Hub, gardé aussi par le Git qui écrit les fichiers : il tient tant que Git vit.
    pub(super) lock: Option<std::fs::File>,
}

impl Drop for Context<'_> {
    fn drop(&mut self) {
        self.unlock();
    }
}

impl Context<'_> {
    /// À appeler entre deux étapes d'une opération.
    pub(super) fn check(&self) -> Result<(), Failure> {
        if self.cancel.load(Ordering::Relaxed) { Err(Failure::new(Kind::Cancelled, "annulé")) } else { Ok(()) }
    }

    /// Grande étape en cours, jointe à chaque progression.
    pub(super) fn stage(&self, n: u8) {
        self.stage.store(n, Ordering::Relaxed);
    }

    /// Annonce une étape que Git ne nomme pas.
    pub(super) fn step(&self, step: Step) {
        (self.progress)(Progress { step, ..Default::default() });
    }

    /// Git se présentera au serveur d'`address` avec le compte que `token` donne pour lui, s'il en a un.
    /// Sinon, ou hors HTTPS, les réglages Git de l'utilisateur servent.
    pub(super) fn sign_in(&mut self, address: &str, token: Token) -> Result<(), Failure> {
        let Some(origin) = super::origin(address) else { return Ok(()) };
        let host = origin.clone();
        // À part : le coffre peut attendre un mot de passe, et l'annulation doit rester immédiate.
        let (tx, answer) = channel();
        std::thread::spawn(move || tx.send(token(&host)));
        let token = loop {
            self.check()?;
            match answer.recv_timeout(TICK) {
                Ok(token) => break token?,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Failure::new(Kind::Account, "arrêt imprévu de la lecture du jeton")),
            }
        };
        if let Some(token) = token {
            self.secrets.push(token.clone());
            self.token = Some((origin, token));
        }
        Ok(())
    }

    /// Lance Git et attend sa fin. Rend sa sortie.
    pub(super) fn git(&self, dir: &Path, access: Access, args: &[&str]) -> Result<Vec<u8>, Failure> {
        self.git_with(dir, access, args, &[], Vec::new())
    }

    /// Comme `git`, avec des variables et une entrée, par exemple une longue liste de fichiers.
    pub(super) fn git_with(&self, dir: &Path, access: Access, args: &[&str], env: &[(&str, &str)], input: Vec<u8>) -> Result<Vec<u8>, Failure> {
        self.check()?;
        let mut command = command(dir, access, args, self.protocols, self.token.as_ref())?;
        command.envs(env.iter().copied());
        if !input.is_empty() {
            command.stdin(std::process::Stdio::piped());
        } else if access == Access::Write
            && let Some(lock) = self.lock.as_ref().and_then(|l| l.try_clone().ok())
        {
            command.stdin(lock);
        }
        let mut child = command.spawn().map_err(start_error)?;
        if let Some(mut stdin) = child.stdin.take() {
            // À part : Git peut répondre avant d'avoir tout lu.
            std::thread::spawn(move || io::Write::write_all(&mut stdin, &input));
        }
        self.follow(child, &format!("git {}", args[0]))
    }

    /// Lâche le verrou du projet.
    pub(super) fn unlock(&mut self) {
        // Fermer ne suffit pas : un programme lancé au même instant peut avoir hérité du fichier et garder le verrou.
        if let Some(lock) = self.lock.take() {
            let _ = lock.unlock();
        }
    }

    /// Les demandes d'annulation sont ignorées à partir d'ici.
    /// Rend l'ancien réglage, à remettre avec `resume` si la suite peut être annulée.
    pub(super) fn finish_anyway(&mut self) -> Arc<AtomicBool> {
        std::mem::take(&mut self.cancel)
    }

    pub(super) fn resume(&mut self, cancel: Arc<AtomicBool>) {
        self.cancel = cancel;
    }

    /// Lance un autre programme que Git et attend sa fin. Tout ce qu'il dit va dans `log`.
    pub(super) fn program(&self, mut command: Command, name: &str, log: &Path) -> Result<(), Failure> {
        self.check()?;
        let out = std::fs::File::create(log).and_then(|f| Ok((f.try_clone()?, f))).map_err(|e| Failure::from_io(e, "journal"))?;
        command.stdin(std::process::Stdio::null()).stdout(out.0).stderr(out.1);
        // Son propre groupe : l'annulation arrête aussi les programmes qu'il lance.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        let child = command.spawn().map_err(|e| Failure::from_io(e, name))?;
        self.follow(child, name).map(drop)
    }

    fn follow(&self, child: Child, name: &str) -> Result<Vec<u8>, Failure> {
        let mut tree = Tree::new(child);
        let (tx, output) = channel();
        // Lus à part : ni un tube plein ni un enfant oublié ne peuvent bloquer l'annulation.
        if let Some(out) = tree.child.stdout.take() {
            read(out, false, tx.clone());
        }
        if let Some(err) = tree.child.stderr.take() {
            read(err, true, tx);
        }
        let (mut stdout, mut messages) = (Vec::new(), Messages::default());
        let mut ended = None;
        loop {
            match output.recv_timeout(TICK) {
                Ok((false, bytes)) => stdout.extend(bytes),
                Ok((true, bytes)) => messages.push(&bytes, &*self.progress),
                Err(RecvTimeoutError::Timeout) => {}
                // Les deux sorties sont fermées : Git a fini, ou presque.
                Err(RecvTimeoutError::Disconnected) => std::thread::sleep(Duration::from_millis(5)),
            }
            // Une fin déjà acquise l'emporte sur l'annulation.
            let status = tree.child.try_wait().map_err(|e| Failure::new(Kind::Other, e))?;
            if let Some(status) = status {
                ended = Some(status);
                break;
            }
            if self.cancel.load(Ordering::Relaxed) {
                break;
            }
        }
        let Some(status) = ended else {
            tree.stop();
            return Err(Failure::new(Kind::Cancelled, format!("{name} : annulé")));
        };
        // Ce qui restait dans les tubes. Un programme laissé en arrière-plan peut les garder ouverts.
        let end = Instant::now() + Duration::from_secs(2);
        while let Ok((is_error, bytes)) = output.recv_timeout(end.saturating_duration_since(Instant::now())) {
            if is_error { messages.push(&bytes, &*self.progress) } else { stdout.extend(bytes) }
        }
        tree.finished = true;
        if status.success() {
            return Ok(stdout);
        }
        let text = messages.finish();
        Err(Failure::new(classify(&text), format!("{name} : {status} : {}", redact(&text, &self.secrets))))
    }
}

fn read(mut from: impl Read + Send + 'static, is_error: bool, to: Sender<(bool, Vec<u8>)>) {
    std::thread::spawn(move || {
        let mut buffer = [0; 16 * 1024];
        loop {
            match from.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) if to.send((is_error, buffer[..n].to_vec())).is_ok() => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                _ => break,
            }
        }
    });
}

/// Répond à Git avec le jeton, lu dans l'environnement : rien sur la ligne de commande ni sur le disque.
/// Git le lance avec son propre shell, y compris sous Windows, et seulement pour le serveur du compte.
/// GitHub et Forgejo ne regardent pas le nom.
const HELPER: &str = r#"!f() { test "$1" = get && printf 'username=x-access-token\npassword=%s\n' "$UEHUB_TOKEN"; }; f"#;

/// Là où aucun crochet ne peut exister : un fichier, au chemin complet. Sous Windows, « /dev/null » n'en est pas un :
/// Git LFS créerait un dossier « dev » dans le projet, pour y ranger les siens.
fn no_hooks() -> String {
    let file = if cfg!(windows) { std::env::current_exe().ok() } else { None };
    file.map_or("/dev/null".into(), |f| f.to_string_lossy().replace('\\', "/"))
}

fn command(dir: &Path, access: Access, args: &[&str], protocols: &str, token: Option<&(String, String)>) -> Result<Command, Failure> {
    let git = if access == Access::Outside { Git::outside(dir)? } else { Git::new(dir)? };
    refuse_programs(&git, access, token.is_some())?;
    let origin = token.map_or("", |(origin, _)| origin);
    let (empty, helper) = (format!("credential.{origin}.helper="), format!("credential.{origin}.helper={HELPER}"));
    let hooks = format!("core.hooksPath={}", no_hooks());
    // Placés après les réglages communs, ils l'emportent sur eux.
    let mut all = vec![
        // Les crochets sont des programmes. Celui de LFS à l'envoi est remplacé par un appel explicite.
        "-c",
        &hooks,
        // `.lfsconfig` peut écarter des dossiers : leurs assets resteraient de simples pointeurs.
        "-c",
        "lfs.fetchinclude=",
        "-c",
        "lfs.fetchexclude=",
        // Rien ne doit continuer à écrire dans le dépôt après la fin de l'opération.
        "-c",
        "maintenance.auto=false",
        "-c",
        "gc.auto=0",
        "-c",
        "submodule.recurse=false",
        "-c",
        "fetch.recurseSubmodules=false",
        // Une minute sans rien recevoir : la connexion est perdue.
        "-c",
        "http.lowSpeedLimit=1",
        "-c",
        "http.lowSpeedTime=60",
    ];
    if access == Access::Write {
        for value in ["filter.lfs.clean=git-lfs clean -- %f", "filter.lfs.smudge=git-lfs smudge -- %f", "filter.lfs.process=git-lfs filter-process", "filter.lfs.required=true"] {
            all.extend(["-c", value]);
        }
    }
    if token.is_some() {
        // Vide d'abord : les assistants de l'utilisateur donneraient, ou garderaient, un autre compte.
        all.extend(["-c", &empty, "-c", &helper]);
    }
    all.extend(args);
    let mut c = git.command(&all);
    if let Some((_, token)) = token {
        c.env("UEHUB_TOKEN", token);
    }
    for (name, _) in std::env::vars_os() {
        // Journaux de Git, qui peuvent contenir des jetons.
        if name.to_str().is_some_and(|n| n.starts_with("GIT_TRACE") || n == "GIT_CURL_VERBOSE" || n == "GCM_TRACE") {
            c.env_remove(name);
        }
    }
    c.env_remove("GIT_NO_LAZY_FETCH").env_remove("LANGUAGE");
    c.env("GIT_ALLOW_PROTOCOL", protocols);
    // Messages en anglais, pour les reconnaître. Aucune fenêtre ni question : l'accès est refusé.
    c.envs([("LC_ALL", "C"), ("GIT_ASKPASS", ""), ("GIT_EDITOR", "true"), ("GIT_LFS_FORCE_PROGRESS", "1")]);
    let custom_ssh = ["GIT_SSH", "GIT_SSH_COMMAND"].iter().any(|n| std::env::var_os(n).is_some());
    if !custom_ssh && git.run_or(&["config", "--get", "core.sshCommand"], 1)?.is_none() {
        // Sans cela, ssh attendrait une réponse dans le terminal d'où le Hub a été lancé.
        c.env("GIT_SSH_COMMAND", "ssh -oBatchMode=yes -oConnectTimeout=20");
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    Ok(c)
}

/// Des réglages écrits dans le dépôt peuvent lancer un programme : un projet reçu en archive
/// pourrait s'en servir. Les neutraliser changerait ce qui est envoyé ; l'opération est refusée.
pub(super) fn refuse_programs(git: &Git, access: Access, signed_in: bool) -> Result<(), Failure> {
    let out = git.run(&["config", "--show-scope", "--null", "--name-only", "--list"])?;
    let fields: Vec<&[u8]> = out.split(|b| *b == 0).collect();
    for [scope, key] in fields.as_chunks::<2>().0 {
        let key = String::from_utf8_lossy(key);
        if signed_in && matches!(*scope, b"local" | b"worktree") && diverts(&key) {
            return Err(Failure {
                kind: Kind::Other,
                error: Error::new(
                    "Ce projet contient un réglage Git qui change la connexion au serveur. Par sécurité, Git Medulla ne lui confie pas ton compte. Retire ce réglage si tu ne le connais pas.",
                    redact(&format!("réglage du dépôt : {key}"), &[]),
                ),
            });
        }
        if matches!(*scope, b"local" | b"worktree") && runs_program(&key, access) {
            return Err(Failure {
                kind: Kind::Other,
                error: Error::new(
                    "Ce projet contient un réglage Git qui lance un programme. Par sécurité, Git Medulla ne le synchronise pas. Retire ce réglage si tu ne le connais pas.",
                    redact(&format!("réglage du dépôt : {key}"), &[]),
                ),
            });
        }
    }
    Ok(())
}

/// Mandataire, certificats, adresse forcée… : le jeton pourrait partir ailleurs que chez le serveur prévu.
fn diverts(key: &str) -> bool {
    let (section, rest) = key.split_once('.').unwrap_or((key, ""));
    let name = rest.rsplit_once('.').map_or(rest, |(_, name)| name);
    match section {
        "http" | "https" => !matches!(name, "postbuffer" | "version"),
        "remote" => name.starts_with("proxy"),
        _ => false,
    }
}

fn runs_program(key: &str, access: Access) -> bool {
    // Git donne la section et le nom en minuscules ; seul le milieu garde sa casse.
    let (section, rest) = key.split_once('.').unwrap_or((key, ""));
    let (middle, name) = rest.rsplit_once('.').unwrap_or(("", rest));
    // core.sshCommand, core.alternateRefsCommand, hook.x.command, gpg.ssh.defaultKeyCommand…
    if name.ends_with("command") {
        return true;
    }
    match section {
        "core" => name == "gitproxy",
        // Un envoi peut être signé sans rien écrire dans le projet.
        "gpg" => name == "program",
        // Lancé à la place de git-lfs s'il est absent.
        "alias" => name == "lfs",
        "credential" => name == "helper",
        "remote" => matches!(name, "uploadpack" | "receivepack" | "vcs"),
        "lfs" => name == "standalonetransferagent" || middle.starts_with("customtransfer.") || middle.starts_with("extension."),
        "filter" => access == Access::Write && middle != "lfs",
        "merge" => access == Access::Write && name == "driver",
        _ => false,
    }
}

/// Git et les programmes qu'il lance (ssh, git-lfs…), à arrêter ensemble.
struct Tree {
    child: Child,
    finished: bool,
    #[cfg(windows)]
    job: Option<super::job::Job>,
}

impl Tree {
    fn new(child: Child) -> Tree {
        Tree {
            #[cfg(windows)]
            job: super::job::Job::new(&child),
            child,
            finished: false,
        }
    }

    fn stop(&mut self) {
        self.finished = true;
        #[cfg(unix)]
        {
            use rustix::process::{Pid, Signal, kill_process_group};
            /// Temps laissé à Git pour effacer ses fichiers provisoires avant l'arrêt forcé.
            const GRACE: Duration = Duration::from_secs(3);
            let group = Pid::from_child(&self.child);
            // Poliment d'abord : Git efface alors ses verrous et ses fichiers provisoires.
            let _ = kill_process_group(group, Signal::TERM);
            let end = Instant::now() + GRACE;
            while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(10));
            }
            let _ = kill_process_group(group, Signal::KILL);
        }
        #[cfg(windows)]
        if let Some(job) = &self.job {
            job.stop();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        // Erreur ou arrêt imprévu en cours de route.
        if !self.finished {
            self.stop();
        }
    }
}

/// Sépare la progression, réécrite sur la même ligne, des vrais messages.
#[derive(Default)]
struct Messages {
    line: Vec<u8>,
    text: String,
    last: Progress,
}

impl Messages {
    /// La cause d'un échec est à la fin.
    const MAX: usize = 64 * 1024;

    fn push(&mut self, bytes: &[u8], progress: &dyn Fn(Progress)) {
        for b in bytes {
            if !matches!(b, b'\r' | b'\n') {
                // Une ligne sans fin ne doit pas remplir la mémoire.
                if self.line.len() < Self::MAX {
                    self.line.push(*b);
                }
                continue;
            }
            let line = String::from_utf8_lossy(&std::mem::take(&mut self.line)).into_owned();
            match parse(&line) {
                Some(p) if p != self.last => {
                    self.last = p;
                    progress(p);
                }
                Some(_) => {}
                None => self.keep(&line),
            }
        }
    }

    fn keep(&mut self, line: &str) {
        if line.trim().is_empty() {
            return;
        }
        self.text.push_str(line.trim_end());
        self.text.push('\n');
        if self.text.len() > Self::MAX {
            // Coupé à une fin de ligne : un secret coupé en deux ne serait plus reconnu.
            let from = self.text.len() - Self::MAX / 2;
            let cut = self.text.as_bytes()[from..].iter().position(|b| *b == b'\n').map_or(self.text.len(), |i| from + i + 1);
            self.text.drain(..cut);
        }
    }

    fn finish(mut self) -> String {
        let line = std::mem::take(&mut self.line);
        self.keep(&String::from_utf8_lossy(&line));
        self.text.trim_end().to_owned()
    }
}

/// « Receiving objects:  45% (9/20), 3.20 MiB | 1.10 MiB/s »
fn parse(line: &str) -> Option<Progress> {
    let line = line.trim();
    let (label, rest) = line.strip_prefix("remote: ").unwrap_or(line).split_once(':')?;
    let step = match label {
        "Enumerating objects" | "Counting objects" | "Compressing objects" => Step::Preparing,
        "Receiving objects" | "Unpacking objects" => Step::Receiving,
        "Writing objects" => Step::Sending,
        "Resolving deltas" => Step::Assembling,
        "Updating files" | "Checking out files" | "Filtering content" => Step::Files,
        "Downloading LFS objects" => Step::ReceivingAssets,
        "Uploading LFS objects" => Step::SendingAssets,
        _ => return None,
    };
    let percent = rest.split_once('%').and_then(|(n, _)| n.trim().parse().ok()).filter(|n| *n <= 100);
    let (bytes, bytes_per_second) = match rest.split_once(" | ") {
        Some((before, rate)) => (before.rsplit(", ").next().and_then(size), rate.split("/s").next().and_then(size)),
        None => (None, None),
    };
    Some(Progress { stage: 0, step, percent, bytes, bytes_per_second })
}

/// « 3.20 MiB » (Git) ou « 3.2 MB » (LFS).
fn size(text: &str) -> Option<u64> {
    let (number, unit) = text.trim().split_once(' ')?;
    let factor = match unit {
        "bytes" | "B" => 1.0,
        "KiB" => 1024.0,
        "MiB" => 1024.0 * 1024.0,
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        _ => return None,
    };
    Some((number.parse::<f64>().ok()? * factor) as u64)
}

/// Cause d'un échec, d'après les messages de Git, de ssh et de LFS. L'ordre compte : une coupure
/// du serveur accompagne souvent la vraie raison.
fn classify(text: &str) -> Kind {
    const CAUSES: [(Kind, &[&str]); 6] = [
        (Kind::DiskFull, &["no space left on device", "disk quota exceeded", "not enough space on the disk", "disk full"]),
        (Kind::MissingLfs, &["git-lfs: command not found", "git-lfs: not found", "git-lfs: no such file", "'lfs' is not a git command", "cannot run git-lfs"]),
        (Kind::Quota, &["data quota", "lfs budget", "storage quota", "insufficient storage"]),
        (Kind::Busy, &["another git process seems to be running", "cannot lock ref"]),
        (
            Kind::Denied,
            &[
                "authentication failed",
                "authentication required",
                "could not read username",
                "could not read password",
                "permission denied (",
                "returned error: 401",
                "returned error: 403",
                "repository not found",
                "' not found",
                "does not appear to be a git repository",
                "access denied",
                "authorization error",
                "host key verification failed",
            ],
        ),
        (
            Kind::Offline,
            &[
                "could not resolve host",
                "failed to connect",
                "couldn't connect",
                "could not connect",
                "connection timed out",
                "connection refused",
                "connection reset",
                "connection closed",
                "network is unreachable",
                "no route to host",
                "name resolution",
                "no such host",
                "operation too slow",
                "operation timed out",
                "i/o timeout",
                "dial tcp",
                "recv failure",
                "unexpected eof",
                // Git LFS, coupé en pleine demande.
                "\": eof",
                "unexpected disconnect",
                "early eof",
                "hung up unexpectedly",
                // Serveur arrêté derrière son mandataire.
                "returned error: 502",
                "returned error: 503",
                "returned error: 504",
                "http 502",
                "http 503",
                "http 504",
            ],
        ),
    ];
    let text = text.to_lowercase();
    CAUSES.iter().find(|(_, signs)| signs.iter().any(|s| text.contains(s))).map_or(Kind::Other, |(kind, _)| *kind)
}

#[cfg(test)]
#[path = "operation_tests.rs"]
pub(super) mod tests;
