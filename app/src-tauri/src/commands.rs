//! What the window can ask for. Every rule lives in `multidock-core`.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use multidock_core::account::{Account, Accounts, COLORS, Isolation, KeyRef, Removal};
use multidock_core::agent::{Agent, Catalog, CustomAgent, Kind, SYSTEM};
use multidock_core::browser::{self, PrivateBrowser};
use multidock_core::environment;
use multidock_core::keys::SystemKeychain;
use multidock_core::launch::Launcher;
use multidock_core::paths::Paths;
use multidock_core::session::Sessions;
use multidock_core::settings::{Settings, Theme};
use multidock_core::shortcut;
use multidock_core::terminal::{Request, Terminal};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::{App, multidock, tray, update};

/// Errors reach the window as text to show.
type Reply<T> = Result<T, String>;

fn text(error: impl ToString) -> String {
    error.to_string()
}

impl App {
    fn paths(&self) -> Reply<&Paths> {
        self.paths.as_ref().map_err(Clone::clone)
    }
}

#[derive(Serialize)]
pub struct Overview {
    pub accounts: Vec<AccountView>,
    pub agents: Vec<AgentView>,
    sessions: Vec<SessionView>,
}

#[derive(Serialize)]
pub struct AccountView {
    #[serde(flatten)]
    pub account: Account,
    project: PathBuf,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentView {
    pub id: String,
    pub name: String,
    kind: Kind,
    /// Why it can't start on this computer.
    pub problem: Option<String>,
    tested: bool,
    separates_accounts: bool,
    can_sign_in: bool,
    custom: bool,
    note: Option<String>,
    api_key_env: Vec<String>,
}

#[derive(Serialize)]
struct SessionView {
    id: String,
    account: String,
    agent: String,
    project: PathBuf,
    seconds: u64,
}

impl AgentView {
    fn new(agent: &Agent) -> Self {
        let problem = if agent.is_supported_on(SYSTEM) {
            agent.locate().err().map(text)
        } else {
            Some(format!("Multidock doesn't support {} on this system yet", agent.name))
        };
        Self {
            id: agent.id.clone(),
            name: agent.name.clone(),
            kind: agent.kind,
            problem,
            tested: agent.is_tested_on(SYSTEM),
            separates_accounts: agent.separates_accounts(),
            can_sign_in: !agent.sign_in_args.is_empty(),
            custom: agent.custom,
            note: agent.note.clone(),
            api_key_env: agent.api_key_env.clone(),
        }
    }
}

/// The account's own project folder, or the home folder.
fn project_for(settings: &Settings, account: &str) -> PathBuf {
    settings.project(account).cloned().or_else(std::env::home_dir).unwrap_or_default()
}

pub fn read_overview(paths: &Paths) -> multidock_core::Result<Overview> {
    let settings = Settings::load(paths)?;
    let sessions = Sessions::new(paths).list()?.into_iter().map(|session| SessionView {
        seconds: session.running_time().as_secs(),
        id: session.id,
        account: session.account,
        agent: session.agent,
        project: session.project,
    });
    Ok(Overview {
        accounts: Accounts::new(paths)
            .list()?
            .into_iter()
            .map(|account| AccountView { project: project_for(&settings, &account.name), account })
            .collect(),
        agents: Catalog::load(paths)?.agents().iter().map(AgentView::new).collect(),
        sessions: sessions.collect(),
    })
}

#[tauri::command(async)]
pub fn overview(app: AppHandle, state: State<App>) -> Reply<Overview> {
    let overview = read_overview(state.paths()?).map_err(text)?;
    tray::update(&app, &overview);
    Ok(overview)
}

#[derive(Serialize)]
pub struct System {
    version: &'static str,
    folder: PathBuf,
    colors: [&'static str; 6],
    /// The browser that opens sign-in pages in a private window.
    browser: Option<&'static str>,
    terminals: Vec<Terminal>,
    settings: Settings,
}

#[tauri::command(async)]
pub fn system(state: State<App>) -> Reply<System> {
    let paths = state.paths()?;
    Ok(System {
        version: env!("CARGO_PKG_VERSION"),
        folder: paths.root().to_path_buf(),
        colors: COLORS,
        browser: PrivateBrowser::find().map(|browser| browser.name),
        terminals: Terminal::installed(),
        settings: Settings::load(paths).map_err(text)?,
    })
}

#[tauri::command(async)]
pub fn save_settings(
    state: State<App>,
    theme: Theme,
    terminal: Option<String>,
    check_updates: bool,
) -> Reply<Settings> {
    Settings::change(state.paths()?, |settings| {
        settings.theme = theme;
        settings.terminal = terminal;
        settings.check_updates = check_updates;
    })
    .map_err(text)
}

#[tauri::command(async)]
pub fn check_update() -> Reply<Option<update::Update>> {
    update::check()
}

#[tauri::command(async)]
pub fn open_update_page() -> Reply<()> {
    browser::open_normally(&update::page()).map_err(text)
}

#[tauri::command(async)]
pub fn create_account(
    state: State<App>,
    name: String,
    color: String,
    isolation: Isolation,
    agents: Vec<String>,
) -> Reply<()> {
    if isolation == Isolation::Container {
        return Err("Container mode isn't built yet. No account was created.".into());
    }
    let paths = state.paths()?;
    let name = name.trim();
    let catalog = Catalog::load(paths).map_err(text)?;
    let agents = choose(&catalog, &agents)?;
    Accounts::new(paths).create_with(name, isolation, Some(&color), &agents).map_err(text)?;
    // A deleted account with this name may have left its folder choice behind.
    Settings::set_project(paths, name, None).map(drop).map_err(text)
}

fn choose<'a>(catalog: &'a Catalog, ids: &[String]) -> Reply<Vec<&'a Agent>> {
    ids.iter().map(|id| catalog.get(id)).collect::<Result<_, _>>().map_err(text)
}

#[tauri::command(async)]
pub fn edit_account(state: State<App>, name: String, color: String, agents: Vec<String>) -> Reply<()> {
    let paths = state.paths()?;
    let catalog = Catalog::load(paths).map_err(text)?;
    Accounts::new(paths).edit(&name, &color, &choose(&catalog, &agents)?).map_err(text)
}

#[tauri::command(async)]
pub fn removal(state: State<App>, name: String) -> Reply<Removal> {
    Accounts::new(state.paths()?).removal(&name).map_err(text)
}

/// `confirmed` is the list that the user saw, so nothing else is ever removed.
#[tauri::command(async)]
pub fn delete_account(state: State<App>, name: String, confirmed: Removal) -> Reply<()> {
    let paths = state.paths()?;
    Accounts::new(paths).delete(&SystemKeychain, &name, &confirmed).map_err(text)?;
    Settings::set_project(paths, &name, None).map(drop).map_err(text)
}

#[tauri::command(async)]
pub fn set_project(state: State<App>, name: String, project: PathBuf) -> Reply<()> {
    if !project.is_absolute() || !project.is_dir() {
        return Err(text(multidock_core::Error::InvalidProject(project)));
    }
    Settings::set_project(state.paths()?, &name, Some(project)).map(drop).map_err(text)
}

#[tauri::command(async)]
pub fn start(app: AppHandle, agent: String, account: String, sign_in: bool) -> Reply<()> {
    start_agent(&app, &agent, &account, sign_in)
}

/// Blocks until a terminal was asked to open, or a desktop agent has settled.
pub fn start_agent(app: &AppHandle, agent: &str, account: &str, sign_in: bool) -> Reply<()> {
    let state = app.state::<App>();
    let paths = state.paths()?;
    let catalog = Catalog::load(paths).map_err(text)?;
    let agent = catalog.get(agent).map_err(text)?;
    let account = Accounts::new(paths).get(account).map_err(text)?;
    let settings = Settings::load(paths).map_err(text)?;
    let multidock = multidock(paths)?;
    let request = Request {
        agent: agent.id.clone(),
        project: project_for(&settings, &account.name),
        args: if sign_in { agent.sign_in_args.clone() } else { Vec::new() },
        account: account.name,
    };

    // Finds most problems now, so the message appears here and not in a new terminal.
    let account = Accounts::new(paths).get(&request.account).map_err(text)?;
    let launcher = Launcher {
        paths,
        catalog: &catalog,
        keys: &SystemKeychain,
        link_opener: None,
        account_row: false,
    };
    launcher.prepare(&account, agent, &request.project, &[], environment::inherited()).map_err(text)?;

    match agent.kind {
        Kind::Terminal => Terminal::choose(settings.terminal.as_deref())
            .and_then(|terminal| terminal.open(paths, &multidock, &request))
            .map_err(text),
        Kind::Desktop => open_desktop(&multidock, &request),
    }
}

/// Runs `multidock`, which leaves the app open on its own and explains failures.
fn open_desktop(multidock: &std::path::Path, request: &Request) -> Reply<()> {
    let mut command = Command::new(multidock);
    command.args(request.args()).stdin(Stdio::null()).stdout(Stdio::null());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    let output = command.stderr(Stdio::piped()).output().map_err(text)?;
    if output.status.success() {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&output.stderr);
    let last = message.lines().last().unwrap_or("It closed without a message");
    Err(last.strip_prefix("multidock: ").unwrap_or(last).to_string())
}

#[tauri::command(async)]
pub fn stop(state: State<App>, session: String) -> Reply<()> {
    Sessions::new(state.paths()?).stop(&session).map(drop).map_err(text)
}

/// `None` when the agent can't say.
#[tauri::command(async)]
pub fn login_status(state: State<App>, agent: String, account: String) -> Reply<Option<bool>> {
    let paths = state.paths()?;
    let catalog = Catalog::load(paths).map_err(text)?;
    let account = Accounts::new(paths).get(&account).map_err(text)?;
    let launcher = Launcher {
        paths,
        catalog: &catalog,
        keys: &SystemKeychain,
        link_opener: None,
        account_row: false,
    };
    launcher.has_login(&account, catalog.get(&agent).map_err(text)?).map_err(text)
}

#[tauri::command(async)]
pub fn set_key(
    state: State<App>,
    account: String,
    agent: String,
    variable: String,
    value: String,
) -> Reply<()> {
    let paths = state.paths()?;
    let catalog = Catalog::load(paths).map_err(text)?;
    let agent = catalog.get(&agent).map_err(text)?;
    if value.trim().is_empty() {
        return Err("Enter the API key first".into());
    }
    Accounts::new(paths).set_key(&SystemKeychain, &account, agent, &variable, value.trim()).map_err(text)
}

#[tauri::command(async)]
pub fn remove_key(state: State<App>, account: String, key: KeyRef) -> Reply<()> {
    Accounts::new(state.paths()?).remove_key(&SystemKeychain, &account, &key).map_err(text)
}

#[tauri::command(async)]
pub fn create_shortcut(state: State<App>, agent: String, account: String) -> Reply<PathBuf> {
    let paths = state.paths()?;
    let catalog = Catalog::load(paths).map_err(text)?;
    let account = Accounts::new(paths).get(&account).map_err(text)?;
    let project = project_for(&Settings::load(paths).map_err(text)?, &account.name);
    shortcut::create(&multidock(paths)?, &account, catalog.get(&agent).map_err(text)?, &project)
        .map_err(text)
}

#[tauri::command(async)]
pub fn add_agent(state: State<App>, agent: CustomAgent) -> Reply<String> {
    agent.save(state.paths()?).map(|agent| agent.id).map_err(text)
}

#[tauri::command(async)]
pub fn remove_agent(state: State<App>, id: String) -> Reply<()> {
    Catalog::remove_custom(state.paths()?, &id).map_err(text)
}
