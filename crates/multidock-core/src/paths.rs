use std::fs;
use std::path::{Path, PathBuf};

use crate::{Error, Result, name};

pub const HOME_VARIABLE: &str = "MULTIDOCK_HOME";

/// On Windows, the app itself is installed in a folder called `Multidock` there.
const FOLDER: &str = if cfg!(windows) { "multidock-data" } else { "multidock" };

/// Where Multidock keeps its own files and every account's data.
#[derive(Debug, Clone)]
pub struct Paths {
    root: PathBuf,
}

impl Paths {
    /// Uses `MULTIDOCK_HOME`, or the user's local data folder.
    pub fn from_system() -> Result<Self> {
        match std::env::var_os(HOME_VARIABLE).filter(|value| !value.is_empty()) {
            Some(value) => Self::open(PathBuf::from(value)),
            None => Self::open(dirs::data_local_dir().ok_or(Error::NoDataFolder)?.join(FOLDER)),
        }
    }

    pub fn open(root: PathBuf) -> Result<Self> {
        if !root.is_absolute() {
            return Err(Error::RelativeHome(root));
        }
        if let Some(parent) = root.parent() {
            fs::create_dir_all(parent).map_err(Error::io(parent))?;
        }
        private_folder(&root)?;
        let paths = Self { root };
        for folder in [paths.accounts(), paths.sessions(), paths.custom_agents()] {
            private_folder(&folder)?;
        }
        Ok(paths)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn accounts(&self) -> PathBuf {
        self.root.join("accounts")
    }

    pub fn sessions(&self) -> PathBuf {
        self.root.join("sessions")
    }

    /// Extra agent files added by the user.
    pub fn custom_agents(&self) -> PathBuf {
        self.root.join("agents")
    }

    pub fn account(&self, account_name: &str) -> Result<PathBuf> {
        Ok(self.accounts().join(name::folder_for(account_name)?))
    }

    /// Creates and returns the folder that one agent uses for one account.
    pub fn prepare_agent_data(&self, account_name: &str, agent_id: &str) -> Result<PathBuf> {
        let account = self.account(account_name)?;
        private_folder(&account)?;
        let data = account.join(name::folder_for(agent_id)?);
        private_folder(&data)?;
        Ok(data)
    }

    /// Deletes everything Multidock saved, except its locks.
    pub(crate) fn clear(&self) -> Result<()> {
        self.remove(|name| {
            matches!(
                name,
                "accounts" | "sessions" | "agents" | "bin" | "accounts.json" | "settings.json"
            ) || name.ends_with(".command")
        })
    }

    /// Deletes the locks, and the folder itself unless something is still in it.
    pub(crate) fn remove_empty(self) -> Result<()> {
        self.remove(|name| name.ends_with(".lock"))?;
        match fs::remove_dir(&self.root) {
            Err(error) if error.kind() != std::io::ErrorKind::DirectoryNotEmpty => {
                Err(Error::io(&self.root)(error))
            }
            _ => Ok(()),
        }
    }

    fn remove(&self, chosen: impl Fn(&str) -> bool) -> Result<()> {
        for entry in fs::read_dir(&self.root).map_err(Error::io(&self.root))? {
            let entry = entry.map_err(Error::io(&self.root))?;
            if !entry.file_name().to_str().is_some_and(&chosen) {
                continue;
            }
            // A link is removed itself, never what it points to.
            let path = entry.path();
            let removed = match fs::symlink_metadata(&path) {
                Ok(found) if found.is_dir() => fs::remove_dir_all(&path),
                _ => fs::remove_file(&path),
            };
            removed.map_err(Error::io(&path))?;
        }
        Ok(())
    }

    /// Holds a lock that other Multidock processes respect until it is dropped.
    pub fn lock(&self, purpose: &str) -> Result<fs::File> {
        let path = self.root.join(format!("{purpose}.lock"));
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(Error::io(&path))?;
        file.lock().map_err(Error::io(&path))?;
        Ok(file)
    }
}

/// Creates a folder that only the current user can open, and refuses links.
pub fn private_folder(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(found) if found.file_type().is_symlink() => {
            return Err(Error::LinkedFolder(path.to_path_buf()));
        }
        Ok(_) => return restrict(path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(Error::io(path)(error)),
    }
    create_private(path)?;
    restrict(path)
}

#[cfg(unix)]
fn create_private(path: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => Err(Error::io(path)(error)),
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn restrict(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(path).map_err(Error::io(path))?.permissions().mode();
    if mode & 0o777 != 0o700 {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(Error::io(path))?;
    }
    Ok(())
}

#[cfg(windows)]
fn create_private(path: &Path) -> Result<()> {
    match fs::create_dir(path) {
        Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => Err(Error::io(path)(error)),
        _ => Ok(()),
    }
}

/// Gives full control to the current user and the system, and to nobody else.
#[cfg(windows)]
fn restrict(path: &Path) -> Result<()> {
    use crate::process::without_window;
    let failed = |reason: String| Error::Permissions { path: path.to_path_buf(), reason };
    let system = std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join("System32"))
        .ok_or_else(|| failed("the variable SystemRoot is not set".into()))?;
    let run = |program: &str, args: &[&std::ffi::OsStr]| {
        let output = without_window(&mut std::process::Command::new(system.join(program)))
            .args(args)
            .output()
            .map_err(|error| failed(error.to_string()))?;
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_string();
        if output.status.success() {
            Ok(text(&output.stdout))
        } else {
            Err(failed(text(&output.stderr)))
        }
    };
    static USER: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let user = match USER.get() {
        Some(user) => user,
        None => {
            let user = run("whoami.exe", &[])?;
            if user.is_empty() {
                return Err(failed("Windows didn't report the current user".into()));
            }
            USER.get_or_init(|| user)
        }
    };
    let user = format!("{user}:(OI)(CI)F");
    let folder = path.as_os_str();
    let grant = ["/inheritance:r", "/grant:r", &user, "*S-1-5-18:(OI)(CI)F"];
    // Everyone, Users and Authenticated Users, in case an older folder names them.
    let remove = ["/remove:g", "*S-1-1-0", "*S-1-5-32-545", "*S-1-5-11"];
    for change in [grant, remove] {
        let args: Vec<_> =
            std::iter::once(folder).chain(change.iter().map(|arg| (*arg).as_ref())).collect();
        run("icacls.exe", &args)?;
    }
    Ok(())
}

/// Writes a private file in one step, so a crash never leaves half a file.
pub(crate) fn write_private(path: &Path, contents: &[u8]) -> Result<()> {
    use std::io::Write;
    let folder = path.parent().unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(folder).map_err(Error::io(path))?;
    file.write_all(contents).map_err(Error::io(path))?;
    file.as_file().sync_all().map_err(Error::io(path))?;
    let (_, written) = file.keep().map_err(|error| Error::io(path)(error.error))?;
    replace(&written, path).map_err(|error| {
        let _ = fs::remove_file(&written);
        Error::io(path)(error)
    })
}

/// Windows can refuse to replace a file for the moment that another process,
/// such as a second Multidock or a virus scanner, has it open.
fn replace(from: &Path, to: &Path) -> std::io::Result<()> {
    let start = std::time::Instant::now();
    loop {
        match fs::rename(from, to) {
            Err(error)
                if cfg!(windows)
                    && error.kind() == std::io::ErrorKind::PermissionDenied
                    && start.elapsed().as_secs() < 2 =>
            {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> (tempfile::TempDir, Paths) {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::open(folder.path().join("home")).unwrap();
        (folder, paths)
    }

    #[test]
    fn accounts_and_agents_get_separate_folders() {
        let (_guard, paths) = open();
        let mut folders = std::collections::HashSet::new();
        for account in ["Work", "Personal"] {
            for agent in ["claude", "codex"] {
                let data = paths.prepare_agent_data(account, agent).unwrap();
                assert!(data.starts_with(paths.accounts()));
                assert!(folders.insert(data));
            }
        }
        assert_eq!(folders.len(), 4);
    }

    #[test]
    fn traversal_never_reaches_the_disk() {
        let (guard, paths) = open();
        assert!(paths.prepare_agent_data("../../escape", "claude").is_err());
        assert!(paths.prepare_agent_data("Work", "../../escape").is_err());
        assert!(!guard.path().join("escape").exists());
        fs::remove_dir(paths.accounts().join("work")).unwrap();
        assert_eq!(fs::read_dir(paths.accounts()).unwrap().count(), 0);
    }

    #[test]
    fn replaces_a_file_that_others_are_reading() {
        let (_guard, paths) = open();
        let file = paths.root().join("accounts.json");
        write_private(&file, b"old").unwrap();
        let done = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    while !done.load(std::sync::atomic::Ordering::Relaxed) {
                        let content = fs::read(&file).unwrap();
                        assert!(content == b"old" || content == b"new");
                    }
                });
            }
            let written: Result<()> = (0..100).try_for_each(|_| write_private(&file, b"new"));
            done.store(true, std::sync::atomic::Ordering::Relaxed);
            written.unwrap();
        });
        assert_eq!(fs::read_dir(paths.root()).unwrap().count(), 4, "a temporary file is left");
    }

    #[test]
    fn rejects_a_relative_root() {
        assert!(matches!(Paths::open("data".into()), Err(Error::RelativeHome(_))));
    }

    #[cfg(unix)]
    #[test]
    fn folders_are_private_and_repaired() {
        use std::os::unix::fs::PermissionsExt;
        let (_guard, paths) = open();
        let data = paths.prepare_agent_data("Work", "claude").unwrap();
        fs::set_permissions(&data, fs::Permissions::from_mode(0o755)).unwrap();
        paths.prepare_agent_data("Work", "claude").unwrap();
        for folder in [paths.root(), &paths.accounts(), data.parent().unwrap(), &data] {
            let mode = fs::metadata(folder).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700, "{folder:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn refuses_linked_account_folders() {
        let (guard, paths) = open();
        let elsewhere = guard.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, paths.accounts().join("work")).unwrap();
        assert!(matches!(paths.prepare_agent_data("Work", "claude"), Err(Error::LinkedFolder(_))));
    }

    #[cfg(windows)]
    #[test]
    fn folders_are_private_and_repaired() {
        let icacls = |args: &[&std::ffi::OsStr]| {
            let output = std::process::Command::new("icacls").args(args).output().unwrap();
            assert!(output.status.success());
            String::from_utf8_lossy(&output.stdout).to_string()
        };
        let is_private = |listing: &str| {
            !["(I)", "Everyone", "\\Users:", "Authenticated Users"]
                .iter()
                .any(|text| listing.contains(text))
        };
        let (_guard, paths) = open();
        let data = paths.prepare_agent_data("Work", "claude").unwrap();
        assert!(is_private(&icacls(&[data.as_ref()])));
        let everyone = "*S-1-1-0:(OI)(CI)F";
        icacls(&[data.as_ref(), "/inheritance:e".as_ref(), "/grant".as_ref(), everyone.as_ref()]);
        assert!(!is_private(&icacls(&[data.as_ref()])));
        paths.prepare_agent_data("Work", "claude").unwrap();
        let listing = icacls(&[data.as_ref()]);
        assert!(is_private(&listing), "{listing}");
    }
}
