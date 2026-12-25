use std::ffi::OsString;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use clap::{Parser, Subcommand};
use multidock_core::account::{Account, Accounts, Isolation};
use multidock_core::agent::{Catalog, SYSTEM};
use multidock_core::browser::{self, PrivateBrowser};
use multidock_core::keys::SystemKeychain;
use multidock_core::launch::{Launcher, Outcome};
use multidock_core::paths::Paths;
use multidock_core::session::Sessions;
use multidock_core::terminal::Request;
use multidock_core::{Error, Result, environment};

const PROFILE_NOTICE: &str = "Profile mode keeps each account's login, settings and sessions separate. \
It isn't a sandbox: agents run as you and can read the same files.";

/// An agent that fails within this time didn't really start.
const FAILED_START: Duration = Duration::from_secs(5);

/// Run several AI agent accounts at the same time.
#[derive(Parser)]
#[command(name = "multidock", version, about, after_help = PROFILE_NOTICE)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Start an agent under an account, in this terminal
    Run {
        /// Agent to start, such as claude, codex, grok, gemini or claude-desktop
        agent: String,
        /// Account name, such as Work
        account: String,
        /// Project folder [default: the current folder]
        #[arg(long, value_name = "PATH")]
        project: Option<PathBuf>,
        /// Leave out the row that names the account
        #[arg(long)]
        no_account_row: bool,
        /// Keep the window open to show an error
        #[arg(long, hide = true)]
        pause_on_error: bool,
        /// Arguments for the agent
        #[arg(last = true)]
        args: Vec<OsString>,
    },
    /// Start what a Multidock shortcut file describes
    #[command(hide = true)]
    OpenFile { file: PathBuf },
    /// List running sessions
    List,
    /// Stop a session
    Stop {
        /// Session name from "multidock list"
        session: String,
    },
    /// Check agents, accounts and this computer
    Doctor,
    /// Delete every account and everything else Multidock saved
    RemoveData {
        /// Don't ask first
        #[arg(long)]
        yes: bool,
    },
}

fn main() -> ExitCode {
    // Agents run `multidock <link>` to open a web page.
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if let Some(link) = browser::requested_link(&args) {
        return open_link(&link);
    }
    let result = match Cli::parse().command {
        Commands::Run { agent, account, project, no_account_row, pause_on_error, args } => {
            let start = || run(&agent, &account, project, !no_account_row, &args);
            if pause_on_error { pause(start) } else { start() }
        }
        Commands::OpenFile { file } => pause(|| open_file(&file)),
        Commands::List => list(),
        Commands::Stop { session } => stop(&session),
        Commands::Doctor => doctor(),
        Commands::RemoveData { yes } => remove_data(yes),
    };
    result.unwrap_or_else(|error| {
        eprintln!("multidock: {}", printable(&error.to_string()));
        ExitCode::FAILURE
    })
}

/// Shows an error until the user has read it, because the window closes with us.
fn pause(start: impl FnOnce() -> Result<ExitCode>) -> Result<ExitCode> {
    let started = Instant::now();
    let result = start();
    let message = match &result {
        Err(error) => Some(error.to_string()),
        // Later on, the user has most likely closed the agent.
        Ok(code) if *code != ExitCode::SUCCESS && started.elapsed() < FAILED_START => {
            Some("The agent closed with an error.".to_string())
        }
        Ok(_) => None,
    };
    if let Some(message) = message
        && std::io::stdin().is_terminal()
    {
        eprintln!("multidock: {}", printable(&message));
        eprintln!("Press Enter to close.");
        let _ = std::io::stdin().read_line(&mut String::new());
        return Ok(ExitCode::FAILURE);
    }
    result
}

fn open_file(file: &Path) -> Result<ExitCode> {
    let request = Request::from_file(file)?;
    let args: Vec<OsString> = request.args.into_iter().map(OsString::from).collect();
    run(&request.agent, &request.account, Some(request.project), true, &args)
}

fn open_link(link: &str) -> ExitCode {
    match browser::open(link) {
        Ok(true) => {}
        // Reporting failure would make some agents open a normal window instead.
        Ok(false) => eprintln!(
            "multidock: No browser that can open a private window was found. \
             Open this sign-in link in a private window yourself: {}",
            printable(link)
        ),
        Err(error) => {
            eprintln!("multidock: Couldn't open this link: {error}\n{}", printable(link));
        }
    }
    ExitCode::SUCCESS
}

fn run(
    agent: &str,
    account: &str,
    project: Option<PathBuf>,
    account_row: bool,
    args: &[OsString],
) -> Result<ExitCode> {
    let paths = Paths::from_system()?;
    let catalog = Catalog::load(&paths)?;
    let agent = catalog.get(agent)?;
    // Checked first, so a missing agent never leaves a new, empty account behind.
    agent.locate()?;
    let account = match Accounts::new(&paths).get(account) {
        Err(Error::UnknownAccount(name)) => match offer_to_create(&paths, &name)? {
            Some(account) => account,
            None => return Ok(ExitCode::FAILURE),
        },
        result => result?,
    };
    if !agent.separates_accounts() {
        eprintln!(
            "multidock: {} has no {{data}} setting, so all accounts share its login and settings.",
            agent.name
        );
    }
    if !agent.is_tested_on(SYSTEM) {
        eprintln!("multidock: {} hasn't been tested with Multidock on {SYSTEM}.", agent.name);
    }
    #[cfg(windows)]
    let _ = ctrlc::set_handler(|| {}); // Ctrl+C is for the agent, not for Multidock.

    let launcher = Launcher {
        paths: &paths,
        catalog: &catalog,
        keys: &SystemKeychain,
        link_opener: std::env::current_exe().ok(),
        account_row,
    };
    let project = project.unwrap_or_else(|| PathBuf::from("."));
    let outcome = launcher.run(&account, agent, &project, args, |_| {
        let mut output = std::io::stdout();
        if output.is_terminal() {
            let _ = write!(output, "\x1b]0;{} - {}\x07", account.name, agent.name);
            let _ = output.flush();
        }
    })?;
    Ok(match outcome {
        Outcome::Finished(status) if status.success() => ExitCode::SUCCESS,
        Outcome::Finished(status) => {
            let code = status.code().and_then(|code| u8::try_from(code).ok()).filter(|code| *code != 0);
            ExitCode::from(code.unwrap_or(1))
        }
        Outcome::Opened(session) => {
            println!("Opened {} for {} (session {}).", agent.name, account.name, session.id);
            ExitCode::SUCCESS
        }
    })
}

/// Asks before creating an account, so a typing mistake doesn't add one.
fn offer_to_create(paths: &Paths, name: &str) -> Result<Option<Account>> {
    let input = std::io::stdin();
    if !input.is_terminal() {
        return Err(Error::UnknownAccount(name.to_string()));
    }
    eprintln!("There is no account called \"{name}\" yet.");
    eprintln!("{PROFILE_NOTICE}");
    eprint!("Create \"{name}\" in Profile mode? [y/N] ");
    let mut answer = String::new();
    let answered = input.read_line(&mut answer).is_ok();
    if !answered || !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        eprintln!("No account was created.");
        return Ok(None);
    }
    Accounts::new(paths).create(name, Isolation::Profile).map(Some)
}

fn list() -> Result<ExitCode> {
    let paths = Paths::from_system()?;
    let sessions = Sessions::new(&paths).list()?;
    if sessions.is_empty() {
        println!("No sessions are running.");
        return Ok(ExitCode::SUCCESS);
    }
    let mut rows = vec![["SESSION", "ACCOUNT", "AGENT", "TIME", "PROJECT"].map(String::from)];
    rows.extend(sessions.iter().map(|session| {
        [
            session.id.clone(),
            session.account.clone(),
            session.agent.clone(),
            duration(session.running_time()),
            printable(&session.project.display().to_string()),
        ]
    }));
    let widths: Vec<usize> =
        (0..4).map(|column| rows.iter().map(|row| row[column].len()).max().unwrap_or(0)).collect();
    for row in rows {
        for (cell, width) in row.iter().zip(&widths) {
            print!("{cell:width$}  ");
        }
        println!("{}", row[4]);
    }
    Ok(ExitCode::SUCCESS)
}

fn stop(id: &str) -> Result<ExitCode> {
    let paths = Paths::from_system()?;
    let session = Sessions::new(&paths).stop(id)?;
    println!("Stopped {}.", session.id);
    Ok(ExitCode::SUCCESS)
}

fn remove_data(confirmed: bool) -> Result<ExitCode> {
    let paths = Paths::from_system()?;
    let accounts = Accounts::new(&paths).list()?;
    let root = printable(&paths.root().display().to_string());
    println!("This deletes for good, with every login, setting and agent history inside:");
    for account in &accounts {
        let keys = match account.keys.len() {
            0 => String::new(),
            1 => ", and 1 key in the system keychain".to_string(),
            count => format!(", and {count} keys in the system keychain"),
        };
        println!("  Account {}{keys}", account.name);
    }
    println!("  Multidock's data in {root}");
    if std::fs::read_dir(paths.custom_agents()).is_ok_and(|mut files| files.next().is_some()) {
        println!("  The agent files you added there");
    }
    println!("Installed agents, projects and shortcuts stay.");
    if !confirmed {
        if !std::io::stdin().is_terminal() {
            eprintln!("multidock: Nothing was deleted. Add --yes to delete without a question.");
            return Ok(ExitCode::FAILURE);
        }
        print!("Type \"delete\" to continue: ");
        let _ = std::io::stdout().flush();
        let mut answer = String::new();
        let _ = std::io::stdin().read_line(&mut answer);
        if answer.trim() != "delete" {
            println!("Nothing was deleted.");
            return Ok(ExitCode::FAILURE);
        }
    }
    Accounts::delete_everything(&SystemKeychain, paths, &accounts)?;
    println!("Deleted. If the Multidock app is open, close it and open it again.");
    Ok(ExitCode::SUCCESS)
}

fn doctor() -> Result<ExitCode> {
    let paths = Paths::from_system()?;
    let catalog = Catalog::load(&paths)?;
    println!("Multidock {} on {SYSTEM}", env!("CARGO_PKG_VERSION"));
    println!(
        "Account data: {} (only your user can open it)",
        printable(&paths.root().display().to_string())
    );
    println!("{PROFILE_NOTICE}");

    match PrivateBrowser::find() {
        Some(browser) => println!("Sign-in pages: private window in {}", browser.name),
        None => println!("Sign-in pages: no browser found that can open a private window"),
    }

    println!("\nAgents");
    for agent in catalog.agents() {
        let state = if !agent.is_supported_on(SYSTEM) {
            format!("not supported on {SYSTEM} yet")
        } else {
            match agent.locate() {
                Ok(path) if agent.is_tested_on(SYSTEM) => path.display().to_string(),
                Ok(path) => format!("{} (not tested on {SYSTEM})", path.display()),
                Err(_) => "not installed".to_string(),
            }
        };
        println!("  {:15} {}", agent.id, printable(&state));
        if !agent.separates_accounts() {
            println!("  {:15} Warning: accounts share this agent's login and settings.", "");
        }
        if let Some(note) = &agent.note {
            println!("  {:15} {}", "", printable(note));
        }
    }

    println!("\nAccounts");
    let accounts = Accounts::new(&paths).list()?;
    if accounts.is_empty() {
        println!("  None yet. \"multidock run <agent> <account>\" offers to create one.");
    }
    let launcher = Launcher {
        paths: &paths,
        catalog: &catalog,
        keys: &SystemKeychain,
        link_opener: std::env::current_exe().ok(),
        account_row: false,
    };
    for account in &accounts {
        let mode = match account.isolation {
            Isolation::Profile => "Profile mode",
            Isolation::Container => "Container mode, not built yet",
        };
        println!("  {} ({mode})", account.name);
        for id in &account.agents {
            let state = match catalog.get(id).and_then(|agent| launcher.has_login(account, agent)) {
                Ok(Some(true)) => "has a saved login".to_string(),
                Ok(Some(false)) => "no saved login".to_string(),
                Ok(None) => "login unknown, open the agent to check".to_string(),
                Err(error) => error.to_string(),
            };
            println!("    {id:15} {}", printable(&state));
        }
    }

    let mut removed: Vec<String> = std::env::vars_os()
        .map(|(name, _)| name.to_string_lossy().into_owned())
        .filter(|name| environment::is_removed(name, catalog.agents()))
        .collect();
    removed.sort();
    println!("\nVariables in this terminal that sessions won't inherit");
    if removed.is_empty() {
        println!("  None");
    }
    for name in removed {
        println!("  {}", printable(&name));
    }
    Ok(ExitCode::SUCCESS)
}

fn duration(time: Duration) -> String {
    let minutes = time.as_secs() / 60;
    match (minutes / 60, minutes % 60) {
        (0, 0) => format!("{}s", time.as_secs()),
        (0, minutes) => format!("{minutes}m"),
        (hours, minutes) => format!("{hours}h {minutes}m"),
    }
}

/// Stops text from a file or folder name from sending control codes to the terminal.
fn printable(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { '?' } else { c }).collect()
}
