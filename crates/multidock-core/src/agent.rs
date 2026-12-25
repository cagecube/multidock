use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use include_dir::{Dir, include_dir};
use serde::Deserialize;

use crate::paths::Paths;
use crate::{Error, Result};

static BUILT_IN: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../agents");

/// Replaced with the account's folder for the agent.
const DATA: &str = "{data}";

pub const SYSTEM: &str = std::env::consts::OS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Runs inside a terminal.
    Terminal,
    /// Opens its own window.
    Desktop,
}

/// One agent, as described by a file in `agents/`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// Program names to look for, best first. A full path also works.
    pub command: Vec<String>,
    /// Folders to search after `PATH`. `~` means the user's home folder.
    #[serde(default)]
    pub extra_paths: Vec<String>,
    /// Arguments placed before the user's own. `{data}` is the account's folder.
    #[serde(default)]
    pub args: Vec<String>,
    /// Variables to set. `{data}` is the account's folder.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Folders to create inside `{data}` before starting.
    #[serde(default)]
    pub folders: Vec<String>,
    /// Inherited variables to remove from every session. A final `*` matches the rest.
    #[serde(default)]
    pub remove_env: Vec<String>,
    /// Exceptions to this file's `remove_env`.
    #[serde(default)]
    pub keep_env: Vec<String>,
    /// Variables that can carry an API key from the system keychain.
    #[serde(default)]
    pub api_key_env: Vec<String>,
    /// Websites the agent signs in on, which open in a private window. Works only
    /// if the agent opens links with the program in `BROWSER`.
    #[serde(default)]
    pub sign_in_hosts: Vec<String>,
    /// Arguments for a command that succeeds only when signed in.
    #[serde(default)]
    pub status_args: Vec<String>,
    /// Systems this agent may start on. Empty means all.
    #[serde(default)]
    pub supported_on: Vec<String>,
    /// Systems where a real install has been tested.
    #[serde(default)]
    pub tested_on: Vec<String>,
    /// A link inside `{data}` whose target ends with the running process ID.
    pub running_link: Option<String>,
    /// How long to wait before another account may start this agent.
    #[serde(default)]
    pub start_gap_seconds: u64,
    /// Something the user should know before using this agent.
    pub note: Option<String>,
}

impl Agent {
    fn parse(file: &str, text: &str) -> Result<Self> {
        let invalid = |reason: String| Error::InvalidAgent { file: file.to_string(), reason };
        let agent: Agent = toml::from_str(text).map_err(|error| invalid(error.to_string()))?;
        agent.check().map_err(invalid)?;
        Ok(agent)
    }

    fn check(&self) -> std::result::Result<(), String> {
        let id_is_safe = !self.id.is_empty()
            && self.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !id_is_safe || crate::name::folder_for(&self.id).is_err() {
            return Err("id must use only lowercase letters, digits and dashes".into());
        }
        if self.name.is_empty() || self.name.chars().any(char::is_control) {
            return Err("name must be plain text".into());
        }
        if self.command.is_empty() || self.command.iter().any(String::is_empty) {
            return Err("command must name at least one program".into());
        }
        for folder in self.folders.iter().chain(&self.running_link) {
            let plain = Path::new(folder).components().all(|part| matches!(part, Component::Normal(_)));
            if folder.is_empty() || !plain {
                return Err(format!("\"{folder}\" must be inside the account's folder"));
            }
        }
        for name in self.env.keys().chain(&self.api_key_env) {
            if name.is_empty() || name.contains(['=', '\0']) {
                return Err(format!("{name:?} is not a variable name"));
            }
        }
        for host in &self.sign_in_hosts {
            let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
            let valid = host.split('.').all(|part| {
                (1..=63).contains(&part.len())
                    && part.chars().all(plain)
                    && !part.starts_with('-')
                    && !part.ends_with('-')
            });
            if !valid {
                return Err(format!("{host:?} is not a website name such as example.com"));
            }
        }
        for name in self.env.keys() {
            let upper = name.to_ascii_uppercase();
            if ["_KEY", "_TOKEN", "_SECRET", "_PASSWORD"].iter().any(|end| upper.ends_with(end)) {
                return Err(format!(
                    "{name} looks like a secret. List it in api_key_env so it is kept in the system keychain"
                ));
            }
        }
        Ok(())
    }

    /// Whether anything points this agent at the account's own folder.
    pub fn separates_accounts(&self) -> bool {
        self.args.iter().chain(self.env.values()).any(|value| value.contains(DATA))
    }

    pub fn is_supported_on(&self, system: &str) -> bool {
        self.supported_on.is_empty() || self.supported_on.iter().any(|name| name == system)
    }

    pub fn is_tested_on(&self, system: &str) -> bool {
        self.tested_on.iter().any(|name| name == system)
    }

    pub fn args_for(&self, data: &str) -> Vec<String> {
        self.args.iter().map(|value| value.replace(DATA, data)).collect()
    }

    pub fn env_for(&self, data: &str) -> Vec<(String, String)> {
        self.env.iter().map(|(name, value)| (name.clone(), value.replace(DATA, data))).collect()
    }

    /// Finds the installed program.
    pub fn locate(&self) -> Result<PathBuf> {
        let home = dirs::home_dir();
        let extra: Vec<PathBuf> = self
            .extra_paths
            .iter()
            .filter_map(|path| match path.strip_prefix("~/") {
                Some(rest) => home.as_ref().map(|home| home.join(rest)),
                None if path == "~" => home.clone(),
                None => Some(PathBuf::from(path)),
            })
            .filter(|path| path.is_absolute())
            .collect();
        self.command
            .iter()
            .find_map(|command| which::which(command).ok())
            .or_else(|| {
                let extra = std::env::join_paths(&extra).ok()?;
                self.command.iter().find_map(|command| which::which_in(command, Some(&extra), "/").ok())
            })
            .ok_or_else(|| Error::AgentNotFound {
                agent: self.name.clone(),
                looked_for: self.command.join(", "),
            })
    }
}

/// Every known agent, built in or added by the user.
#[derive(Debug, Clone)]
pub struct Catalog {
    agents: Vec<Agent>,
}

impl Catalog {
    pub fn load(paths: &Paths) -> Result<Self> {
        let mut catalog = Self::built_in()?;
        let folder = paths.custom_agents();
        let mut files = Vec::new();
        for entry in fs::read_dir(&folder).map_err(Error::io(&folder))? {
            let path = entry.map_err(Error::io(&folder))?.path();
            if path.extension().is_some_and(|extension| extension == "toml") {
                files.push(path);
            }
        }
        files.sort();
        for path in files {
            let text = fs::read_to_string(&path).map_err(Error::io(&path))?;
            catalog.add(&path.display().to_string(), &text)?;
        }
        Ok(catalog)
    }

    pub fn built_in() -> Result<Self> {
        let mut catalog = Self { agents: Vec::new() };
        for file in BUILT_IN.files() {
            let name = file.path().display().to_string();
            catalog.add(&name, file.contents_utf8().unwrap_or_default())?;
        }
        Ok(catalog)
    }

    fn add(&mut self, file: &str, text: &str) -> Result<()> {
        let agent = Agent::parse(file, text)?;
        if self.agents.iter().any(|known| known.id == agent.id) {
            return Err(Error::InvalidAgent {
                file: file.to_string(),
                reason: format!("another agent already uses the id \"{}\"", agent.id),
            });
        }
        self.agents.push(agent);
        self.agents.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(())
    }

    pub fn agents(&self) -> &[Agent] {
        &self.agents
    }

    pub fn get(&self, id: &str) -> Result<&Agent> {
        self.agents.iter().find(|agent| agent.id == id).ok_or_else(|| Error::UnknownAgent {
            id: id.escape_default().to_string(),
            available: self.agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>().join(", "),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUSTOM: &str = r#"
        id = "mine"
        name = "Mine"
        kind = "terminal"
        command = ["mine"]
    "#;

    #[test]
    fn built_in_agents_are_valid_and_separate_accounts() {
        let catalog = Catalog::built_in().unwrap();
        let ids: Vec<_> = catalog.agents().iter().map(|agent| agent.id.as_str()).collect();
        assert_eq!(ids, ["claude", "claude-desktop", "codex", "gemini", "grok"]);
        assert!(catalog.agents().iter().all(Agent::separates_accounts));
    }

    #[test]
    fn a_file_is_enough_to_add_an_agent() {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::open(folder.path().join("home")).unwrap();
        fs::write(paths.custom_agents().join("mine.toml"), CUSTOM).unwrap();
        let catalog = Catalog::load(&paths).unwrap();
        assert!(!catalog.get("mine").unwrap().separates_accounts());
        fs::write(paths.custom_agents().join("copy.toml"), CUSTOM).unwrap();
        assert!(Catalog::load(&paths).is_err());
    }

    #[test]
    fn rejects_unsafe_files() {
        for extra in [
            "folders = [\"../other\"]",
            "folders = [\"/etc\"]",
            "running_link = \"../x\"",
            "unknown_setting = 1",
            "api_key_env = [\"\"]",
            "api_key_env = [\"A=B\"]",
            "sign_in_hosts = [\"https://example.com\"]",
            "sign_in_hosts = [\"a.com,b.com\"]",
            "sign_in_hosts = [\"a..com\"]",
            "sign_in_hosts = [\"-a.com\"]",
            "env = { MY_API_KEY = \"abc\" }",
        ] {
            assert!(Agent::parse("test", &format!("{CUSTOM}\n{extra}")).is_err(), "{extra}");
        }
        assert!(
            Agent::parse("test", &CUSTOM.replace("\"mine\"\n        name", "\"../x\"\n        name"))
                .is_err()
        );
    }
}
