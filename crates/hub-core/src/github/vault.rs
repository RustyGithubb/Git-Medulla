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

/// Nom de l'entrée dans le coffre : une par compte.
pub(crate) struct System(pub &'static str);

#[cfg(windows)]
fn store() -> keyring_core::Result<Arc<windows_native_keyring_store::Store>> {
    windows_native_keyring_store::Store::new()
}

#[cfg(not(windows))]
fn store() -> keyring_core::Result<Arc<zbus_secret_service_keyring_store::Store>> {
    zbus_secret_service_keyring_store::Store::new()
}

fn entry(name: &str) -> Result<Entry, String> {
    // Sinon Windows recopierait le jeton sur les autres postes du même domaine.
    #[cfg(windows)]
    let options = Some(&std::collections::HashMap::from([("persistence", "Local")]));
    #[cfg(not(windows))]
    let options = None;
    store().and_then(|s| s.build("UE Hub", name, options)).map_err(text)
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
        match entry(self.0)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(Error::NoEntry) => Ok(None),
            Err(e) => Err(text(e)),
        }
    }

    fn save(&self, secret: &str) -> Result<(), String> {
        entry(self.0)?.set_password(secret).map_err(text)
    }

    fn delete(&self) -> Result<(), String> {
        match entry(self.0)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(e) => Err(text(e)),
        }
    }
}
