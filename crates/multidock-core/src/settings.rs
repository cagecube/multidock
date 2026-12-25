use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::paths::{Paths, write_private};
use crate::{Error, Result, name};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// Choices made in the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    /// The terminal to open agents in. `None` picks the system's default.
    pub terminal: Option<String>,
    /// Whether the app may ask GitHub for the newest version.
    pub check_updates: bool,
    /// The project folder last used by each account, by account folder name.
    pub projects: BTreeMap<String, PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { theme: Theme::default(), terminal: None, check_updates: true, projects: BTreeMap::new() }
    }
}

impl Settings {
    pub fn load(paths: &Paths) -> Result<Self> {
        let path = file(paths);
        match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|error| Error::Corrupt { path, reason: error.to_string() }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(Error::io(path)(error)),
        }
    }

    pub fn change(paths: &Paths, edit: impl FnOnce(&mut Self)) -> Result<Self> {
        let _lock = paths.lock("settings")?;
        let mut settings = Self::load(paths)?;
        edit(&mut settings);
        let bytes = serde_json::to_vec_pretty(&settings).expect("settings always serialize");
        write_private(&file(paths), &bytes)?;
        Ok(settings)
    }

    pub fn project(&self, account: &str) -> Option<&PathBuf> {
        self.projects.get(&name::folder_for(account).ok()?)
    }

    /// Remembers an account's project folder, or forgets it.
    pub fn set_project(paths: &Paths, account: &str, project: Option<PathBuf>) -> Result<Self> {
        let account = name::folder_for(account)?;
        Self::change(paths, |settings| {
            match project {
                Some(project) => settings.projects.insert(account, project),
                None => settings.projects.remove(&account),
            };
        })
    }
}

fn file(paths: &Paths) -> PathBuf {
    paths.root().join("settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_choices() {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::open(folder.path().join("home")).unwrap();
        assert_eq!(Settings::load(&paths).unwrap(), Settings::default());
        Settings::change(&paths, |settings| settings.theme = Theme::Dark).unwrap();
        Settings::set_project(&paths, "Client A", Some("/work".into())).unwrap();
        let settings = Settings::load(&paths).unwrap();
        assert_eq!(settings.theme, Theme::Dark);
        assert_eq!(settings.project("client a"), Some(&PathBuf::from("/work")));
        let settings = Settings::set_project(&paths, "Client A", None).unwrap();
        assert_eq!(settings.project("Client A"), None);
    }
}
