use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::agent::Agent;
use crate::keys::KeyStore;
use crate::paths::{Paths, write_private};
use crate::session::Sessions;
use crate::{Error, Result, name};

/// Dark enough for white text.
pub const COLORS: [&str; 6] = ["#2563eb", "#15803d", "#b45309", "#be185d", "#7c3aed", "#0f766e"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Isolation {
    /// Separate login, settings and sessions. Not a sandbox.
    #[default]
    Profile,
    /// One container per session.
    Container,
}

/// Names an API key in the system keychain. The key itself is never stored here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyRef {
    pub agent: String,
    pub variable: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub name: String,
    pub color: String,
    #[serde(default)]
    pub isolation: Isolation,
    #[serde(default)]
    pub agents: Vec<String>,
    #[serde(default)]
    pub keys: Vec<KeyRef>,
}

/// What deleting an account would remove.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removal {
    pub folder: PathBuf,
    pub agents: Vec<String>,
    pub keys: Vec<KeyRef>,
}

pub struct Accounts<'a> {
    paths: &'a Paths,
}

impl<'a> Accounts<'a> {
    pub fn new(paths: &'a Paths) -> Self {
        Self { paths }
    }

    fn file(&self) -> PathBuf {
        self.paths.root().join("accounts.json")
    }

    pub fn list(&self) -> Result<Vec<Account>> {
        let path = self.file();
        match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|error| Error::Corrupt { path, reason: error.to_string() }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(Error::io(path)(error)),
        }
    }

    pub fn get(&self, account_name: &str) -> Result<Account> {
        let folder = name::folder_for(account_name)?;
        self.list()?
            .into_iter()
            .find(|account| name::folder_for(&account.name).is_ok_and(|known| known == folder))
            .ok_or_else(|| Error::UnknownAccount(account_name.to_string()))
    }

    pub fn create(&self, account_name: &str, isolation: Isolation) -> Result<Account> {
        self.create_with(account_name, isolation, None, &[])
    }

    /// Creates an account with a chosen color and agents, or changes nothing.
    pub fn create_with(
        &self,
        account_name: &str,
        isolation: Isolation,
        color: Option<&str>,
        agents: &[&Agent],
    ) -> Result<Account> {
        name::folder_for(account_name)?;
        color.map_or(Ok(()), check_color)?;
        self.change(|accounts| {
            if find(accounts, account_name).is_some() {
                return Err(Error::AccountExists(account_name.to_string()));
            }
            let account = Account {
                name: account_name.to_string(),
                color: color.unwrap_or(COLORS[accounts.len() % COLORS.len()]).to_string(),
                isolation,
                agents: agents.iter().map(|agent| agent.id.clone()).collect(),
                keys: Vec::new(),
            };
            accounts.push(account.clone());
            Ok(account)
        })
    }

    pub fn add_agent(&self, account_name: &str, agent: &Agent) -> Result<()> {
        self.update(account_name, |account| {
            if !account.agents.contains(&agent.id) {
                account.agents.push(agent.id.clone());
            }
        })
    }

    /// Changes what the user can choose about an account.
    pub fn edit(&self, account_name: &str, color: &str, agents: &[&Agent]) -> Result<()> {
        check_color(color)?;
        self.update(account_name, |account| {
            account.color = color.to_string();
            account.agents = agents.iter().map(|agent| agent.id.clone()).collect();
        })
    }

    /// Deletes an API key from the keychain.
    pub fn remove_key(&self, store: &dyn KeyStore, account_name: &str, key: &KeyRef) -> Result<()> {
        name::folder_for(account_name)?;
        self.change(|accounts| {
            let index = find(accounts, account_name)
                .ok_or_else(|| Error::UnknownAccount(account_name.to_string()))?;
            let account = &mut accounts[index];
            if account.keys.contains(key) {
                store.delete(&account.name, &key.agent, &key.variable)?;
                account.keys.retain(|known| known != key);
            }
            Ok(())
        })
    }

    /// Saves an API key in the keychain and remembers which one it is.
    pub fn set_key(
        &self,
        store: &dyn KeyStore,
        account_name: &str,
        agent: &Agent,
        variable: &str,
        value: &str,
    ) -> Result<()> {
        if !agent.api_key_env.iter().any(|known| known == variable) {
            return Err(Error::UnknownKeyVariable {
                agent: agent.name.clone(),
                variable: variable.to_string(),
            });
        }
        name::folder_for(account_name)?;
        let key = KeyRef { agent: agent.id.clone(), variable: variable.to_string() };
        // One lock covers both steps, so a deletion can't miss the new key.
        self.change(|accounts| {
            let index = find(accounts, account_name)
                .ok_or_else(|| Error::UnknownAccount(account_name.to_string()))?;
            store.set(&accounts[index].name, &agent.id, variable, value)?;
            if !accounts[index].keys.contains(&key) {
                accounts[index].keys.push(key);
            }
            Ok(())
        })
    }

    /// Lists what [`Accounts::delete`] would remove, so the user can confirm it.
    pub fn removal(&self, account_name: &str) -> Result<Removal> {
        let account = self.get(account_name)?;
        Ok(Removal {
            folder: self.paths.account(&account.name)?,
            agents: account.agents,
            keys: account.keys,
        })
    }

    /// Deletes an account and its data. Call only after the user has confirmed
    /// the result of [`Accounts::removal`], which must still be accurate.
    ///
    /// The account's entry goes last, so a failed deletion can be repeated.
    pub fn delete(&self, store: &dyn KeyStore, account_name: &str, confirmed: &Removal) -> Result<()> {
        let sessions = Sessions::new(self.paths);
        let _starting = sessions.lock()?;
        name::folder_for(account_name)?;
        self.change(|accounts| {
            let index = find(accounts, account_name)
                .ok_or_else(|| Error::UnknownAccount(account_name.to_string()))?;
            let account = accounts[index].clone();
            if sessions.list_locked()?.iter().any(|session| session.account == account.name) {
                return Err(Error::AccountBusy(account.name));
            }
            if self.removal(account_name)? != *confirmed {
                return Err(Error::AccountChanged(account.name));
            }
            erase(store, &account, &confirmed.folder)?;
            accounts.remove(index);
            Ok(())
        })
    }

    /// Deletes every account, its keys, and everything else Multidock saved.
    /// Call only after the user has confirmed these accounts.
    pub fn delete_everything(store: &dyn KeyStore, paths: Paths, confirmed: &[Account]) -> Result<()> {
        {
            // Held until the data is gone, so no agent starts and no account is added meanwhile.
            let sessions = Sessions::new(&paths);
            let _starting = sessions.lock()?;
            let _changing = paths.lock("accounts")?;
            let _others = [paths.lock("agents")?, paths.lock("settings")?, paths.lock("bin")?];
            let accounts = Accounts::new(&paths);
            if let Some(session) = sessions.list_locked()?.into_iter().next() {
                return Err(Error::AccountBusy(session.account));
            }
            let mut left = accounts.list()?;
            if left != confirmed {
                return Err(Error::AccountsChanged);
            }
            // The list is saved after each one, so a failed deletion can be repeated.
            while let Some(account) = left.first() {
                erase(store, account, &paths.account(&account.name)?)?;
                left.remove(0);
                accounts.save(&left)?;
            }
            paths.clear()?;
        }
        paths.remove_empty()
    }

    fn update(&self, account_name: &str, edit: impl FnOnce(&mut Account)) -> Result<()> {
        name::folder_for(account_name)?;
        self.change(|accounts| {
            let index = find(accounts, account_name)
                .ok_or_else(|| Error::UnknownAccount(account_name.to_string()))?;
            edit(&mut accounts[index]);
            Ok(())
        })
    }

    fn change<T>(&self, edit: impl FnOnce(&mut Vec<Account>) -> Result<T>) -> Result<T> {
        let _lock = self.paths.lock("accounts")?;
        let mut accounts = self.list()?;
        let before = accounts.clone();
        let result = edit(&mut accounts)?;
        if accounts != before {
            self.save(&accounts)?;
        }
        Ok(result)
    }

    fn save(&self, accounts: &[Account]) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(accounts).expect("accounts always serialize");
        write_private(&self.file(), &bytes)
    }
}

/// Deletes an account's folder and keys.
fn erase(store: &dyn KeyStore, account: &Account, folder: &Path) -> Result<()> {
    match fs::symlink_metadata(folder) {
        Ok(found) if found.file_type().is_symlink() => {
            return Err(Error::LinkedFolder(folder.to_path_buf()));
        }
        Ok(_) => fs::remove_dir_all(folder).map_err(Error::io(folder))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(Error::io(folder)(error)),
    }
    for key in &account.keys {
        store.delete(&account.name, &key.agent, &key.variable)?;
    }
    Ok(())
}

fn check_color(color: &str) -> Result<()> {
    let digits = color.strip_prefix('#').unwrap_or_default();
    if digits.len() == 6 && digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return Ok(());
    }
    Err(Error::InvalidColor(color.escape_default().to_string()))
}

fn find(accounts: &[Account], account_name: &str) -> Option<usize> {
    let folder = name::folder_for(account_name).ok()?;
    accounts.iter().position(|known| name::folder_for(&known.name).is_ok_and(|other| other == folder))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Catalog;
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[derive(Default)]
    struct FakeKeychain(RefCell<HashMap<String, String>>);

    impl KeyStore for FakeKeychain {
        fn get(&self, account: &str, agent: &str, variable: &str) -> Result<String> {
            Ok(self.0.borrow()[&format!("{account}/{agent}/{variable}")].clone())
        }
        fn set(&self, account: &str, agent: &str, variable: &str, value: &str) -> Result<()> {
            self.0.borrow_mut().insert(format!("{account}/{agent}/{variable}"), value.into());
            Ok(())
        }
        fn delete(&self, account: &str, agent: &str, variable: &str) -> Result<()> {
            self.0.borrow_mut().remove(&format!("{account}/{agent}/{variable}"));
            Ok(())
        }
    }

    fn open() -> (tempfile::TempDir, Paths) {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::open(folder.path().join("home")).unwrap();
        (folder, paths)
    }

    #[test]
    fn similar_names_are_one_account() {
        let (_guard, paths) = open();
        let accounts = Accounts::new(&paths);
        accounts.create("Client A", Isolation::Profile).unwrap();
        assert!(matches!(accounts.create("client-a", Isolation::Profile), Err(Error::AccountExists(_))));
        assert_eq!(accounts.get("CLIENT_A").unwrap().name, "Client A");
        assert!(matches!(accounts.get("Other"), Err(Error::UnknownAccount(_))));
    }

    #[test]
    fn deletes_everything_except_files_of_others() {
        let (_guard, paths) = open();
        let store = FakeKeychain::default();
        let catalog = Catalog::built_in().unwrap();
        let root = paths.root().to_path_buf();
        for name in ["Work", "Home"] {
            Accounts::new(&paths).create(name, Isolation::Profile).unwrap();
            let codex = catalog.get("codex").unwrap();
            Accounts::new(&paths).set_key(&store, name, codex, "OPENAI_API_KEY", "secret").unwrap();
            paths.prepare_agent_data(name, "codex").unwrap();
        }
        fs::write(root.join("mine.txt"), "").unwrap();
        let confirmed = Accounts::new(&paths).list().unwrap();
        let outdated = Accounts::delete_everything(&store, paths.clone(), &confirmed[..1]);
        assert!(matches!(outdated, Err(Error::AccountsChanged)));
        assert_eq!(Accounts::new(&paths).list().unwrap(), confirmed);
        assert_eq!(store.0.borrow().len(), 2);
        Accounts::delete_everything(&store, paths, &confirmed).unwrap();
        assert!(store.0.borrow().is_empty());
        let left: Vec<_> =
            fs::read_dir(&root).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        assert_eq!(left, ["mine.txt"]);

        fs::remove_file(root.join("mine.txt")).unwrap();
        Accounts::delete_everything(&store, Paths::open(root.clone()).unwrap(), &[]).unwrap();
        assert!(!root.exists());
    }

    #[test]
    fn keys_never_reach_the_accounts_file() {
        let (_guard, paths) = open();
        let accounts = Accounts::new(&paths);
        let catalog = Catalog::built_in().unwrap();
        let store = FakeKeychain::default();
        accounts.create("Work", Isolation::Profile).unwrap();
        let codex = catalog.get("codex").unwrap();
        accounts.set_key(&store, "Work", codex, "OPENAI_API_KEY", "very-secret").unwrap();
        assert!(accounts.set_key(&store, "Work", codex, "PATH", "x").is_err());
        let saved = fs::read_to_string(accounts.file()).unwrap();
        assert!(saved.contains("OPENAI_API_KEY") && !saved.contains("very-secret"));
    }

    #[test]
    fn deleting_removes_only_that_account() {
        let (_guard, paths) = open();
        let accounts = Accounts::new(&paths);
        let store = FakeKeychain::default();
        for account in ["Work", "Personal"] {
            accounts.create(account, Isolation::Profile).unwrap();
            paths.prepare_agent_data(account, "claude").unwrap();
        }
        let removal = accounts.removal("Work").unwrap();
        assert!(removal.folder.ends_with("work"));
        accounts.delete(&store, "Work", &removal).unwrap();
        assert!(!removal.folder.exists());
        assert!(paths.account("Personal").unwrap().join("claude").exists());
        assert_eq!(accounts.list().unwrap().len(), 1);
    }

    #[test]
    fn deleting_needs_an_accurate_confirmation() {
        let (_guard, paths) = open();
        let accounts = Accounts::new(&paths);
        let catalog = Catalog::built_in().unwrap();
        accounts.create("Work", Isolation::Profile).unwrap();
        let old = accounts.removal("Work").unwrap();
        accounts.add_agent("Work", catalog.get("codex").unwrap()).unwrap();
        assert!(accounts.delete(&FakeKeychain::default(), "Work", &old).is_err());
        assert_eq!(accounts.list().unwrap().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_refused_deletion_keeps_the_keys() {
        let (guard, paths) = open();
        let accounts = Accounts::new(&paths);
        let catalog = Catalog::built_in().unwrap();
        let store = FakeKeychain::default();
        accounts.create("Work", Isolation::Profile).unwrap();
        accounts.set_key(&store, "Work", catalog.get("codex").unwrap(), "OPENAI_API_KEY", "x").unwrap();
        std::os::unix::fs::symlink(guard.path(), paths.accounts().join("work")).unwrap();
        let removal = accounts.removal("Work").unwrap();
        assert!(matches!(accounts.delete(&store, "Work", &removal), Err(Error::LinkedFolder(_))));
        assert_eq!(store.0.borrow().len(), 1);
        assert_eq!(accounts.list().unwrap().len(), 1);
    }
}
