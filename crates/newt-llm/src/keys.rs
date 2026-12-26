//! Where the API key is kept: the macOS Keychain or Windows Credential
//! Manager. On other systems it stays in memory until NeWT quits (spec 039).
//! It is never written to the database, a backup, an export or a log.

use std::sync::{Mutex, PoisonError};

use crate::Detail;

/// The keychain couldn't be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Couldn't use the computer's keychain.")]
pub struct KeyError(pub Detail);

/// Holds at most one API key.
pub trait KeyStore: Send + Sync {
    /// `None` when no key is saved.
    fn get(&self) -> Result<Option<String>, KeyError>;
    /// Saves the key, replacing any saved one.
    fn set(&self, key: &str) -> Result<(), KeyError>;
    /// Removing a key that isn't there is not an error.
    fn delete(&self) -> Result<(), KeyError>;
}

/// Keeps the key in memory only.
#[derive(Default)]
pub struct MemoryStore(Mutex<Option<String>>);

impl MemoryStore {
    fn key(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl KeyStore for MemoryStore {
    fn get(&self) -> Result<Option<String>, KeyError> {
        Ok(self.key().clone())
    }

    fn set(&self, key: &str) -> Result<(), KeyError> {
        *self.key() = Some(key.to_string());
        Ok(())
    }

    fn delete(&self) -> Result<(), KeyError> {
        *self.key() = None;
        Ok(())
    }
}

/// The store for this computer.
pub fn os_store() -> Box<dyn KeyStore> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        Box::new(os::OsStore)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Box::new(MemoryStore::default())
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod os {
    use keyring_core::api::CredentialStoreApi;
    use keyring_core::{Entry, Error};

    use super::{Detail, KeyError, KeyStore};

    const SERVICE: &str = "io.github.danbujak.newt";
    const USER: &str = "anthropic-api-key";

    pub struct OsStore;

    fn failed(error: &Error, secrets: &[&str]) -> KeyError {
        // `Display`, not `Debug`: some of these errors hold the stored bytes.
        KeyError(Detail::new(&error.to_string(), secrets))
    }

    fn entry() -> Result<Entry, KeyError> {
        #[cfg(target_os = "macos")]
        let store = apple_native_keyring_store::keychain::Store::new();
        #[cfg(target_os = "windows")]
        let store = windows_native_keyring_store::Store::new();
        // Windows would otherwise let the key roam to the user's other
        // computers on a domain account.
        #[cfg(target_os = "windows")]
        let local = std::collections::HashMap::from([("persistence", "Local")]);
        #[cfg(target_os = "windows")]
        let modifiers = Some(&local);
        #[cfg(target_os = "macos")]
        let modifiers = None;
        store
            .and_then(|store| store.build(SERVICE, USER, modifiers))
            .map_err(|e| failed(&e, &[]))
    }

    impl KeyStore for OsStore {
        fn get(&self) -> Result<Option<String>, KeyError> {
            match entry()?.get_password() {
                Ok(key) => Ok(Some(key)),
                Err(Error::NoEntry) => Ok(None),
                Err(error) => Err(failed(&error, &[])),
            }
        }

        fn set(&self, key: &str) -> Result<(), KeyError> {
            entry()?.set_password(key).map_err(|e| failed(&e, &[key]))
        }

        fn delete(&self) -> Result<(), KeyError> {
            match entry()?.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => Ok(()),
                Err(error) => Err(failed(&error, &[])),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_memory_store_saves_replaces_and_removes() {
        let store = MemoryStore::default();
        assert_eq!(store.get(), Ok(None));
        store.delete().unwrap();
        store.set("first").unwrap();
        store.set("second").unwrap();
        assert_eq!(store.get(), Ok(Some("second".to_string())));
        store.delete().unwrap();
        assert_eq!(store.get(), Ok(None));
    }
}
