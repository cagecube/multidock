//! Opens an agent in the user's terminal.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::paths::Paths;
use crate::{Error, Result};

/// One start of an agent through the `multidock` command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub agent: String,
    pub account: String,
    pub project: PathBuf,
    #[serde(default)]
    pub args: Vec<String>,
}

impl Request {
    /// The arguments for `multidock`.
    pub fn args(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> = ["run", "--pause-on-error"].map(OsString::from).into();
        args.extend([&self.agent, &self.account].map(OsString::from));
        args.extend(["--project".into(), self.project.clone().into()]);
        if !self.args.is_empty() {
            args.push("--".into());
            args.extend(self.args.iter().map(OsString::from));
        }
        args
    }

    /// A file that runs this when opened, for macOS, where the built-in terminal
    /// accepts files but no list of arguments. The first line names `multidock`
    /// as the program that reads the rest, so no shell sees any of it.
    pub fn to_file(&self, multidock: &Path) -> Result<String> {
        let program = multidock
            .to_str()
            .filter(|path| !path.contains(char::is_whitespace))
            .ok_or_else(|| Error::UnusablePath(multidock.to_path_buf()))?;
        let request = serde_json::to_string(self).expect("requests always serialize");
        Ok(format!("#!{program} open-file\n{request}\n"))
    }

    pub fn from_file(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(Error::io(path))?;
        let request = text.split_once('\n').map(|(_, rest)| rest).unwrap_or_default();
        serde_json::from_str(request)
            .map_err(|error| Error::Corrupt { path: path.to_path_buf(), reason: error.to_string() })
    }
}

/// A terminal that takes the program and its arguments as a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Terminal {
    /// Also the program name.
    pub id: &'static str,
    pub name: &'static str,
    #[serde(skip)]
    before: &'static [&'static str],
}

const fn terminal(id: &'static str, name: &'static str, before: &'static [&'static str]) -> Terminal {
    Terminal { id, name, before }
}

#[cfg(not(any(windows, target_os = "macos")))]
const KNOWN: &[Terminal] = &[
    terminal("xdg-terminal-exec", "System default", &[]),
    terminal("ghostty", "Ghostty", &["-e"]),
    terminal("alacritty", "Alacritty", &["-e"]),
    terminal("kitty", "kitty", &[]),
    terminal("foot", "foot", &[]),
    terminal("wezterm", "WezTerm", &["start", "--"]),
    terminal("ptyxis", "Ptyxis", &["--"]),
    terminal("gnome-terminal", "GNOME Terminal", &["--"]),
    terminal("konsole", "Konsole", &["-e"]),
    terminal("xfce4-terminal", "Xfce Terminal", &["-x"]),
    terminal("xterm", "XTerm", &["-e"]),
];

#[cfg(target_os = "macos")]
const KNOWN: &[Terminal] = &[
    terminal("open", "System default", &[]),
    terminal("alacritty", "Alacritty", &["-e"]),
    terminal("kitty", "kitty", &[]),
    terminal("wezterm", "WezTerm", &["start", "--"]),
];

#[cfg(windows)]
const KNOWN: &[Terminal] = &[
    terminal("console", "System default", &[]),
    terminal("alacritty", "Alacritty", &["-e"]),
    terminal("wezterm", "WezTerm", &["start", "--"]),
];

impl Terminal {
    /// Terminals on this computer, the preferred one first.
    pub fn installed() -> Vec<Self> {
        KNOWN.iter().filter(|terminal| terminal.locate().is_some()).copied().collect()
    }

    /// The chosen terminal if it is installed, otherwise the preferred one.
    pub fn choose(id: Option<&str>) -> Result<Self> {
        let installed = Self::installed();
        id.and_then(|id| installed.iter().find(|terminal| terminal.id == id))
            .or(installed.first())
            .copied()
            .ok_or(Error::NoTerminal)
    }

    fn locate(&self) -> Option<PathBuf> {
        if cfg!(windows) && self.id == "console" {
            return Some(PathBuf::new());
        }
        which::which(self.id).ok()
    }

    /// Opens a window that runs the request. Returns once the window was asked for.
    pub fn open(&self, paths: &Paths, multidock: &Path, request: &Request) -> Result<()> {
        let failed = |source| Error::TerminalFailed { terminal: self.name, source };
        let mut command = self.command(paths, multidock, request)?;
        command.env_clear().envs(crate::environment::inherited());
        // The Windows console is a new window for the program itself, which uses it.
        if self.id != "console" {
            command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        }
        // Keeps the window open when Multidock closes.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn().map_err(failed)?;
        // Collects its exit, so it doesn't stay in the process table.
        std::thread::spawn(move || child.wait());
        Ok(())
    }

    fn command(&self, paths: &Paths, multidock: &Path, request: &Request) -> Result<Command> {
        #[cfg(windows)]
        if self.id == "console" {
            const CREATE_NEW_CONSOLE: u32 = 0x10;
            let mut command = Command::new(multidock);
            std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NEW_CONSOLE);
            command.args(request.args());
            return Ok(command);
        }
        let program = self.locate().ok_or(Error::NoTerminal)?;
        let mut command = Command::new(program);
        if cfg!(target_os = "macos") && self.id == "open" {
            let name = crate::name::folder_for(&request.account)?;
            // Two starts at once may share a file only if they do the same.
            let action = if request.args.is_empty() { "start" } else { "sign-in" };
            let file = paths.root().join(format!("{action}-{name}-{}.command", request.agent));
            write_runnable(&file, request.to_file(multidock)?.as_bytes())?;
            command.arg(file);
        } else {
            command.args(self.before).arg(multidock).args(request.args());
        }
        Ok(command)
    }
}

/// Writes a file that only the current user can read and run.
pub(crate) fn write_runnable(path: &Path, content: &[u8]) -> Result<()> {
    crate::paths::write_private(path, content)?;
    #[cfg(unix)]
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .map_err(Error::io(path))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> Request {
        Request {
            agent: "claude".into(),
            account: "Client A".into(),
            project: "/tmp/a b; $(x)".into(),
            args: vec!["auth".into(), "login".into()],
        }
    }

    #[test]
    fn passes_arguments_as_a_list() {
        let expected = [
            "run",
            "--pause-on-error",
            "claude",
            "Client A",
            "--project",
            "/tmp/a b; $(x)",
            "--",
            "auth",
            "login",
        ];
        assert_eq!(request().args(), expected.map(OsString::from));
    }

    #[test]
    fn a_request_file_reads_back_unchanged() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("x.command");
        let text = request().to_file(Path::new("/opt/multidock")).unwrap();
        write_runnable(&file, text.as_bytes()).unwrap();
        assert_eq!(Request::from_file(&file).unwrap(), request());
        assert!(request().to_file(Path::new("/opt/my apps/multidock")).is_err());
    }
}
