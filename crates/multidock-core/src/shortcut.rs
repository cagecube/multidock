//! Creates a shortcut that starts one agent under one account.

use std::path::{Path, PathBuf};

use crate::account::Account;
use crate::agent::{Agent, Kind};
use crate::terminal::Request;
use crate::{Error, Result};

/// Saves the shortcut where the system shows it: the app menu on Linux, the
/// desktop on macOS and Windows. Returns the file.
pub fn create(multidock: &Path, account: &Account, agent: &Agent, project: &Path) -> Result<PathBuf> {
    let folder = if cfg!(target_os = "linux") {
        dirs::data_dir().map(|data| data.join("applications"))
    } else {
        dirs::desktop_dir()
    };
    let folder = folder.ok_or(Error::NoShortcutFolder)?;
    std::fs::create_dir_all(&folder).map_err(Error::io(&folder))?;
    create_in(&folder, multidock, account, agent, project)
}

fn create_in(
    folder: &Path,
    multidock: &Path,
    account: &Account,
    agent: &Agent,
    project: &Path,
) -> Result<PathBuf> {
    let request = Request {
        agent: agent.id.clone(),
        account: account.name.clone(),
        project: project.to_path_buf(),
        args: Vec::new(),
    };
    save(folder, multidock, &request, agent)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn save(folder: &Path, multidock: &Path, request: &Request, agent: &Agent) -> Result<PathBuf> {
    let account = crate::name::folder_for(&request.account)?;
    let file = folder.join(format!("multidock-{account}-{}.desktop", agent.id));
    crate::paths::write_private(&file, desktop_entry(multidock, request, agent)?.as_bytes())?;
    Ok(file)
}

#[cfg(target_os = "macos")]
fn save(folder: &Path, multidock: &Path, request: &Request, agent: &Agent) -> Result<PathBuf> {
    let file = folder.join(format!("{} - {}.command", request.account, file_name(&agent.name)));
    crate::terminal::write_runnable(&file, &request.to_file(multidock)?)?;
    Ok(file)
}

#[cfg(windows)]
fn save(folder: &Path, multidock: &Path, request: &Request, agent: &Agent) -> Result<PathBuf> {
    let file = folder.join(format!("{} - {}.lnk", request.account, file_name(&agent.name)));
    let failed = |reason: String| Error::Shortcut(reason);
    let mut link = mslnk::ShellLink::new(multidock).map_err(|error| failed(error.to_string()))?;
    // Account names and agent IDs can't contain quotes or backslashes. The project
    // is the working folder, so it never becomes part of this text.
    link.set_arguments(Some(format!("run --pause-on-error {} \"{}\"", request.agent, request.account)));
    link.set_working_dir(Some(request.project.display().to_string()));
    link.create_lnk(&file).map_err(|error| failed(error.to_string()))?;
    Ok(file)
}

/// Agent names can hold characters that file names can't.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn file_name(text: &str) -> String {
    text.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '-' }).collect()
}

#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
fn desktop_entry(multidock: &Path, request: &Request, agent: &Agent) -> Result<String> {
    let mut exec = vec![argument(multidock)?];
    for arg in request.args() {
        exec.push(argument(Path::new(&arg))?);
    }
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName={} - {}\nComment=Start {} with the {} account\n\
         Exec={}\nTerminal={}\nIcon=multidock\nCategories=Development;\n",
        value(&request.account),
        value(&agent.name),
        value(&agent.name),
        value(&request.account),
        value(&exec.join(" ")),
        agent.kind == Kind::Terminal,
    ))
}

/// One quoted argument of an `Exec` line, as the Desktop Entry rules require.
fn argument(text: &Path) -> Result<String> {
    let text = text.to_str().filter(|text| !text.contains(char::is_control));
    let text = text.ok_or(Error::NoShortcutFolder)?;
    let mut quoted = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '`' | '$' | '\\' => quoted.extend(['\\', c]),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    Ok(quoted)
}

/// Escapes a value of a desktop file.
fn value(text: &str) -> String {
    text.replace('\\', "\\\\")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::Isolation;
    use crate::agent::Catalog;

    fn account() -> Account {
        Account {
            name: "Client A".into(),
            color: "#000000".into(),
            isolation: Isolation::Profile,
            agents: vec![],
            keys: vec![],
        }
    }

    #[test]
    fn quotes_every_argument_of_a_linux_shortcut() {
        let catalog = Catalog::built_in().unwrap();
        let claude = catalog.get("claude").unwrap();
        let request = Request {
            agent: "claude".into(),
            account: "Client A".into(),
            project: "/a b/$(x)/100%/\\".into(),
            args: vec![],
        };
        let entry = desktop_entry(Path::new("/opt/multidock"), &request, claude).unwrap();
        let exec = r#"Exec="/opt/multidock" "run" "--pause-on-error" "claude" "Client A" "--project" "/a b/\\$(x)/100%%/\\\\""#;
        assert!(entry.lines().any(|line| line == exec), "{entry}");
        assert!(entry.contains("\nTerminal=true\n"));
        let request = Request { project: "/a\nExec=evil".into(), ..request };
        assert!(desktop_entry(Path::new("/opt/multidock"), &request, claude).is_err());
    }

    #[test]
    fn creates_a_shortcut_file() {
        let folder = tempfile::tempdir().unwrap();
        let catalog = Catalog::built_in().unwrap();
        // Windows checks that the program exists.
        let multidock = std::env::current_exe().unwrap();
        let claude = catalog.get("claude").unwrap();
        let file = create_in(folder.path(), &multidock, &account(), claude, folder.path()).unwrap();
        assert!(file.metadata().unwrap().len() > 0);
        assert!(file.starts_with(folder.path()));
    }
}
