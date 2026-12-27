use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use crate::account::{Account, Accounts, Isolation};
use crate::agent::{Agent, Catalog, Kind, SYSTEM};
use crate::keys::KeyStore;
use crate::paths::{Paths, private_folder};
use crate::process::ProcessId;
use crate::session::{Session, Sessions};
use crate::{Error, Result, browser, environment, process};

const DESKTOP_START_LIMIT: Duration = Duration::from_secs(30);
const STATUS_LIMIT: Duration = Duration::from_secs(20);

/// Everything needed to start an agent. Arguments stay a list, never a shell string.
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
    pub project: PathBuf,
    pub data: PathBuf,
}

impl Launch {
    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.args(&self.args).env_clear().envs(self.env.iter().cloned()).current_dir(&self.project);
        command
    }
}

/// How a session ended, or that it is still open.
#[derive(Debug)]
pub enum Outcome {
    /// A terminal agent finished.
    Finished(ExitStatus),
    /// A desktop agent is running in its own window.
    Opened(Session),
}

pub struct Launcher<'a> {
    pub paths: &'a Paths,
    pub catalog: &'a Catalog,
    pub keys: &'a dyn KeyStore,
    /// The `multidock` command, which opens sign-in pages for agents.
    pub link_opener: Option<PathBuf>,
    /// Whether a terminal agent gets a row above it that names the account.
    pub account_row: bool,
}

impl Launcher<'_> {
    /// Works out how to start an agent, and creates the account's folder for it.
    pub fn prepare(
        &self,
        account: &Account,
        agent: &Agent,
        project: &Path,
        args: &[OsString],
        inherited: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Result<Launch> {
        if account.isolation == Isolation::Container {
            return Err(Error::ContainerUnavailable(account.name.clone()));
        }
        if !agent.is_supported_on(SYSTEM) {
            return Err(Error::UnsupportedSystem { agent: agent.name.clone(), system: SYSTEM });
        }
        let project = std::path::absolute(project)
            .ok()
            .filter(|path| path.is_dir())
            .ok_or_else(|| Error::InvalidProject(project.to_path_buf()))?;
        let program = agent.locate()?;

        let data = self.paths.prepare_agent_data(&account.name, &agent.id)?;
        for folder in &agent.folders {
            let mut path = data.clone();
            for part in Path::new(folder) {
                path.push(part);
                private_folder(&path)?;
            }
        }
        let data_text = data.to_str().ok_or_else(|| Error::UnusablePath(data.clone()))?;

        let mut env = environment::clean(inherited, self.catalog.agents());
        for key in account.keys.iter().filter(|key| key.agent == agent.id) {
            let value = self.keys.get(&account.name, &key.agent, &key.variable)?;
            environment::set(&mut env, &key.variable, value);
        }
        for (name, value) in agent.env_for(data_text) {
            environment::set(&mut env, &name, value);
        }
        if let Some(opener) = self.link_opener.as_ref().filter(|_| !agent.sign_in_hosts.is_empty()) {
            browser::redirect(&mut env, opener, &agent.sign_in_hosts);
        }
        let keyring_args =
            if needs_keyring_args(&env) { agent.keyring_args.clone() } else { Vec::new() };
        let args = agent
            .args_for(data_text)
            .into_iter()
            .chain(keyring_args)
            .map(OsString::from)
            .chain(args.iter().cloned())
            .collect();
        Ok(Launch { program, args, env, project, data })
    }

    /// Starts an agent. A terminal agent takes over this terminal until it ends.
    /// `starting` runs just before that, for example to set the window title.
    pub fn run(
        &self,
        account: &Account,
        agent: &Agent,
        project: &Path,
        args: &[OsString],
        starting: impl FnOnce(&Session),
    ) -> Result<Outcome> {
        let launch = self.prepare(account, agent, project, args, environment::inherited())?;
        Accounts::new(self.paths).add_agent(&account.name, agent)?;
        match agent.kind {
            Kind::Terminal => self.run_terminal(account, agent, &launch, starting),
            Kind::Desktop => self.open_desktop(account, agent, &launch),
        }
    }

    /// Runs the agent below the account row. Otherwise replaces this process with
    /// the agent, so the terminal, signals and exit code all belong to it.
    #[cfg(unix)]
    fn run_terminal(
        &self,
        account: &Account,
        agent: &Agent,
        launch: &Launch,
        starting: impl FnOnce(&Session),
    ) -> Result<Outcome> {
        use std::os::unix::process::{CommandExt, ExitStatusExt};
        let failed = |source| Error::LaunchFailed { agent: agent.name.clone(), source };
        if self.account_row && crate::pty::available() {
            let mut env = launch.env.clone();
            for (name, value) in &agent.full_screen_env {
                environment::set(&mut env, name, value);
            }
            let child = crate::pty::Agent::start(launch, &env).map_err(failed)?;
            let session = match self.record(account, agent, launch, child.pid) {
                Ok(session) => Some(session),
                // It has already ended. What it wrote is still waiting to be shown.
                Err(Error::LaunchFailed { .. }) => None,
                Err(error) => {
                    child.abandon();
                    return Err(error);
                }
            };
            if let Some(session) = &session {
                starting(session);
            }
            let text = format!("{} - {}", account.name, agent.name);
            let code = child.attach(text, account.color.clone());
            if let Some(session) = &session {
                Sessions::new(self.paths).forget(session)?;
            }
            return Ok(Outcome::Finished(ExitStatus::from_raw((code.map_err(failed)? & 0xff) << 8)));
        }
        let session = self.record(account, agent, launch, std::process::id())?;
        starting(&session);
        let source = launch.command().exec();
        Sessions::new(self.paths).forget(&session)?;
        Err(Error::LaunchFailed { agent: agent.name.clone(), source })
    }

    #[cfg(not(unix))]
    fn run_terminal(
        &self,
        account: &Account,
        agent: &Agent,
        launch: &Launch,
        starting: impl FnOnce(&Session),
    ) -> Result<Outcome> {
        let failed = |source| Error::LaunchFailed { agent: agent.name.clone(), source };
        let mut child = launch.command().spawn().map_err(failed)?;
        let session = match self.record(account, agent, launch, child.id()) {
            Ok(session) => Some(session),
            // It ended before it could be recorded.
            Err(_) if matches!(child.try_wait(), Ok(Some(_))) => None,
            Err(error) => {
                end(&mut child, None);
                return Err(error);
            }
        };
        if let Some(session) = &session {
            starting(session);
        }
        let status = child.wait().map_err(failed)?;
        if let Some(session) = &session {
            Sessions::new(self.paths).forget(session)?;
        }
        Ok(Outcome::Finished(status))
    }

    fn open_desktop(&self, account: &Account, agent: &Agent, launch: &Launch) -> Result<Outcome> {
        // Held until the app has settled, so two accounts never start together.
        let _turn = self.paths.lock(&format!("start-{}", agent.id))?;
        let open = Sessions::new(self.paths)
            .list()?
            .into_iter()
            .find(|session| session.account == account.name && session.agent == agent.id);
        if let Some(session) = open {
            return Err(Error::AlreadyRunning {
                agent: agent.name.clone(),
                account: account.name.clone(),
                session: session.id,
            });
        }

        let mut child = process::detach(&mut launch.command())
            .spawn()
            .map_err(|source| Error::LaunchFailed { agent: agent.name.clone(), source })?;
        let session = match self.record(account, agent, launch, child.id()) {
            Ok(session) => session,
            Err(error) => {
                end(&mut child, None);
                return Err(error);
            }
        };
        if let Err(reason) = settle(agent, launch, &mut child) {
            if !end(&mut child, Some(session.process)) {
                // Still listed, so the user can see it and try again.
                return Err(Error::StopFailed(session.id));
            }
            Sessions::new(self.paths).forget(&session)?;
            return Err(Error::FolderIgnored {
                agent: agent.name.clone(),
                account: account.name.clone(),
                reason,
            });
        }
        Ok(Outcome::Opened(session))
    }

    fn record(&self, account: &Account, agent: &Agent, launch: &Launch, pid: u32) -> Result<Session> {
        let _lock = self.paths.lock("sessions")?;
        // The account may have been deleted while this session was being prepared.
        Accounts::new(self.paths).get(&account.name)?;
        let process = process::identify(pid).ok_or_else(|| Error::LaunchFailed {
            agent: agent.name.clone(),
            source: std::io::Error::other("it closed straight away"),
        })?;
        Sessions::new(self.paths).record(&account.name, &agent.id, &launch.project, process)
    }

    /// Asks the agent itself whether the account has a saved login. The agent may
    /// not check that the login still works. Returns `None` if
    /// it has no such command or didn't answer. Its output is discarded.
    pub fn has_login(&self, account: &Account, agent: &Agent) -> Result<Option<bool>> {
        if agent.status_args.is_empty() {
            return Ok(None);
        }
        let args: Vec<OsString> = agent.status_args.iter().map(OsString::from).collect();
        let launch = self.prepare(account, agent, self.paths.root(), &args, environment::inherited())?;
        let mut child = process::without_window(&mut launch.command())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|source| Error::LaunchFailed { agent: agent.name.clone(), source })?;
        let deadline = Instant::now() + STATUS_LIMIT;
        while Instant::now() < deadline {
            match child.try_wait() {
                Ok(Some(status)) => return Ok(Some(status.success())),
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => break,
            }
        }
        end(&mut child, None);
        Ok(None)
    }
}

/// Stops a process we started, with everything it started. Returns whether it worked.
/// Pass its recorded identity if there is one.
fn end(child: &mut Child, recorded: Option<ProcessId>) -> bool {
    // Until its exit has been collected, no other process can be given its ID.
    let not_collected = !matches!(child.try_wait(), Ok(Some(_)));
    let id = recorded.or_else(|| not_collected.then(|| process::identify(child.id())).flatten());
    let stopped = id.is_none_or(process::stop);
    // Clears its entry in the process table, without waiting for one that is stuck.
    let _ = child.try_wait();
    stopped
}

/// Waits until a desktop app is visibly using the account's folder.
fn settle(agent: &Agent, launch: &Launch, child: &mut Child) -> std::result::Result<(), String> {
    let started = Instant::now();
    let gap = Duration::from_secs(agent.start_gap_seconds);
    let link = agent.running_link.as_ref().map(|link| launch.data.join(link));
    loop {
        if let Ok(Some(_)) = child.try_wait() {
            return Err(
                "It closed during startup, or handed over to a copy that was already open.".into()
            );
        }
        let in_use = link.as_ref().is_none_or(|link| points_to(link, child.id()));
        if in_use && started.elapsed() >= gap {
            return Ok(());
        }
        if started.elapsed() >= gap + DESKTOP_START_LIMIT {
            return Err(format!(
                "The folder wasn't in use after {} seconds.",
                started.elapsed().as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn points_to(link: &Path, pid: u32) -> bool {
    std::fs::read_link(link).is_ok_and(|target| target.to_string_lossy().ends_with(&format!("-{pid}")))
}

fn needs_keyring_args(env: &[(OsString, OsString)]) -> bool {
    let is_kde = env.iter().any(|(name, value)| {
        name == "XDG_CURRENT_DESKTOP" && value.to_string_lossy().split(':').any(|part| part == "KDE")
    });
    cfg!(target_os = "linux") && !is_kde
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoKeys;

    impl KeyStore for NoKeys {
        fn get(&self, account: &str, _: &str, variable: &str) -> Result<String> {
            Ok(format!("{account}:{variable}"))
        }
        fn set(&self, _: &str, _: &str, _: &str, _: &str) -> Result<()> {
            Ok(())
        }
        fn delete(&self, _: &str, _: &str, _: &str) -> Result<()> {
            Ok(())
        }
    }

    struct Setup {
        folder: tempfile::TempDir,
        paths: Paths,
        catalog: Catalog,
    }

    impl Setup {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let paths = Paths::open(folder.path().join("home")).unwrap();
            Self { folder, paths, catalog: Catalog::built_in().unwrap() }
        }

        /// A built-in agent whose program is this test, which always exists.
        fn agent(&self, id: &str) -> Agent {
            let mut agent = self.catalog.get(id).unwrap().clone();
            agent.command = vec![std::env::current_exe().unwrap().display().to_string()];
            agent.supported_on.clear();
            agent
        }

        fn prepare(&self, account: &Account, agent: &Agent, args: &[&str]) -> Result<Launch> {
            let launcher = Launcher {
                paths: &self.paths,
                catalog: &self.catalog,
                keys: &NoKeys,
                link_opener: None,
                account_row: false,
            };
            let args: Vec<OsString> = args.iter().map(OsString::from).collect();
            let inherited = [
                ("PATH", "/bin"),
                ("ANTHROPIC_API_KEY", "leak"),
                ("OPENAI_API_KEY", "leak"),
                ("CLAUDE_CONFIG_DIR", "leak"),
            ];
            let inherited = inherited.map(|(name, value)| (name.into(), value.into()));
            launcher.prepare(account, agent, self.folder.path(), &args, inherited)
        }

        fn account(&self, name: &str, isolation: Isolation) -> Account {
            Accounts::new(&self.paths).create(name, isolation).unwrap()
        }
    }

    fn value(launch: &Launch, name: &str) -> Option<String> {
        let found = launch.env.iter().find(|(known, _)| known == name)?;
        Some(found.1.to_string_lossy().into_owned())
    }

    #[test]
    fn every_agent_is_pointed_at_the_account_folder() {
        let setup = Setup::new();
        let account = setup.account("Work", Isolation::Profile);
        for (id, variable, inside) in [
            ("claude", "CLAUDE_CONFIG_DIR", ""),
            ("codex", "CODEX_HOME", ""),
            ("grok", "GROK_HOME", ""),
            ("gemini", "GEMINI_CLI_HOME", ""),
            ("claude-desktop", "CLAUDE_CONFIG_DIR", "/claude"),
        ] {
            let launch = setup.prepare(&account, &setup.agent(id), &[]).unwrap();
            let data = setup.paths.account("Work").unwrap().join(id);
            assert_eq!(launch.data, data);
            let expected = format!("{}{inside}", data.display());
            assert_eq!(value(&launch, variable), Some(expected), "{id}");
            assert!(!launch.env.iter().any(|(_, value)| value == "leak"), "{id}");
            assert_eq!(value(&launch, "PATH").as_deref(), Some("/bin"));
        }
    }

    #[test]
    fn logins_stay_out_of_the_shared_keyring() {
        let setup = Setup::new();
        let account = setup.account("Work", Isolation::Profile);
        let gemini = setup.prepare(&account, &setup.agent("gemini"), &[]).unwrap();
        assert_eq!(value(&gemini, "GEMINI_FORCE_FILE_STORAGE").as_deref(), Some("true"));
        let codex = setup.prepare(&account, &setup.agent("codex"), &[]).unwrap();
        for setting in ["cli_auth_credentials_store", "mcp_oauth_credentials_store"] {
            assert!(codex.args.contains(&format!("{setting}=\"file\"").into()));
        }
    }

    #[test]
    fn desktop_app_gets_its_own_data_folder_argument() {
        let setup = Setup::new();
        let account = setup.account("Work", Isolation::Profile);
        let launch = setup.prepare(&account, &setup.agent("claude-desktop"), &[]).unwrap();
        let expected = format!("--user-data-dir={}/app", launch.data.display());
        assert_eq!(launch.args[0], OsString::from(expected));
        assert!(launch.data.join("app").is_dir());
    }

    #[test]
    fn keyring_arguments_are_for_linux_desktops_other_than_kde() {
        let on = |desktop: &str| needs_keyring_args(&[("XDG_CURRENT_DESKTOP".into(), desktop.into())]);
        let linux = cfg!(target_os = "linux");
        assert_eq!([on("Hyprland"), on("ubuntu:GNOME"), needs_keyring_args(&[])], [linux; 3]);
        assert!(!on("KDE") && !on("X-Custom:KDE"));

        let setup = Setup::new();
        let account = setup.account("Work", Isolation::Profile);
        let launch = setup.prepare(&account, &setup.agent("claude-desktop"), &[]).unwrap();
        assert_eq!(launch.args.contains(&"--password-store=gnome-libsecret".into()), linux);
    }

    #[test]
    fn arguments_are_passed_through_unchanged() {
        let setup = Setup::new();
        let account = setup.account("Work", Isolation::Profile);
        let hostile = ["$(touch x)", "a b", "; rm -rf /", "\"quoted\"", "{data}"];
        let launch = setup.prepare(&account, &setup.agent("grok"), &hostile).unwrap();
        assert_eq!(launch.args, hostile.map(OsString::from));
    }

    #[test]
    fn a_saved_key_goes_only_to_its_own_agent() {
        let setup = Setup::new();
        setup.account("Work", Isolation::Profile);
        let accounts = Accounts::new(&setup.paths);
        let codex = setup.agent("codex");
        accounts.set_key(&NoKeys, "Work", &codex, "OPENAI_API_KEY", "x").unwrap();
        let account = accounts.get("Work").unwrap();
        let launch = setup.prepare(&account, &codex, &[]).unwrap();
        assert_eq!(value(&launch, "OPENAI_API_KEY").as_deref(), Some("Work:OPENAI_API_KEY"));
        let launch = setup.prepare(&account, &setup.agent("claude"), &[]).unwrap();
        assert_eq!(value(&launch, "OPENAI_API_KEY"), None);
    }

    #[test]
    fn container_accounts_never_fall_back_to_profile_mode() {
        let setup = Setup::new();
        let account = setup.account("Work", Isolation::Container);
        let result = setup.prepare(&account, &setup.agent("claude"), &[]);
        assert!(matches!(result, Err(Error::ContainerUnavailable(_))));
        assert!(!setup.paths.account("Work").unwrap().exists());
    }

    #[test]
    fn explains_a_missing_agent_or_project() {
        let setup = Setup::new();
        let account = setup.account("Work", Isolation::Profile);
        let mut agent = setup.agent("claude");
        agent.command = vec!["multidock-no-such-program".into()];
        assert!(matches!(setup.prepare(&account, &agent, &[]), Err(Error::AgentNotFound { .. })));
        let launcher = Launcher {
            paths: &setup.paths,
            catalog: &setup.catalog,
            keys: &NoKeys,
            link_opener: None,
            account_row: false,
        };
        let missing = setup.folder.path().join("missing");
        let result = launcher.prepare(&account, &setup.agent("claude"), &missing, &[], []);
        assert!(matches!(result, Err(Error::InvalidProject(_))));
    }
}
