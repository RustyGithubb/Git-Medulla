//! Un dossier sert de serveur. Demande `git` et `git-lfs`.

use super::super::operation::tests::{git, wait};
use super::super::receive::tests::{Trio, read, send, trio, write};
use super::*;

impl Trio {
    fn branch(&self, work: impl FnOnce(&mut Context, &Place, &Path) -> Result<Option<Overview>, Failure> + Send + 'static) -> Result<Overview, Failure> {
        let (place, dir) = (self.place(), self.mine.clone());
        let mut op = Operation::start(
            &self.mine,
            || {},
            move |c| {
                c.protocols = "file";
                work(c, &place, &dir)
            },
        )?;
        wait(&mut op).map(Option::unwrap)
    }

    fn new_branch(&self, name: &'static str) -> Result<Overview, Failure> {
        self.branch(move |c, _, dir| create(c, dir, name))
    }

    fn go(&self, name: &'static str) -> Result<Overview, Failure> {
        self.branch(move |c, place, dir| switch(c, place, dir, name, Box::new(|_| panic!("jeton demandé hors HTTPS"))))
    }

    /// L'autre envoie une branche avec un asset changé, un ajouté, un supprimé.
    fn theirs(&self) {
        git(&self.other, &["switch", "-qc", "ambiance"]);
        write(&self.other, "Content/Héros.uasset", "héros de nuit");
        write(&self.other, "Content/Lune.uasset", "lune");
        std::fs::remove_file(self.other.join("Content/Vieux.uasset")).unwrap();
        git(&self.other, &["add", "-A"]);
        git(&self.other, &["commit", "-qm", "nuit"]);
        git(&self.other, &["push", "-qu", "origin", "ambiance"]);
        git(&self.mine, &["fetch", "-q"]);
    }
}

fn names(o: &Overview) -> Vec<(&str, bool, bool, bool)> {
    o.branches.iter().map(|b| (b.name.as_str(), b.here, b.server, b.current)).collect()
}

#[test]
fn creer_garde_les_changements_en_cours() {
    let t = trio();
    write(&t.mine, "notes.txt", "à moi");
    write(&t.mine, "Content/Neuf.uasset", "neuf");
    let o = t.new_branch(" Port de nuit ").unwrap();
    assert_eq!((o.branch(), o.changed), (Some("Port-de-nuit"), 2));
    assert_eq!(names(&o), [("Port-de-nuit", true, false, true), ("main", true, true, false)]);
    assert_eq!(read(t.mine.join("notes.txt")), "à moi");
    for bad in ["", " ", "-x", "a..b", "HEAD", "main", "MAIN", "main/x", "port-de-nuit", "a~b"] {
        assert!(t.new_branch(bad).is_err(), "{bad}");
    }
    assert_eq!(git(&t.mine, &["symbolic-ref", "--short", "HEAD"]).trim(), "Port-de-nuit");
}

#[test]
fn aller_sur_une_branche_du_serveur_et_revenir() {
    let t = trio();
    t.theirs();
    let o = t.go("ambiance").unwrap();
    assert_eq!((o.branch(), o.changed, o.compared, o.incoming), (Some("ambiance"), 0, true, 0));
    assert_eq!((read(t.mine.join("Content/Héros.uasset")), read(t.mine.join("Content/Lune.uasset"))), ("héros de nuit".into(), "lune".into()));
    assert!(!t.mine.join("Content/Vieux.uasset").exists());
    assert_eq!(git(&t.mine, &["status", "--porcelain"]), "");
    let o = t.go("main").unwrap();
    assert_eq!((o.branch(), o.changed), (Some("main"), 0));
    assert_eq!((read(t.mine.join("Content/Héros.uasset")), read(t.mine.join("Content/Vieux.uasset"))), ("héros 1".into(), "vieux".into()));
    assert!(!t.mine.join("Content/Lune.uasset").exists() && !receive::is_interrupted(&t.mine));
    assert!(t.go("absente").is_err());
}

#[test]
fn rien_d_ici_n_est_ecrase() {
    let t = trio();
    // Suivi là-bas, ignoré ici.
    git(&t.other, &["switch", "-qc", "ambiance"]);
    write(&t.other, "Saved/reglage.txt", "du serveur");
    git(&t.other, &["add", "-f", "Saved/reglage.txt"]);
    git(&t.other, &["commit", "-qm", "réglage"]);
    git(&t.other, &["push", "-q", "origin", "ambiance"]);
    git(&t.mine, &["fetch", "-q"]);
    write(&t.mine, "Saved/reglage.txt", "à moi");
    assert!(t.go("ambiance").unwrap_err().error.message.contains("reglage.txt"));
    assert_eq!(read(t.mine.join("Saved/reglage.txt")), "à moi");
    std::fs::remove_file(t.mine.join("Saved/reglage.txt")).unwrap();

    // Modifié, ou jamais envoyé.
    for name in ["notes.txt", "Content/Neuf.uasset"] {
        let before = std::fs::read(t.mine.join(name)).ok();
        write(&t.mine, name, "en cours");
        assert!(t.go("ambiance").unwrap_err().error.message.contains("changements en cours"));
        assert_eq!(read(t.mine.join(name)), "en cours");
        match before {
            Some(b) => std::fs::write(t.mine.join(name), b).unwrap(),
            None => std::fs::remove_file(t.mine.join(name)).unwrap(),
        }
    }
    // Unreal ouvert.
    let e = t.branch(|c, place, dir| switch(c, &Place { in_use: |_| true, ..place.clone() }, dir, "ambiance", Box::new(|_| Ok(None)))).unwrap_err();
    assert_eq!(e.kind, Kind::InUse);
    // Version que seule la position ouverte retient.
    git(&t.mine, &["switch", "-q", "--detach"]);
    git(&t.mine, &["commit", "-q", "--allow-empty", "-m", "à part"]);
    assert!(t.go("main").unwrap_err().error.message.contains("aucune branche"));
    assert_eq!(t.new_branch("a-part").unwrap().branch(), Some("a-part"));
    assert_eq!(t.go("main").unwrap().branch(), Some("main"));
}

#[test]
fn arret_au_milieu_remis_en_ordre_par_recuperer() {
    let t = trio();
    t.theirs();
    // Comme si la machine s'était éteinte après deux fichiers.
    let g = Git::new(&t.mine).unwrap();
    let (from, to) = (receive::version(&g, "HEAD").unwrap().unwrap(), receive::version(&g, "refs/remotes/origin/ambiance").unwrap().unwrap());
    git(&t.mine, &["update-ref", KEPT, &to]);
    std::fs::write(receive::marker(&g).unwrap(), Trace::between(&from, &to).to_bytes()).unwrap();
    write(&t.mine, "Content/Héros.uasset", "héros de nuit");
    write(&t.mine, "Content/Lune.uasset", "lune");
    assert!(receive::is_interrupted(&t.mine));
    assert!(t.go("ambiance").is_err() && t.new_branch("autre").is_err());
    git(&t.mine, &["lfs", "fetch", "origin", &to]);
    let state = t.branch(|c, place, dir| receive::ready(c, place, dir, Box::new(|_| Ok(None))).map(|p| Some(p.state))).unwrap();
    assert_eq!((state.branch(), state.changed, state.interrupted), (Some("main"), 0, false));
    assert_eq!(read(t.mine.join("Content/Héros.uasset")), "héros 1");
    assert!(!t.mine.join("Content/Lune.uasset").exists());
}

#[test]
fn envoyer_cree_la_branche_sur_le_serveur() {
    let t = trio();
    t.new_branch("port").unwrap();
    write(&t.mine, "notes.txt", "port");
    git(&t.mine, &["commit", "-qam", "port"]);
    let o = overview(&t.mine).unwrap().unwrap();
    assert_eq!((o.unsent, o.compared, o.incoming), (1, false, 0));
    // Les nouveautés d'une autre branche ne sont pas pour celle-ci.
    write(&t.other, "notes.txt", "ailleurs");
    send(&t.other, "ailleurs");
    git(&t.mine, &["fetch", "-q"]);
    assert_eq!(overview(&t.mine).unwrap().unwrap().incoming, 0);
}

/// Git réussit en laissant l'ancien fichier : le Hub doit revenir en arrière, pas annoncer une réussite.
#[cfg(unix)]
#[test]
fn fichier_impossible_a_remplacer_annule_tout() {
    use std::os::unix::fs::PermissionsExt;
    let lock = |dir: &Path, mode| std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
    for kind in ["modifié", "supprimé"] {
        let t = trio();
        write(&t.mine, "Content/Bloqué/a.txt", "un");
        send(&t.mine, "bloqué");
        git(&t.other, &["pull", "-q", "origin", "main"]);
        git(&t.other, &["switch", "-qc", "ambiance"]);
        write(&t.other, "notes.txt", "deux");
        match kind {
            "modifié" => write(&t.other, "Content/Bloqué/a.txt", "deux"),
            _ => std::fs::remove_file(t.other.join("Content/Bloqué/a.txt")).unwrap(),
        }
        git(&t.other, &["add", "-A"]);
        git(&t.other, &["commit", "-qm", "deux"]);
        git(&t.other, &["push", "-q", "origin", "ambiance"]);
        git(&t.mine, &["fetch", "-q"]);
        let dir = t.mine.join("Content/Bloqué");
        lock(&dir, 0o555);
        if std::fs::write(dir.join("essai"), "").is_ok() {
            return; // Administrateur : rien n'est protégé pour lui.
        }
        let result = t.go("ambiance");
        lock(&dir, 0o755);
        let error = result.unwrap_err().error;
        assert!(error.message.contains("a.txt") && error.message.contains("resté sur sa branche"), "{kind} : {error:?}");
        let o = overview(&t.mine).unwrap().unwrap();
        assert_eq!((o.branch(), o.changed, o.interrupted), (Some("main"), 0, false), "{kind}");
        assert_eq!((read(dir.join("a.txt")), read(t.mine.join("notes.txt"))), ("un".into(), "un\n".into()));
        assert_eq!(t.go("ambiance").unwrap().branch(), Some("ambiance"), "{kind}, une fois libre");
    }
}
