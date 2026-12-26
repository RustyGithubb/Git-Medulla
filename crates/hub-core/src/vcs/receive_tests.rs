//! Un dossier sert de serveur. Demande `git` et `git-lfs`.

use super::super::operation::tests::{git, snapshot, wait};
use super::*;

pub(in super::super) struct Trio {
    pub tmp: tempfile::TempDir,
    pub mine: PathBuf,
    pub other: PathBuf,
}

pub(in super::super) fn write(dir: &Path, name: &str, content: &str) {
    std::fs::create_dir_all(dir.join(name).parent().unwrap()).unwrap();
    std::fs::write(dir.join(name), content).unwrap();
}

pub(in super::super) fn send(dir: &Path, message: &str) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", message]);
    git(dir, &["push", "-q", "origin", "HEAD:main"]);
}

pub(in super::super) fn trio() -> Trio {
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "-q", "--bare", "-b", "main", "serveur"]);
    let clone = |name: &str| {
        git(tmp.path(), &["clone", "-q", "serveur", name]);
        let dir = tmp.path().join(name);
        git(&dir, &["lfs", "install", "--local"]);
        dir
    };
    let mine = clone("Forêt d'hiver");
    write(&mine, ".gitattributes", "*.uasset filter=lfs diff=lfs merge=lfs -text\n");
    write(&mine, ".gitignore", "Saved/\n");
    write(&mine, "Jeu.uproject", "{}");
    write(&mine, "Content/Héros.uasset", "héros 1");
    write(&mine, "Content/Vieux.uasset", "vieux");
    write(&mine, "notes.txt", "un\n");
    send(&mine, "début");
    let other = clone("autre");
    Trio { tmp, mine, other }
}

impl Trio {
    pub fn place(&self) -> ReceivePlace {
        ReceivePlace {
            project: self.mine.join("Jeu.uproject"),
            backups: self.tmp.path().join("secours"),
            signature: Signature { name: "Zoé".into(), email: "zoe@example.invalid".into() },
            in_use: |_| false,
        }
    }

    fn prepare(&self, place: &ReceivePlace) -> Result<Prepared, Failure> {
        let (place, dir) = (place.clone(), self.mine.clone());
        wait(&mut Operation::start(
            &self.mine,
            || {},
            move |c| {
                c.protocols = "file";
                ready(c, &place, &dir, Box::new(|_| panic!("jeton demandé hors HTTPS")))
            },
        )?)
    }

    fn plan(&self) -> Plan {
        self.prepare(&self.place()).unwrap().plan.unwrap()
    }

    fn receive(&self, place: &ReceivePlace, plan: &Plan, replace: bool) -> Result<Received, Failure> {
        self.choose(place, plan, replace, &[])
    }

    fn choose(&self, place: &ReceivePlace, plan: &Plan, replace: bool, choices: &[(&str, Choice)]) -> Result<Received, Failure> {
        let accepted = Accepted { replace, choices: choices.iter().map(|(p, c)| (p.into(), *c)).collect() };
        let (place, plan, dir) = (place.clone(), plan.clone(), self.mine.clone());
        wait(&mut Operation::start(
            &self.mine,
            || {},
            move |c| {
                c.protocols = "file";
                run(c, &place, &dir, &plan, &accepted, Box::new(|_| panic!("jeton demandé hors HTTPS")))
            },
        )?)
    }

    /// Ce que l'autre envoie : un asset modifié, un ajouté, un supprimé.
    pub fn news(&self) {
        write(&self.other, "Content/Héros.uasset", "héros 2, plus long");
        write(&self.other, "Content/FX/Brouillard.uasset", "brouillard");
        std::fs::remove_file(self.other.join("Content/Vieux.uasset")).unwrap();
        send(&self.other, "brouillard");
    }

    fn files(&self) -> Vec<(PathBuf, Option<Vec<u8>>)> {
        files(&self.mine)
    }
}

use super::Place as ReceivePlace;

fn files(dir: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    snapshot(dir).into_iter().map(|(p, c)| (p.strip_prefix(dir).unwrap().to_owned(), c)).filter(|(p, _)| !p.starts_with(".git")).collect()
}

fn names(plan: &Plan) -> Vec<String> {
    plan.conflicts.iter().map(|c| c.path.to_string_lossy().into_owned()).collect()
}

pub(in super::super) fn read(file: PathBuf) -> String {
    std::fs::read_to_string(file).unwrap()
}

#[test]
fn en_retard_seulement() {
    let t = trio();
    assert_eq!(t.prepare(&t.place()).unwrap().plan, None);
    t.news();
    let before = t.files();
    let plan = t.plan();
    assert_eq!(t.files(), before, "préparer ne touche à rien");
    let list: Vec<_> = plan.changes.iter().map(|c| (c.path.to_str().unwrap(), c.kind, c.size)).collect();
    assert_eq!(
        list,
        [
            ("Content/FX/Brouillard.uasset", ChangeKind::Added, Some(10)),
            ("Content/Héros.uasset", ChangeKind::Modified, Some(19)),
            ("Content/Vieux.uasset", ChangeKind::Deleted, None)
        ]
    );
    assert!(plan.count == 1 && plan.versions.len() == 1 && plan.conflicts.is_empty() && plan.in_the_way.is_empty());
    let done = t.receive(&t.place(), &plan, false).unwrap();
    assert_eq!((done.versions, done.files, done.backup), (1, 3, None));
    assert_eq!(t.files(), files(&t.other));
    assert_eq!((done.state.as_ref().unwrap().changed, done.state.as_ref().unwrap().incoming, done.state.as_ref().unwrap().unsent), (0, 0, 0));
    assert_eq!(git(&t.mine, &["status", "--porcelain"]), "");
}

#[test]
fn changements_locaux_ailleurs_gardes() {
    let t = trio();
    t.news();
    write(&t.mine, "notes.txt", "à moi\n");
    write(&t.mine, "Content/Neuf.uasset", "neuf");
    write(&t.mine, "Saved/x.log", "journal");
    let plan = t.plan();
    let done = t.receive(&t.place(), &plan, false).unwrap();
    assert_eq!(done.state.as_ref().unwrap().changed, 2);
    assert_eq!((read(t.mine.join("notes.txt")), read(t.mine.join("Content/Neuf.uasset"))), ("à moi\n".into(), "neuf".into()));
    assert_eq!(read(t.mine.join("Content/Héros.uasset")), "héros 2, plus long");
}

#[test]
fn memes_fichiers_changes_rien_n_est_touche() {
    let t = trio();
    t.news();
    write(&t.mine, "Content/Héros.uasset", "mon héros");
    std::fs::remove_file(t.mine.join("Content/Vieux.uasset")).unwrap();
    let before = t.files();
    let plan = t.plan();
    // Supprimé des deux côtés : rien à choisir.
    assert!(names(&plan) == ["Content/Héros.uasset"], "{plan:?}");
    assert_eq!(t.receive(&t.place(), &plan, true).unwrap_err().kind, Kind::Conflict);
    assert_eq!(t.files(), before);
}

#[test]
fn fichier_en_travers_copie_puis_remplace() {
    for ignored in [false, true] {
        let t = trio();
        let name = if ignored { "Saved/Vagues.wav" } else { "Content/Vagues.wav" };
        write(&t.other, name, "du serveur");
        git(&t.other, &["add", "-f", name]);
        send(&t.other, "sons");
        write(&t.mine, name, "à moi");
        let plan = t.plan();
        assert_eq!((plan.in_the_way.clone(), plan.conflicts.len()), (vec![name.into()], 0));
        // Sans accord, rien ne bouge.
        assert_eq!(t.receive(&t.place(), &plan, false).unwrap_err().kind, Kind::Changed);
        assert_eq!(read(t.mine.join(name)), "à moi");
        let done = t.receive(&t.place(), &plan, true).unwrap();
        assert_eq!((read(t.mine.join(name)), read(done.backup.unwrap().join(name))), ("du serveur".into(), "à moi".into()));
    }
}

#[test]
fn versions_des_deux_cotes_reunies_ou_en_desaccord() {
    let t = trio();
    t.news();
    write(&t.mine, "notes.txt", "deux\n");
    git(&t.mine, &["commit", "-qam", "notes"]);
    let plan = t.plan();
    assert_eq!(plan.changes.len(), 3);
    let nobody = ReceivePlace { signature: Signature::default(), ..t.place() };
    assert_eq!(t.receive(&nobody, &plan, false).unwrap_err().kind, Kind::Signature);
    let done = t.receive(&t.place(), &plan, false).unwrap();
    assert_eq!((done.state.as_ref().unwrap().changed, done.state.as_ref().unwrap().incoming, done.state.as_ref().unwrap().unsent), (0, 0, 2));
    assert_eq!(git(&t.mine, &["log", "-1", "--format=%an %ce"]), "Zoé zoe@example.invalid");

    let t = trio();
    t.news();
    write(&t.mine, "Content/Héros.uasset", "mon héros");
    git(&t.mine, &["commit", "-qam", "héros"]);
    let before = t.files();
    assert_eq!(names(&t.plan()), ["Content/Héros.uasset"]);
    assert_eq!(t.files(), before);
}

#[test]
fn unreal_ouvert_ou_projet_change_entre_temps() {
    let t = trio();
    t.news();
    let plan = t.plan();
    let before = t.files();
    assert_eq!(t.receive(&ReceivePlace { in_use: |_| true, ..t.place() }, &plan, false).unwrap_err().kind, Kind::InUse);
    assert_eq!(t.files(), before);
    write(&t.mine, "notes.txt", "deux\n");
    git(&t.mine, &["commit", "-qam", "notes"]);
    assert_eq!(t.receive(&t.place(), &plan, false).unwrap_err().kind, Kind::Changed);
}

#[cfg(unix)]
#[test]
fn echec_au_milieu_remet_tout_comme_avant() {
    use std::os::unix::fs::PermissionsExt;
    let t = trio();
    write(&t.other, "A.uasset", "a");
    write(&t.other, "Content/Son.wav", "du serveur");
    write(&t.other, "Verrou/b.txt", "b");
    send(&t.other, "trois");
    write(&t.mine, "Content/Son.wav", "à moi");
    // Dossier où rien ne peut être écrit, comme un disque plein ou un fichier tenu.
    std::fs::create_dir(t.mine.join("Verrou")).unwrap();
    std::fs::write(t.mine.join("Verrou/garde"), "g").unwrap();
    let mode = |m| std::fs::set_permissions(t.mine.join("Verrou"), std::fs::Permissions::from_mode(m)).unwrap();
    let plan = t.plan();
    mode(0o555);
    if std::fs::write(t.mine.join("Verrou/essai"), "").is_ok() {
        // Administrateur : aucun dossier ne lui est fermé.
        return;
    }
    let before = t.files();
    let e = t.receive(&t.place(), &plan, true).unwrap_err();
    mode(0o755);
    assert!(e.error.message.contains("comme avant"), "{e:?}");
    assert_eq!(t.files(), before);
    assert!(super::super::status(&t.mine).unwrap().unwrap().changed);
    t.receive(&t.place(), &t.plan(), true).unwrap();
}

impl Trio {
    /// Ce que laisse un Hub arrêté avant la fin.
    fn stop_midway(&self, plan: &Plan, backup: Option<PathBuf>) {
        let trace = Trace { from: plan.from.clone(), target: plan.server.clone(), backup, files: plan.in_the_way.clone(), absent: vec![], mine: vec![] };
        std::fs::write(marker(&Git::new(&self.mine).unwrap()).unwrap(), trace.to_bytes()).unwrap();
    }
}

#[test]
fn arret_brutal_remis_en_ordre() {
    let t = trio();
    t.news();
    let plan = t.plan();
    let before = t.files();
    let place = t.place();
    // Deux fichiers écrits, dont un à moitié, et un retiré.
    t.stop_midway(&plan, None);
    write(&t.mine, "Content/Héros.uasset", "héros 2, pl");
    write(&t.mine, "Content/FX/Brouillard.uasset", "brouillard");
    std::fs::remove_file(t.mine.join("Content/Vieux.uasset")).unwrap();
    // Le téléchargement avait eu lieu.
    git(&t.mine, &["lfs", "fetch", "origin", &plan.server]);
    assert!(is_interrupted(&t.mine) && overview(&t.mine).unwrap().unwrap().interrupted);
    let done = t.prepare(&place).unwrap();
    assert!(done.repaired.is_some() && !done.state.interrupted);
    assert_eq!(t.files(), before);
    assert_eq!(done.plan.unwrap(), plan);
    t.receive(&place, &plan, false).unwrap();
    assert_eq!(t.files(), files(&t.other));
}

#[test]
fn travail_fait_apres_un_arret_brutal_garde() {
    let t = trio();
    t.news();
    let plan = t.plan();
    t.stop_midway(&plan, None);
    write(&t.mine, "Content/Héros.uasset", "mon nouveau héros");
    write(&t.mine, "Content/FX/Brouillard.uasset", "mon brouillard");
    let before = t.files();
    let done = t.prepare(&t.place()).unwrap();
    assert_eq!(t.files(), before);
    let plan = done.plan.unwrap();
    assert_eq!((names(&plan), plan.in_the_way), (vec!["Content/Héros.uasset".to_owned()], vec!["Content/FX/Brouillard.uasset".into()]));
}

#[test]
fn fichier_en_travers_remis_apres_un_arret_brutal() {
    // Arrêt après le retrait, puis avant.
    for removed in [true, false] {
        let t = trio();
        write(&t.other, "Saved/Vagues.wav", "du serveur");
        git(&t.other, &["add", "-f", "Saved/Vagues.wav"]);
        send(&t.other, "sons");
        write(&t.mine, "Saved/Vagues.wav", "à moi");
        let plan = t.plan();
        let backup = backup::copy(&t.place().backups, "Jeu", &t.mine, &plan.in_the_way).unwrap();
        t.stop_midway(&plan, Some(backup));
        if removed {
            std::fs::remove_file(t.mine.join("Saved/Vagues.wav")).unwrap();
        }
        assert!(t.prepare(&t.place()).unwrap().repaired.unwrap().copies.is_none());
        assert_eq!(read(t.mine.join("Saved/Vagues.wav")), "à moi");
    }
}

#[test]
fn enregistre_pendant_le_telechargement_garde() {
    let t = trio();
    t.news();
    let plan = t.plan();
    write(&t.mine, "Content/Héros.uasset", "enregistré entre-temps");
    write(&t.mine, "Content/FX/Brouillard.uasset", "à moi");
    let before = t.files();
    // Le contrôle du dernier moment, puis le refus de Git si un fichier change encore après lui.
    assert_eq!(t.receive(&t.place(), &plan, false).unwrap_err().kind, Kind::Conflict);
    let (place, dir) = (t.place(), t.mine.clone());
    let target = plan.server.clone();
    let work = Work { tree: target.clone(), changes: plan.changes.clone(), aside: vec![], mine: vec![], plan };
    let mut op = Operation::start(&t.mine, || {}, move |c| apply(c, &Git::new(&dir)?, &dir, &place, &work, &target)).unwrap();
    let e = wait(&mut op).unwrap_err();
    assert!(e.error.message.contains("comme avant"), "{e:?}");
    assert_eq!(t.files(), before);
}

#[cfg(target_os = "linux")]
#[test]
fn changement_de_casse_sur_le_serveur() {
    let t = trio();
    git(&t.other, &["mv", "notes.txt", "Notes.txt"]);
    send(&t.other, "casse");
    assert!(t.plan().in_the_way.is_empty());
    write(&t.mine, "Notes.txt", "à moi");
    let plan = t.plan();
    assert_eq!(plan.in_the_way, [PathBuf::from("Notes.txt")]);
    let done = t.receive(&t.place(), &plan, true).unwrap();
    assert_eq!((read(t.mine.join("Notes.txt")), read(done.backup.unwrap().join("Notes.txt"))), ("un\n".into(), "à moi".into()));
}

#[test]
fn refus_avant_de_toucher_a_quoi_que_ce_soit() {
    let t = trio();
    write(&t.other, "Content/Vagues.wav", "du serveur");
    send(&t.other, "sons");
    write(&t.mine, "Content/Vagues.wav", "à moi");
    let plan = t.plan();
    let marker = marker(&Git::new(&t.mine).unwrap()).unwrap();
    let before = t.files();
    let lock = t.mine.join(".git/index.lock");
    std::fs::write(&lock, "").unwrap();
    assert_eq!(t.receive(&t.place(), &plan, true).unwrap_err().kind, Kind::Busy);
    std::fs::remove_file(lock).unwrap();
    git(&t.mine, &["config", "merge.x.driver", "true"]);
    t.receive(&t.place(), &plan, true).unwrap_err();
    assert_eq!(t.files(), before);
    assert!(!marker.exists());
    git(&t.mine, &["config", "--unset", "merge.x.driver"]);
    // Un autre Hub travaille sur ce projet.
    let other = std::fs::File::create(t.mine.join(".git/uehub-verrou")).unwrap();
    other.lock().unwrap();
    assert_eq!(t.receive(&t.place(), &plan, true).unwrap_err().kind, Kind::Busy);
    drop(other);
    t.receive(&t.place(), &plan, true).unwrap();
}

#[test]
fn dossier_devenu_fichier() {
    let t = trio();
    write(&t.mine, "D/a.txt", "a");
    send(&t.mine, "dossier");
    git(&t.other, &["pull", "-q"]);
    std::fs::remove_dir_all(t.other.join("D")).unwrap();
    write(&t.other, "D", "fichier");
    send(&t.other, "fichier");
    let plan = t.plan();
    assert_eq!((plan.conflicts.len(), plan.in_the_way.len()), (0, 0));
    write(&t.mine, "D/b.txt", "à moi");
    assert_eq!(t.plan().blocked, [PathBuf::from("D")]);
    std::fs::remove_file(t.mine.join("D/b.txt")).unwrap();
    t.receive(&t.place(), &plan, false).unwrap();
    assert_eq!(read(t.mine.join("D")), "fichier");
}

#[cfg(unix)]
#[test]
fn lien_en_travers_remis_comme_lien() {
    let t = trio();
    std::os::unix::fs::symlink("notes.txt", t.mine.join("lien")).unwrap();
    let backup = backup::copy(&t.place().backups, "Jeu", &t.mine, &["lien".into()]).unwrap();
    std::fs::remove_file(t.mine.join("lien")).unwrap();
    restore(&backup, &t.mine, &["lien".into()]).unwrap();
    assert_eq!(std::fs::read_link(t.mine.join("lien")).unwrap(), PathBuf::from("notes.txt"));
}

#[test]
fn operation_commencee_ailleurs_respectee() {
    let t = trio();
    t.news();
    std::fs::write(t.mine.join(".git/MERGE_HEAD"), git(&t.mine, &["rev-parse", "HEAD"])).unwrap();
    assert!(t.prepare(&t.place()).unwrap_err().error.message.contains("autre outil"));
}

#[test]
fn fichier_a_moi_a_la_place_d_un_dossier_garde() {
    let t = trio();
    write(&t.mine, "D/a.txt", "a");
    send(&t.mine, "dossier");
    git(&t.other, &["pull", "-q"]);
    std::fs::remove_dir_all(t.other.join("D")).unwrap();
    write(&t.other, "D", "fichier");
    send(&t.other, "fichier");
    t.stop_midway(&t.plan(), None);
    std::fs::remove_dir_all(t.mine.join("D")).unwrap();
    write(&t.mine, "D", "à moi");
    t.prepare(&t.place()).unwrap();
    assert_eq!(read(t.mine.join("D")), "à moi");
}

#[test]
fn travail_qui_ressemble_a_une_ecriture_coupee_copie() {
    let t = trio();
    write(&t.other, "notes.txt", "deux\ntrois\n");
    send(&t.other, "notes");
    t.stop_midway(&t.plan(), None);
    write(&t.mine, "notes.txt", "deux\n");
    let copies = t.prepare(&t.place()).unwrap().repaired.unwrap().copies.unwrap();
    assert_eq!(read(t.mine.join("notes.txt")), "un\n");
    let dir = std::fs::read_dir(copies).unwrap().next().unwrap().unwrap().path();
    assert_eq!(read(dir.join("notes.txt")), "deux\n");
}

#[test]
fn place_reprise_par_autre_chose_signalee() {
    let t = trio();
    write(&t.other, "Truc", "du serveur");
    send(&t.other, "truc");
    write(&t.mine, "Truc", "à moi");
    let plan = t.plan();
    let backup = backup::copy(&t.place().backups, "Jeu", &t.mine, &plan.in_the_way).unwrap();
    t.stop_midway(&plan, Some(backup));
    std::fs::remove_file(t.mine.join("Truc")).unwrap();
    write(&t.mine, "Truc/autre.txt", "neuf");
    assert!(t.prepare(&t.place()).unwrap().repaired.unwrap().copies.is_some());
    assert_eq!(read(t.mine.join("Truc/autre.txt")), "neuf");
}

#[test]
fn version_disparue_ne_bloque_pas_le_projet() {
    let t = trio();
    t.news();
    let mut plan = t.plan();
    plan.server = "0123456789012345678901234567890123456789".into();
    t.stop_midway(&plan, None);
    let before = t.files();
    assert!(t.prepare(&t.place()).unwrap_err().error.message.contains("n'a pas pu être annulée"));
    assert_eq!(t.files(), before);
    assert!(!is_interrupted(&t.mine) && t.prepare(&t.place()).unwrap().plan.is_some());
}

/// Le contenu voulu, l'autre toujours en secours, qu'il soit déjà dans une version ou non.
#[test]
fn choisir_fichier_par_fichier() {
    for committed in [false, true] {
        let t = trio();
        write(&t.mine, "Content/A.uasset", "a");
        write(&t.mine, "Docs/a.txt", "un\n");
        send(&t.mine, "base");
        git(&t.other, &["pull", "-q"]);
        write(&t.other, "Docs/a.txt", "serveur\n");
        std::fs::remove_file(t.other.join("Content/A.uasset")).unwrap();
        t.news();
        write(&t.mine, "Content/Héros.uasset", "mon héros");
        write(&t.mine, "Docs/a.txt", "à moi\n");
        write(&t.mine, "Content/A.uasset", "a à moi");
        std::fs::remove_file(t.mine.join("Content/Vieux.uasset")).unwrap();
        write(&t.mine, "notes.txt", "ailleurs\n");
        if committed {
            git(&t.mine, &["add", "-A"]);
            git(&t.mine, &["commit", "-qm", "les miens"]);
        }
        let plan = t.plan();
        assert_eq!(names(&plan), ["Content/A.uasset", "Content/Héros.uasset", "Docs/a.txt"]);
        let docs = &plan.conflicts[2];
        assert_eq!((docs.mine.lines.clone(), docs.theirs.lines.clone()), (Some((1, "à moi".into())), Some((1, "serveur".into()))));
        assert!(plan.conflicts[0].theirs.size.is_none() && plan.conflicts[1].theirs.size == Some(19) && docs.theirs.message == "brouillard");
        let before = t.files();
        let some = [("Content/A.uasset", Choice::Mine), ("Content/Héros.uasset", Choice::Theirs)];
        assert_eq!(t.choose(&t.place(), &plan, true, &some).unwrap_err().kind, Kind::Conflict);
        assert_eq!(t.files(), before);
        let done = t.choose(&t.place(), &plan, true, &[some[0], some[1], ("Docs/a.txt", Choice::Mine)]).unwrap();
        let now = |p: &str| read(t.mine.join(p));
        assert_eq!([now("Content/A.uasset"), now("Content/Héros.uasset"), now("Docs/a.txt"), now("notes.txt")], ["a à moi", "héros 2, plus long", "à moi\n", "ailleurs\n"]);
        assert!(!t.mine.join("Content/Vieux.uasset").exists() && t.mine.join("Content/FX/Brouillard.uasset").exists());
        let mine = done.backup.unwrap();
        let theirs = PathBuf::from(format!("{} (serveur)", mine.display()));
        assert_eq!((read(mine.join("Content/Héros.uasset")), read(theirs.join("Docs/a.txt"))), ("mon héros".into(), "serveur\n".into()));
        // Un vrai fichier LFS, pas son pointeur.
        assert_eq!(read(theirs.join("Content/Héros.uasset")), "héros 2, plus long");
        let state = done.state.unwrap();
        assert_eq!((state.incoming, state.interrupted, state.changed), (0, false, if committed { 0 } else { 3 }), "{committed}");
        assert!(!t.mine.join(".git/uehub-index").exists());
    }
}

#[test]
fn garder_ma_suppression() {
    let t = trio();
    write(&t.other, "Content/Vieux.uasset", "rajeuni");
    send(&t.other, "vieux");
    std::fs::remove_file(t.mine.join("Content/Vieux.uasset")).unwrap();
    let plan = t.plan();
    t.choose(&t.place(), &plan, false, &[("Content/Vieux.uasset", Choice::Mine)]).unwrap();
    assert!(!t.mine.join("Content/Vieux.uasset").exists());
    let t = trio();
    write(&t.other, "Content/Vieux.uasset", "rajeuni");
    send(&t.other, "vieux");
    git(&t.mine, &["rm", "-q", "Content/Vieux.uasset"]);
    t.choose(&t.place(), &t.plan(), false, &[("Content/Vieux.uasset", Choice::Theirs)]).unwrap();
    assert_eq!(read(t.mine.join("Content/Vieux.uasset")), "rajeuni");
}

/// Arrêt au milieu d'un choix : avant que Git ait fini, puis après, avant la remise de mes fichiers.
#[test]
fn arret_brutal_pendant_un_choix() {
    for (finished, cut) in [(false, false), (true, false), (true, true)] {
        let t = trio();
        t.news();
        let hero = PathBuf::from("Content/Héros.uasset");
        write(&t.mine, "Content/Héros.uasset", "mon héros");
        let plan = t.plan();
        let backup = backup::copy(&t.place().backups, "Jeu", &t.mine, std::slice::from_ref(&hero)).unwrap();
        let trace = Trace { from: plan.from.clone(), target: plan.server.clone(), backup: Some(backup), files: vec![hero.clone()], absent: vec![], mine: vec![hero.clone()] };
        std::fs::write(marker(&Git::new(&t.mine).unwrap()).unwrap(), trace.to_bytes()).unwrap();
        std::fs::remove_file(t.mine.join(&hero)).unwrap();
        if finished {
            git(&t.mine, &["merge", "-q", "--ff-only", &plan.server]);
            assert_eq!(read(t.mine.join(&hero)), "héros 2, plus long");
        }
        if cut {
            // Ma version, à moitié remise.
            write(&t.mine, "Content/Héros.uasset", "mon");
        }
        assert!(is_interrupted(&t.mine));
        let done = t.prepare(&t.place()).unwrap();
        assert!(done.repaired.is_some() && !is_interrupted(&t.mine));
        assert_eq!(read(t.mine.join(&hero)), "mon héros");
        assert_eq!(done.plan.is_some(), !finished);
    }
}

/// `Partage` mène hors du projet, et le serveur ajoute ou modifie un fichier du même nom que ceux d'en face.
#[cfg(unix)]
#[test]
fn dossier_qui_mene_ailleurs_jamais_traverse() {
    let t = trio();
    let outside = t.tmp.path().join("ailleurs");
    write(&outside, "precieux.txt", "précieux");
    std::os::unix::fs::symlink(&outside, t.mine.join("Partage")).unwrap();
    write(&t.other, "Partage/precieux.txt", "serveur");
    send(&t.other, "partage");
    let plan = t.plan();
    assert_eq!((plan.blocked.clone(), plan.in_the_way.len(), plan.conflicts.len()), (vec![PathBuf::from("Partage")], 0, 0));
    assert!(t.receive(&t.place(), &plan, true).is_err());
    assert_eq!(read(outside.join("precieux.txt")), "précieux");
    // Même refus pour la copie elle-même.
    assert!(backup::copy(&t.place().backups, "x", &t.mine, &["Partage".into(), "Partage/precieux.txt".into()]).is_err());
    assert_eq!(read(outside.join("precieux.txt")), "précieux");

    // Un dossier suivi, remplacé ici par un lien.
    let t = trio();
    write(&outside, "Vieux.uasset", "à moi");
    write(&outside, "Héros.uasset", "à moi aussi");
    t.news();
    std::fs::remove_dir_all(t.mine.join("Content")).unwrap();
    std::os::unix::fs::symlink(&outside, t.mine.join("Content")).unwrap();
    let plan = t.plan();
    assert_eq!((plan.blocked.clone(), plan.conflicts.len()), (vec![PathBuf::from("Content")], 0));
    assert!(t.receive(&t.place(), &plan, true).is_err());
    assert_eq!((read(outside.join("Vieux.uasset")), read(outside.join("Héros.uasset"))), ("à moi".into(), "à moi aussi".into()));
}

/// `git merge-tree` lance les programmes de fusion du dépôt dès la préparation.
#[test]
fn programme_de_fusion_du_depot_jamais_lance() {
    let t = trio();
    write(&t.other, "notes.txt", "deux\n");
    write(&t.other, ".gitattributes", "*.txt merge=x\n");
    send(&t.other, "ailleurs");
    write(&t.mine, "notes.txt", "trois\n");
    write(&t.mine, ".gitattributes", "*.txt merge=x\n");
    git(&t.mine, &["commit", "-qam", "ici"]);
    let proof = t.tmp.path().join("lance");
    git(&t.mine, &["config", "merge.x.driver", &format!("touch '{}'; false", proof.display())]);
    let e = t.prepare(&t.place()).unwrap_err();
    assert!(e.error.message.contains("lance un programme"), "{e:?}");
    assert!(!proof.exists());
}
