//! Coffre du système : Gestionnaire d'identification de Windows, KWallet ou GNOME Keyring.

use std::sync::Arc;

use keyring_core::api::CredentialStoreApi;
use keyring_core::{Entry, Error};

pub(crate) trait Vault: Send + Sync {
    /// `None` : rien n'est rangé.
    fn load(&self) -> Result<Option<String>, String>;
    fn save(&self, secret: &str) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;
}

/// Coffre du système pour ce compte.
pub(crate) fn system(account: &'static str) -> Box<dyn Vault> {
    // L'app s'appelait « UE Hub » : la connexion est reprise à la première lecture.
    Box::new(Renamed { now: System { app: "Git Medulla", account }, before: System { app: "UE Hub", account } })
}

struct System {
    app: &'static str,
    account: &'static str,
}

struct Renamed<V> {
    now: V,
    before: V,
}

impl<V: Vault> Vault for Renamed<V> {
    fn load(&self) -> Result<Option<String>, String> {
        if let Some(secret) = self.now.load()? {
            return Ok(Some(secret));
        }
        let Some(secret) = self.before.load()? else { return Ok(None) };
        // Déplacée, pas copiée : un jeton oublié ne traîne pas dans le coffre.
        if self.now.save(&secret).is_ok() {
            let _ = self.before.delete();
        }
        Ok(Some(secret))
    }

    fn save(&self, secret: &str) -> Result<(), String> {
        self.now.save(secret)
    }

    /// Les deux : sinon l'ancienne connexion reviendrait à la prochaine lecture.
    fn delete(&self) -> Result<(), String> {
        self.now.delete().and(self.before.delete())
    }
}

#[cfg(windows)]
fn store() -> keyring_core::Result<Arc<windows_native_keyring_store::Store>> {
    windows_native_keyring_store::Store::new()
}

#[cfg(not(windows))]
fn store() -> keyring_core::Result<Arc<zbus_secret_service_keyring_store::Store>> {
    zbus_secret_service_keyring_store::Store::new()
}

fn entry(at: &System) -> Result<Entry, String> {
    // Sinon Windows recopierait le jeton sur les autres postes du même domaine.
    #[cfg(windows)]
    let options = Some(&std::collections::HashMap::from([("persistence", "Local")]));
    #[cfg(not(windows))]
    let options = None;
    store().and_then(|s| s.build(at.app, at.account, options)).map_err(text)
}

/// Les variantes qui portent le contenu du coffre ne sont pas recopiées.
fn text(e: Error) -> String {
    match e {
        Error::BadEncoding(_) | Error::BadDataFormat(..) => "contenu du coffre illisible".into(),
        e => e.to_string(),
    }
}

impl Vault for System {
    fn load(&self) -> Result<Option<String>, String> {
        match entry(self)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(Error::NoEntry) => Ok(None),
            Err(e) => Err(text(e)),
        }
    }

    fn save(&self, secret: &str) -> Result<(), String> {
        entry(self)?.set_password(secret).map_err(text)
    }

    fn delete(&self) -> Result<(), String> {
        match entry(self)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(e) => Err(text(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct Fake {
        secret: Mutex<Option<String>>,
        full: bool,
    }

    impl Fake {
        fn with(secret: &str) -> Fake {
            Fake { secret: Mutex::new(Some(secret.into())), full: false }
        }
    }

    impl Vault for Fake {
        fn load(&self) -> Result<Option<String>, String> {
            Ok(self.secret.lock().unwrap().clone())
        }
        fn save(&self, secret: &str) -> Result<(), String> {
            if self.full {
                return Err("coffre fermé".into());
            }
            *self.secret.lock().unwrap() = Some(secret.into());
            Ok(())
        }
        fn delete(&self) -> Result<(), String> {
            *self.secret.lock().unwrap() = None;
            Ok(())
        }
    }

    #[test]
    fn reprend_la_connexion_de_l_ancien_nom() {
        let v = Renamed { now: Fake::default(), before: Fake::with("a") };
        assert_eq!(v.load().unwrap().as_deref(), Some("a"));
        assert_eq!((v.now.load().unwrap().as_deref(), v.before.load().unwrap()), (Some("a"), None));

        // Coffre qui refuse l'écriture : l'ancienne reste, rien n'est perdu.
        let v = Renamed { now: Fake { full: true, ..Default::default() }, before: Fake::with("a") };
        assert_eq!(v.load().unwrap().as_deref(), Some("a"));
        assert_eq!(v.before.load().unwrap().as_deref(), Some("a"));

        let v = Renamed { now: Fake::with("b"), before: Fake::with("a") };
        assert_eq!(v.load().unwrap().as_deref(), Some("b"));
        v.delete().unwrap();
        assert_eq!(v.load().unwrap(), None);
    }
}
