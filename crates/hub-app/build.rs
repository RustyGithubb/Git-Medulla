//! Icône de l'exécutable Windows (Explorateur, raccourcis, installateur).
//! Sans compilateur de ressources, l'app se compile quand même, avec l'icône par défaut et un avertissement.

fn main() {
    println!("cargo:rerun-if-changed=assets/logo.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/logo.ico");
    res.set("ProductName", "Git Medulla");
    res.set("FileDescription", "Git Medulla");
    if let Err(e) = res.compile() {
        println!("cargo:warning=Icône de l'exécutable non appliquée : {e}");
    }
}
