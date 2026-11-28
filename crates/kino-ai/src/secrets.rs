//! Les clés des API : dans le trousseau du système, jamais dans un fichier de Kino.
//!
//! `SystemStore` : le Gestionnaire d'identification de Windows (`keyring-core` et son magasin Windows), sous le
//! service « Kino ». Ailleurs, pas encore de trousseau : les fournisseurs à clé restent indisponibles, avec
//! l'explication. `MemoryStore` : pour les tests et le serveur sans réglages.

use std::collections::BTreeMap;
use std::sync::Mutex;

/// Le service sous lequel les clés de Kino sont rangées dans le trousseau.
pub const SERVICE: &str = "Kino";

/// Le nom de la clé d'un fournisseur dans le trousseau.
pub fn key_name(provider: &str) -> String {
    format!("ai.{provider}")
}

pub trait SecretStore: Send + Sync {
    /// La clé enregistrée sous `name`, `None` s'il n'y en a pas.
    fn get(&self, name: &str) -> Result<Option<String>, String>;
    fn set(&self, name: &str, value: &str) -> Result<(), String>;
    /// Retirer une clé absente n'est pas une erreur.
    fn delete(&self, name: &str) -> Result<(), String>;
    /// Où vont les clés, pour l'interface (« trousseau de Windows »).
    fn describe(&self) -> String;
}

/// Les clés en mémoire, perdues à la fermeture.
#[derive(Default)]
pub struct MemoryStore {
    keys: Mutex<BTreeMap<String, String>>,
}

impl SecretStore for MemoryStore {
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        Ok(self.keys.lock().map_err(|e| e.to_string())?.get(name).cloned())
    }

    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        self.keys.lock().map_err(|e| e.to_string())?.insert(name.into(), value.into());
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        self.keys.lock().map_err(|e| e.to_string())?.remove(name);
        Ok(())
    }

    fn describe(&self) -> String {
        "en mémoire (perdues à la fermeture)".into()
    }
}

/// Le trousseau du système.
pub struct SystemStore {
    #[cfg(windows)]
    store: std::sync::Arc<keyring_core::CredentialStore>,
    #[cfg(not(windows))]
    _private: (),
}

#[cfg(windows)]
impl SystemStore {
    pub fn new() -> Result<SystemStore, String> {
        let store = windows_native_keyring_store::Store::new().map_err(|e| format!("trousseau de Windows : {e}"))?;
        Ok(SystemStore { store })
    }

    fn entry(&self, name: &str) -> Result<keyring_core::Entry, String> {
        keyring_core::Entry::new_in_store(&self.store, SERVICE, name).map_err(|e| format!("trousseau : {e}"))
    }
}

#[cfg(not(windows))]
impl SystemStore {
    pub fn new() -> Result<SystemStore, String> {
        Ok(SystemStore { _private: () })
    }
}

#[cfg(not(windows))]
const NO_STORE: &str = "pas de trousseau pris en charge sur ce système (Windows seulement pour l'instant)";

impl SecretStore for SystemStore {
    #[cfg(windows)]
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        match self.entry(name)?.get_password() {
            Ok(key) => Ok(Some(key)),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(e) => Err(format!("trousseau : {e}")),
        }
    }

    #[cfg(windows)]
    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        self.entry(name)?.set_password(value).map_err(|e| format!("trousseau : {e}"))
    }

    #[cfg(windows)]
    fn delete(&self, name: &str) -> Result<(), String> {
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("trousseau : {e}")),
        }
    }

    #[cfg(windows)]
    fn describe(&self) -> String {
        "trousseau de Windows (Gestionnaire d'identification, service « Kino »)".into()
    }

    #[cfg(not(windows))]
    fn get(&self, _name: &str) -> Result<Option<String>, String> {
        Ok(None)
    }

    #[cfg(not(windows))]
    fn set(&self, _name: &str, _value: &str) -> Result<(), String> {
        Err(NO_STORE.into())
    }

    #[cfg(not(windows))]
    fn delete(&self, _name: &str) -> Result<(), String> {
        Ok(())
    }

    #[cfg(not(windows))]
    fn describe(&self) -> String {
        NO_STORE.into()
    }
}
