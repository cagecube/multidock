use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("\"{name}\" can't be used as an account name: {reason}")]
    InvalidName { name: String, reason: &'static str },
    #[error("There is no account called \"{0}\"")]
    UnknownAccount(String),
    #[error("\"{0}\" already exists, or is too similar to an existing account name")]
    AccountExists(String),
    #[error("\"{0}\" still has running sessions. Stop them first")]
    AccountBusy(String),
    #[error("\"{0}\" changed since you confirmed deleting it. Check what will be removed again")]
    AccountChanged(String),
    #[error("The accounts have changed meanwhile, so nothing was deleted. Try again")]
    AccountsChanged,
    #[error("There is no agent called \"{id}\". Available agents: {available}")]
    UnknownAgent { id: String, available: String },
    #[error("The agent file {file} has a problem: {reason}")]
    InvalidAgent { file: String, reason: String },
    #[error("{agent} isn't installed, or isn't on your PATH. Multidock looked for: {looked_for}")]
    AgentNotFound { agent: String, looked_for: String },
    #[error("Multidock doesn't support {agent} on {system} yet")]
    UnsupportedSystem { agent: String, system: &'static str },
    #[error(
        "\"{0}\" uses Container mode, which isn't built yet. Multidock won't run it in Profile mode instead"
    )]
    ContainerUnavailable(String),
    #[error("{agent} is already running for \"{account}\" (session {session})")]
    AlreadyRunning { agent: String, account: String, session: String },
    #[error("{agent} didn't use the folder for \"{account}\", so Multidock stopped it. {reason}")]
    FolderIgnored { agent: String, account: String, reason: String },
    #[error("Couldn't start {agent}: {source}")]
    LaunchFailed { agent: String, source: std::io::Error },
    #[error("There is no running session called \"{0}\". Run \"multidock list\" to see them")]
    UnknownSession(String),
    #[error("Session {0} didn't stop")]
    StopFailed(String),
    #[error("The project folder {0} doesn't exist or isn't a folder")]
    InvalidProject(PathBuf),
    #[error("{0} is a link. Multidock only uses real folders for account data")]
    LinkedFolder(PathBuf),
    #[error("The path {0} contains characters Multidock can't pass to an agent")]
    UnusablePath(PathBuf),
    #[error("Couldn't find your user data folder. Set MULTIDOCK_HOME to a full path")]
    NoDataFolder,
    #[error("MULTIDOCK_HOME must be a full path, not {0}")]
    RelativeHome(PathBuf),
    #[error("Couldn't restrict {path} to your user: {reason}")]
    Permissions { path: PathBuf, reason: String },
    #[error("{path} can't be read: {reason}")]
    Corrupt { path: PathBuf, reason: String },
    #[error("{agent} doesn't use an API key variable called {variable}")]
    UnknownKeyVariable { agent: String, variable: String },
    #[error("The system keychain didn't give access to {variable} for \"{account}\": {reason}")]
    KeyUnavailable { account: String, variable: String, reason: String },
    #[error("\"{0}\" is used by an account. Remove it from every account first")]
    AgentInUse(String),
    #[error("{0} is part of Multidock and can't be removed")]
    BuiltInAgent(String),
    #[error("{0} can't be added: {1}")]
    AgentRefused(String, String),
    #[error("\"{0}\" isn't a color such as #2563eb")]
    InvalidColor(String),
    #[error("No supported terminal was found. Install one, such as Alacritty, kitty or GNOME Terminal")]
    NoTerminal,
    #[error("Couldn't open {terminal}: {source}")]
    TerminalFailed { terminal: &'static str, source: std::io::Error },
    #[error("Multidock can't create a shortcut with this folder or name")]
    NoShortcutFolder,
    #[error("Couldn't create the shortcut: {0}")]
    Shortcut(String),
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
}

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>) -> impl FnOnce(std::io::Error) -> Error {
        let path = path.into();
        move |source| Error::Io { path, source }
    }
}
