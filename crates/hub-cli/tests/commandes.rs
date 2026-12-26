//! Le programme lui-même, sur de vrais dépôts, avec des réglages dans un dossier provisoire.

use std::path::Path;
use std::process::Command;

use serde_json::Value;

struct Bench {
    dir: tempfile::TempDir,
}

impl Bench {
    fn new() -> Bench {
        let b = Bench { dir: tempfile::tempdir().unwrap() };
        std::fs::create_dir_all(b.project().join("Content")).unwrap();
        std::fs::write(b.project().join("Forêt.uproject"), r#"{"FileVersion":3,"EngineAssociation":"5.7"}"#).unwrap();
        b
    }

    fn project(&self) -> std::path::PathBuf {
        self.dir.path().join("Forêt d'hiver")
    }

    fn command(&self, program: &str, at: &Path) -> Command {
        let mut c = Command::new(program);
        let home = self.dir.path().join("moi");
        c.current_dir(at).env("HOME", &home).env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", home.join("gitconfig"));
        for name in ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "APPDATA", "LOCALAPPDATA"] {
            c.env(name, home.join(name));
        }
        c
    }

    fn git(&self, args: &[&str]) {
        let out = self.command("git", &self.project()).args(["-c", "user.name=Zoé", "-c", "user.email=zoe@example.invalid"]).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?} : {}", String::from_utf8_lossy(&out.stderr));
    }

    fn hub(&self, args: &[&str]) -> (Value, bool) {
        let out = self.command(env!("CARGO_BIN_EXE_hub-cli"), self.dir.path()).args(args).arg("--project").arg(self.project()).output().unwrap();
        let text = String::from_utf8(out.stdout).unwrap();
        assert_eq!(text.lines().count(), 1, "une seule ligne : {text}");
        let answer: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(answer["schema"], 1);
        assert_eq!(answer["ok"], out.status.success());
        (answer, out.status.success())
    }
}

#[test]
fn etat_d_un_projet() {
    let b = Bench::new();
    assert_eq!(b.hub(&["status"]).0["data"]["git"], false);
    b.git(&["init", "-q", "-b", "main"]);
    b.git(&["add", "."]);
    b.git(&["commit", "-qm", "Départ"]);
    std::fs::write(b.project().join("Content/Lampe.uasset"), "x").unwrap();
    let (a, ok) = b.hub(&["status", "--json"]);
    let d = &a["data"];
    assert!(ok && d["git"] == true && d["branch"] == "main" && d["local_changes"] == 1 && d["behind"] == 0 && d["locks"] == 0 && d["team"] == false, "{a}");
    assert!(d["server_error"].is_null());
    // Comme le plugin : tout dans un fichier.
    let input = b.dir.path().join("demande.json");
    std::fs::write(&input, serde_json::json!({ "project": b.project().join("Forêt.uproject"), "message": "", "files": [] }).to_string()).unwrap();
    let out = b.command(env!("CARGO_BIN_EXE_hub-cli"), b.dir.path()).args(["status", "--input"]).arg(&input).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains(r#""local_changes":1"#));
}

#[test]
fn refus_clairs() {
    let b = Bench::new();
    b.git(&["init", "-q", "-b", "main"]);
    b.git(&["add", "."]);
    b.git(&["commit", "-qm", "Départ"]);
    let (a, ok) = b.hub(&["lock"]);
    assert!(!ok && a["error"]["kind"] == "usage", "{a}");
    let (a, _) = b.hub(&["lock", "--file", "/ailleurs/Lampe.uasset"]);
    assert!(a["error"]["message"].as_str().unwrap().contains("pas dans ce projet"), "{a}");
    let (a, _) = b.hub(&["lock", "--file", "Forêt.uproject"]);
    assert!(a["error"]["message"].as_str().unwrap().contains("ne se réserve pas"), "{a}");
    let (a, _) = b.hub(&["efface"]);
    assert_eq!(a["error"]["kind"], "usage", "{a}");
    // Sans serveur, rien ne part.
    std::fs::write(b.project().join("Content/Lampe.uasset"), "x").unwrap();
    let (a, ok) = b.hub(&["send", "--message", "Lampe"]);
    assert!(!ok, "{a}");
}
