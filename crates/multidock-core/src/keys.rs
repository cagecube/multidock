//! API keys that the user enters. They are kept in the system keychain only.

use crate::name;
use crate::{Error, Result};

pub trait KeyStore {
    fn get(&self, account: &str, agent: &str, variable: &str) -> Result<String>;
    fn set(&self, account: &str, agent: &str, variable: &str, value: &str) -> Result<()>;
    fn delete(&self, account: &str, agent: &str, variable: &str) -> Result<()>;
}

/// The keychain on macOS, Credential Manager on Windows, or the Linux keyring.
pub struct SystemKeychain;

impl SystemKeychain {
    fn with<T>(
        account: &str,
        agent: &str,
        variable: &str,
        action: impl FnOnce(&keyring::Entry) -> keyring::Result<T>,
    ) -> Result<T> {
        let user = format!("{}/{agent}/{variable}", name::folder_for(account)?);
        keyring::Entry::new("multidock", &user).and_then(|entry| action(&entry)).map_err(|error| {
            Error::KeyUnavailable {
                account: account.to_string(),
                variable: variable.to_string(),
                // Only the kind of failure: some keyring errors carry the stored bytes.
                reason: match error {
                    keyring::Error::NoEntry => "no key is saved",
                    keyring::Error::NoStorageAccess(_) => "the keychain is locked or not running",
                    keyring::Error::BadEncoding(_) => "the saved value isn't text",
                    _ => "the keychain returned an error",
                }
                .to_string(),
            }
        })
    }
}

impl KeyStore for SystemKeychain {
    fn get(&self, account: &str, agent: &str, variable: &str) -> Result<String> {
        Self::with(account, agent, variable, keyring::Entry::get_password)
    }

    fn set(&self, account: &str, agent: &str, variable: &str, value: &str) -> Result<()> {
        Self::with(account, agent, variable, |entry| entry.set_password(value))
    }

    fn delete(&self, account: &str, agent: &str, variable: &str) -> Result<()> {
        Self::with(account, agent, variable, |entry| match entry.delete_credential() {
            Err(keyring::Error::NoEntry) => Ok(()),
            result => result,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs an unlocked keychain: `cargo test -p multidock-core -- --ignored keychain`.
    #[test]
    #[ignore = "writes a made-up key to the real system keychain"]
    fn keychain_keeps_accounts_apart() {
        struct Cleanup(String);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                for account in ["Test A", "Test B"] {
                    let _ = SystemKeychain.delete(account, &self.0, "TEST_API_KEY");
                }
            }
        }
        let store = SystemKeychain;
        // No real agent ID contains a slash, so this can't touch a real key.
        let cleanup = Cleanup(format!("test/{}", std::process::id()));
        let (agent, variable) = (cleanup.0.as_str(), "TEST_API_KEY");
        for account in ["Test A", "Test B"] {
            store.set(account, agent, variable, account).unwrap();
        }
        assert_eq!(store.get("Test A", agent, variable).unwrap(), "Test A");
        store.delete("Test A", agent, variable).unwrap();
        assert!(store.get("Test A", agent, variable).is_err());
        assert_eq!(store.get("Test B", agent, variable).unwrap(), "Test B");
    }
}
