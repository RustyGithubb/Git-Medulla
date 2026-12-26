//! Un dossier sert de serveur. Demande `git` et `git-lfs`.

use super::super::operation::tests::{git, wait};
use super::super::receive::tests::{Trio, read, send as publish, trio, write};
use super::*;

impl Trio {
    fn look(&self) -> Ready {
        let (place, dir) = (self.place(), self.mine.clone());
        let mut op = Operation::start(
            &self.mine,
            || {},
            move |c| {
                c.protocols = "file";
                look(c, &place, &dir, Box::new(|_| panic!("jeton demandé hors HTTPS")))
            },
        );
        wait(op.as_mut().unwrap()).unwrap()
    }

    fn send(&self, files: &[&str], message: &str) -> Result<Sent, Failure> {
        self.send_as(self.place(), files, message)
    }

    fn send_as(&self, place: Place, files: &[&str], message: &str) -> Result<Sent, Failure> {
        let order = Order { files: files.iter().map(PathBuf::from).collect(), message: message.into() };
        let dir = self.mine.clone();
        wait(&mut Operation::start(
            &self.mine,
            || {},
            move |c| {
                c.protocols = "file";
                run(c, &place, &dir, &order, Box::new(|_| panic!("jeton demandé hors HTTPS")))
            },
        )?)
    }
}

#[test]
fn liste_des_changements() {
    let t = trio();
    write(&t.mine, "Content/Héros.uasset", "héros 2");
    write(&t.mine, "Content/Été/Neuf.uasset", "neuf");
    write(&t.mine, "Saved/x.log", "ignoré");
    std::fs::remove_file(t.mine.join("Content/Vieux.uasset")).unwrap();
    // Préparé dans un autre outil, puis modifié encore.
    write(&t.mine, "prep.txt", "a");
    git(&t.mine, &["add", "prep.txt"]);
    // Même contenu, autre date : pas un changement.
    write(&t.mine, "notes.txt", "un\n");
    let list = t.look().files;
    let got: Vec<_> = list.iter().map(|f| (f.path.to_str().unwrap(), f.kind, f.size)).collect();
    assert_eq!(
        got,
        [
            ("Content/Héros.uasset", ChangeKind::Modified, Some(8)),
            ("Content/Vieux.uasset", ChangeKind::Deleted, None),
            ("Content/Été/Neuf.uasset", ChangeKind::Added, Some(4)),
            ("prep.txt", ChangeKind::Added, Some(1)),
        ]
    );
}

#[test]
fn cycle_complet_a_l_octet() {
    let t = trio();
    let data: Vec<u8> = (0..200_000u32).map(|n| (n.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    std::fs::write(t.mine.join("Content/Gros.uasset"), &data).unwrap();
    std::fs::remove_file(t.mine.join("Content/Vieux.uasset")).unwrap();
    write(&t.mine, "notes.txt", "reste ici\n");
    let sent = t.send(&["Content/Gros.uasset", "Content/Vieux.uasset"], "Gros asset\n\nDétail").unwrap();
    let state = sent.state.unwrap();
    assert_eq!((sent.files, state.unsent, state.incoming, state.changed), (2, 0, 0, 1));
    // Seul le fichier non choisi reste changé, et rien n'est préparé en douce.
    assert_eq!(git(&t.mine, &["status", "--porcelain"]), "M notes.txt");
    git(&t.other, &["pull", "-q"]);
    assert_eq!(std::fs::read(t.other.join("Content/Gros.uasset")).unwrap(), data);
    assert!(!t.other.join("Content/Vieux.uasset").exists());
    assert_eq!(read(t.other.join("notes.txt")), "un\n");
    // Enregistré par LFS, signé et décrit.
    assert!(git(&t.other, &["cat-file", "-p", "HEAD:Content/Gros.uasset"]).starts_with("version https://git-lfs"));
    assert_eq!(git(&t.other, &["log", "-1", "--format=%an|%s|%b"]).trim(), "Zoé|Gros asset|Détail");
}

#[test]
fn nouveautes_recuperees_avant_d_envoyer() {
    let t = trio();
    t.news();
    write(&t.mine, "notes.txt", "deux\n");
    let sent = t.send(&["notes.txt"], "notes").unwrap();
    assert_eq!((sent.received, sent.state.unwrap().unsent), (1, 0));
    assert_eq!(read(t.mine.join("Content/Héros.uasset")), "héros 2, plus long");
    git(&t.other, &["pull", "-q"]);
    assert_eq!(read(t.other.join("notes.txt")), "deux\n");
}

#[test]
fn meme_fichier_des_deux_cotes_rien_ne_part() {
    let t = trio();
    t.news();
    write(&t.mine, "Content/Héros.uasset", "mon héros");
    let before = git(&t.mine, &["rev-parse", "HEAD"]);
    assert_eq!(t.send(&["Content/Héros.uasset"], "héros").unwrap_err().kind, Kind::Conflict);
    assert_eq!((git(&t.mine, &["rev-parse", "HEAD"]), read(t.mine.join("Content/Héros.uasset"))), (before, "mon héros".into()));
}

#[test]
fn refus_avant_d_enregistrer() {
    let t = trio();
    write(&t.mine, "notes.txt", "deux\n");
    let head = git(&t.mine, &["rev-parse", "HEAD"]);
    assert!(t.send(&["notes.txt"], "  ").is_err());
    let nobody = Place { signature: Default::default(), ..t.place() };
    assert_eq!(t.send_as(nobody, &["notes.txt"], "x").unwrap_err().kind, Kind::Signature);
    assert_eq!(t.send(&["absent.txt"], "x").unwrap_err().kind, Kind::Changed);
    write(&t.mine, ".gitattributes", "*.uasset filter=lfs diff=lfs merge=lfs -text\n*.wav filter=lfs diff=lfs merge=lfs -text\n");
    assert!(t.send(&["notes.txt"], "x").unwrap_err().error.message.contains(".gitattributes"));
    // Trop lourd sans LFS, accepté avec.
    let big = std::fs::File::create(t.mine.join("Film.mov")).unwrap();
    big.set_len(HEAVY + 1).unwrap();
    std::fs::File::create(t.mine.join("Son.wav")).unwrap().set_len(HEAVY + 1).unwrap();
    let list = t.look().files;
    let heavy: Vec<_> = list.iter().filter(|f| f.heavy).map(|f| f.path.to_str().unwrap()).collect();
    assert_eq!(heavy, ["Film.mov"]);
    assert!(t.send(&["Film.mov", ".gitattributes"], "x").unwrap_err().error.message.contains("trop lourd"));
    assert_eq!(git(&t.mine, &["rev-parse", "HEAD"]), head);
}

#[test]
fn echec_de_l_envoi_garde_la_version() {
    let t = trio();
    write(&t.mine, "notes.txt", "deux\n");
    // Le serveur refuse tout envoi, comme s'il avait changé entre-temps.
    let hook = t.tmp.path().join("serveur/hooks/pre-receive");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let e = t.send(&["notes.txt"], "notes").unwrap_err();
    assert!(e.error.message.contains("prête sur cette machine"), "{e:?}");
    let ready = t.look();
    assert_eq!((ready.files.len(), ready.state.unsent), (0, 1));
    std::fs::remove_file(hook).unwrap();
    // Renvoyée sans rien choisir.
    assert_eq!(t.send(&[], "").unwrap().state.unwrap().unsent, 0);
    git(&t.other, &["pull", "-q"]);
    assert_eq!(read(t.other.join("notes.txt")), "deux\n");
}

#[test]
fn serveur_change_pendant_l_envoi_rien_n_est_force() {
    let t = trio();
    write(&t.mine, "notes.txt", "deux\n");
    git(&t.mine, &["commit", "-qam", "notes"]);
    write(&t.other, "autre.txt", "b");
    publish(&t.other, "autre");
    let theirs = git(&t.other, &["rev-parse", "HEAD"]);
    let dir = t.mine.clone();
    // Directement l'envoi, sans la vérification qui le précède.
    let mut op = Operation::start(
        &t.mine,
        || {},
        move |c| {
            c.protocols = "file";
            push(c, &Git::new(&dir)?, &dir, "origin", "refs/heads/main")
        },
    )
    .unwrap();
    assert_eq!(wait(&mut op).unwrap_err().kind, Kind::Changed);
    assert_eq!(git(&t.tmp.path().join("serveur"), &["rev-parse", "main"]), theirs);
}

#[test]
fn ce_qui_est_prepare_ailleurs_reste_prepare() {
    let t = trio();
    write(&t.mine, "Content/Héros.uasset", "héros 2");
    git(&t.mine, &["add", "Content/Héros.uasset"]);
    write(&t.mine, "[a]b.txt", "nom bizarre");
    write(&t.mine, "ab.txt", "pas choisi");
    t.send(&["[a]b.txt"], "un seul").unwrap();
    assert_eq!(git(&t.mine, &["show", "--name-only", "--format=", "HEAD"]).trim(), "[a]b.txt");
    let left = git(&t.mine, &["-c", "core.quotePath=false", "status", "--porcelain"]);
    assert!(left.contains("M  Content/Héros.uasset") || left.starts_with("M  Content"), "{left}");
    assert!(left.contains("?? ab.txt"), "{left}");
}
