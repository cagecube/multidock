//! Handles running from an AppImage, a single file that carries its own libraries.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::paths::{Paths, private_folder};
use crate::{Error, Result};

/// Where the AppImage's files are while it runs.
const FOLDER: &str = "APPDIR";
/// Set only by an AppImage, for itself. `GTK_THEME` is replaced by its start script.
const OWN: [&str; 6] = [FOLDER, "APPIMAGE", "APPIMAGE_GTK_THEME", "ARGV0", "OWD", "GTK_THEME"];

/// Whether this process was started from an AppImage.
pub fn is_running() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("APPIMAGE").is_some() && folder_variable().is_some()
}

fn folder_variable() -> Option<OsString> {
    std::env::var_os(FOLDER).filter(|folder| !folder.is_empty())
}

/// Takes out what the AppImage added. Terminals and agents use the system's own
/// libraries, and break if they load the ones inside the AppImage.
pub(crate) fn clean(variables: Vec<(OsString, OsString)>) -> Vec<(OsString, OsString)> {
    let value = |name: &str| variables.iter().find(|(known, _)| known == name).map(|(_, value)| value);
    let (Some(folder), Some(_)) = (value(FOLDER).filter(|folder| !folder.is_empty()), value("APPIMAGE"))
    else {
        return variables;
    };
    let folder = PathBuf::from(folder);
    variables
        .into_iter()
        .filter(|(name, _)| !OWN.iter().any(|own| name == own))
        .filter_map(|(name, value)| {
            let parts: Vec<PathBuf> = std::env::split_paths(&value).collect();
            if !parts.iter().any(|part| part.starts_with(&folder)) {
                return Some((name, value));
            }
            let kept = parts
                .into_iter()
                .filter(|part| !part.as_os_str().is_empty() && !part.starts_with(&folder));
            let kept = std::env::join_paths(kept).ok().filter(|kept| !kept.is_empty())?;
            Some((name, kept))
        })
        .collect()
}

/// Copies the `multidock` command out of the AppImage, whose files disappear
/// when the app closes. Running agents and shortcuts need it after that.
pub fn keep_command(paths: &Paths, multidock: &Path) -> Result<PathBuf> {
    let folder = paths.root().join("bin");
    private_folder(&folder)?;
    let kept = folder.join("multidock");
    let new = fs::read(multidock).map_err(Error::io(multidock))?;
    if fs::read(&kept).is_ok_and(|old| old == new) {
        return Ok(kept);
    }
    // Replaced in one step. Sessions that still run the old one keep it.
    let _lock = paths.lock("bin")?;
    crate::terminal::write_runnable(&kept, &new)?;
    Ok(kept)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn variables(list: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        list.iter().map(|(name, value)| (name.into(), value.into())).collect()
    }

    #[test]
    fn removes_only_what_the_appimage_added() {
        let inside = [
            ("APPIMAGE", "/home/me/Multidock.AppImage"),
            ("APPDIR", "/tmp/.mount_a"),
            ("GTK_THEME", ""),
            ("GTK_PATH", "/tmp/.mount_a/usr/lib/gtk-3.0"),
            ("XDG_DATA_DIRS", "/tmp/.mount_a/usr/share:/usr/share::/opt/share"),
            ("PATH", "/usr/bin:/bin"),
            ("NOTE", "a:b::c"),
        ];
        let outside =
            [("XDG_DATA_DIRS", "/usr/share:/opt/share"), ("PATH", "/usr/bin:/bin"), ("NOTE", "a:b::c")];
        assert_eq!(clean(variables(&inside)), variables(&outside));
        assert_eq!(clean(variables(&inside[1..])), variables(&inside[1..]), "not an AppImage");
    }

    #[test]
    fn keeps_a_runnable_copy_of_the_newest_command() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::open(folder.path().join("home")).unwrap();
        let program = folder.path().join("multidock");
        for content in ["old", "new"] {
            fs::write(&program, content).unwrap();
            let kept = keep_command(&paths, &program).unwrap();
            assert_eq!(fs::read_to_string(&kept).unwrap(), content);
            assert_eq!(fs::metadata(&kept).unwrap().permissions().mode() & 0o777, 0o700);
        }
    }
}
