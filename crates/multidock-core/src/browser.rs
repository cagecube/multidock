//! Opens an agent's sign-in page in a private window.
//!
//! A normal window may already be signed in to another account's website, and
//! approving there would sign the wrong account in. Agents that follow the
//! `BROWSER` variable hand their links to Multidock, which opens sign-in pages
//! privately and passes every other link on.
//!
//! Private windows of one browser share their sign-ins, so each page also gets
//! its own temporary browser profile, deleted when its window closes.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::environment;
use crate::process::without_window;

const BROWSER: &str = "BROWSER";
/// The user's own `BROWSER`, for links that aren't sign-in pages.
const USER_BROWSER: &str = "MULTIDOCK_USER_BROWSER";
/// Websites the running agent uses for sign-in, separated by commas.
const SIGN_IN_HOSTS: &str = "MULTIDOCK_SIGN_IN_HOSTS";
/// Tells the background copy of Multidock to keep the private window's profile.
const KEEP_OPEN: &str = "MULTIDOCK_PRIVATE_WINDOW";

/// Keeps a new Firefox profile from opening welcome pages first.
const FIREFOX_SETTINGS: &str = r#"user_pref("browser.aboutwelcome.enabled", false);
user_pref("browser.preonboarding.enabled", false);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("termsofuse.bypassNotification", true);
"#;

struct Known {
    name: &'static str,
    /// Found in the system's name for the browser when it is the default one.
    id: &'static str,
    /// The private window argument of a Chromium browser. `None` for Firefox.
    chromium: Option<&'static str>,
    /// Linux program names.
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
    programs: &'static [&'static str],
    /// Below the Windows program folders.
    #[cfg_attr(not(windows), allow(dead_code))]
    windows: &'static str,
}

const KNOWN: [Known; 6] = [
    Known {
        name: "Google Chrome",
        id: "chrome",
        chromium: Some("--incognito"),
        programs: &["google-chrome", "google-chrome-stable", "com.google.Chrome"],
        windows: r"Google\Chrome\Application\chrome.exe",
    },
    Known {
        name: "Firefox",
        id: "firefox",
        chromium: None,
        programs: &["firefox", "firefox-esr", "org.mozilla.firefox"],
        windows: r"Mozilla Firefox\firefox.exe",
    },
    Known {
        name: "Microsoft Edge",
        id: "edge",
        chromium: Some("--inprivate"),
        programs: &["microsoft-edge", "microsoft-edge-stable", "com.microsoft.Edge"],
        windows: r"Microsoft\Edge\Application\msedge.exe",
    },
    Known {
        name: "Brave Browser",
        id: "brave",
        chromium: Some("--incognito"),
        programs: &["brave-browser", "brave", "com.brave.Browser"],
        windows: r"BraveSoftware\Brave-Browser\Application\brave.exe",
    },
    Known {
        name: "Chromium",
        id: "chromium",
        chromium: Some("--incognito"),
        programs: &["chromium", "chromium-browser", "org.chromium.Chromium"],
        windows: r"Chromium\Application\chrome.exe",
    },
    Known {
        name: "Vivaldi",
        id: "vivaldi",
        chromium: Some("--incognito"),
        programs: &["vivaldi", "vivaldi-stable", "com.vivaldi.Vivaldi"],
        windows: r"Vivaldi\Application\vivaldi.exe",
    },
];

/// An installed browser that can open a private window with its own profile.
pub struct PrivateBrowser {
    pub name: &'static str,
    program: PathBuf,
    chromium: Option<&'static str>,
}

impl PrivateBrowser {
    /// The default browser if it can do this, otherwise another installed one.
    pub fn find() -> Option<Self> {
        let default = default_browser().unwrap_or_default().to_ascii_lowercase();
        let is_default = |known: &&Known| default.contains(known.id);
        let others = KNOWN.iter().filter(|known| !is_default(known));
        KNOWN.iter().filter(is_default).chain(others).find_map(|known| {
            Some(Self { name: known.name, program: locate(known)?, chromium: known.chromium })
        })
    }

    fn args(&self, profile: &Path, url: &str) -> Vec<OsString> {
        let mut args: Vec<OsString> = Vec::new();
        if let Some(private) = self.chromium {
            let mut folder = OsString::from("--user-data-dir=");
            folder.push(profile);
            args.extend([private.into(), folder]);
            args.extend(["--no-first-run", "--no-default-browser-check"].map(OsString::from));
            if cfg!(target_os = "linux") {
                // Nothing is saved, so don't ask to unlock the system keyring.
                args.push("--password-store=basic".into());
            }
        } else {
            args.extend(["--no-remote".into(), "--profile".into(), profile.into()]);
            if cfg!(windows) {
                args.push("--wait-for-browser".into());
            }
            args.push("--private-window".into());
        }
        args.push(url.into());
        args
    }

    /// Opens the page and waits until the window is closed.
    fn show(&self, url: &str) -> io::Result<()> {
        let mut builder = tempfile::Builder::new();
        builder.prefix("multidock-sign-in-");
        let profile = match profile_parent(&self.program) {
            Some(parent) => builder.tempdir_in(parent)?,
            None => builder.tempdir()?,
        };
        if self.chromium.is_none() {
            std::fs::write(profile.path().join("user.js"), FIREFOX_SETTINGS)?;
        }
        Command::new(&self.program).args(self.args(profile.path(), url)).status()?;
        profile.close()
    }
}

/// Adds the variables that make an agent hand its links to `opener`.
pub(crate) fn redirect(env: &mut Vec<(OsString, OsString)>, opener: &Path, hosts: &[String]) {
    let find = |env: &[(OsString, OsString)], name: &str| {
        env.iter().find(|(known, _)| known == name).map(|(_, value)| value.clone())
    };
    // Inside another session, BROWSER is already Multidock.
    let user = find(env, USER_BROWSER).or_else(|| find(env, BROWSER));
    environment::set(env, USER_BROWSER, user.unwrap_or_default());
    env.retain(|(name, _)| name != KEEP_OPEN);
    environment::set(env, BROWSER, opener);
    environment::set(env, SIGN_IN_HOSTS, hosts.join(","));
}

/// The link, if an agent started this process as its browser.
pub fn requested_link(args: &[OsString]) -> Option<String> {
    std::env::var_os(SIGN_IN_HOSTS)?;
    let [link] = args else { return None };
    // Some agents add quotes on Windows.
    let link = link.to_str()?.trim_matches('"');
    host(link).map(|_| link.to_string())
}

/// Opens a link from an agent. A sign-in page never opens in a normal window:
/// without a suitable browser, this returns `false` and nothing opens.
pub fn open(link: &str) -> io::Result<bool> {
    let hosts = std::env::var(SIGN_IN_HOSTS).unwrap_or_default();
    if !is_sign_in(link, &hosts) {
        return open_normally(link).map(|()| true);
    }
    let Some(browser) = PrivateBrowser::find() else { return Ok(false) };
    if std::env::var_os(KEEP_OPEN).is_some() {
        return browser.show(link).map(|()| true);
    }
    // The agent waits for this process, so a second one stays with the window.
    let mut keeper = Command::new(std::env::current_exe()?);
    keeper.arg(link).env(KEEP_OPEN, "1");
    detach(&mut keeper).spawn()?;
    Ok(true)
}

/// Opens a page in the browser that the user normally uses.
pub fn open_normally(link: &str) -> io::Result<()> {
    let user = std::env::var_os(USER_BROWSER).filter(|value| !value.is_empty());
    let env = crate::environment::inherited();
    let mut system = if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.args(["url.dll,FileProtocolHandler", link]);
        command
    } else {
        let mut command = Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
        command.arg(link);
        command
    };
    system.env_clear().envs(env.clone());
    // xdg-open follows BROWSER too, and must not come back here.
    match &user {
        Some(user) => system.env(BROWSER, user),
        None => system.env_remove(BROWSER),
    };
    let mut commands: Vec<Command> = user
        .iter()
        .flat_map(std::env::split_paths)
        .filter_map(|entry| {
            let (program, args) = browser_command(entry.to_str()?, link)?;
            let mut command = Command::new(program);
            command.args(args).env_clear().envs(env.clone());
            Some(command)
        })
        .collect();
    commands.push(system);
    let mut result = Err(io::ErrorKind::NotFound.into());
    for mut command in commands {
        result = detach(&mut command).spawn().map(drop);
        if result.is_ok() {
            break;
        }
    }
    result
}

/// Reads one entry of the user's `BROWSER`: a program, which may be followed by
/// arguments, where `%s` stands for the link.
fn browser_command(entry: &str, link: &str) -> Option<(PathBuf, Vec<String>)> {
    if let Ok(program) = which::which(entry) {
        return Some((program, vec![link.to_string()]));
    }
    let mut words = entry.split_whitespace();
    let program = which::which(words.next()?).ok()?;
    let mut args: Vec<String> = words.map(|word| word.replace("%s", link)).collect();
    if !entry.contains("%s") {
        args.push(link.to_string());
    }
    Some((program, args))
}

/// Lets a process outlive the agent and stay out of its terminal.
fn detach(command: &mut Command) -> &mut Command {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

fn is_sign_in(link: &str, hosts: &str) -> bool {
    host(link).is_some_and(|host| hosts.split(',').any(|known| known == host))
}

/// The website of an `http` or `https` link, in lowercase.
fn host(link: &str) -> Option<String> {
    let (scheme, rest) = link.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let site = rest.split(['/', '\\', '?', '#']).next()?;
    let site = site.rsplit('@').next()?.split(':').next()?;
    (!site.is_empty()).then(|| site.to_ascii_lowercase())
}

/// The system's name for the default browser.
fn default_browser() -> Option<String> {
    let (program, args): (&str, &[&str]) = if cfg!(windows) {
        let key = r"HKCU\Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice";
        ("reg", &["query", key, "/v", "ProgId"])
    } else if cfg!(target_os = "macos") {
        let domain = "com.apple.LaunchServices/com.apple.launchservices.secure";
        ("defaults", &["read", domain, "LSHandlers"])
    } else {
        ("xdg-settings", &["get", "default-web-browser"])
    };
    let mut command = Command::new(program);
    let output = without_window(&mut command).args(args).stdin(Stdio::null()).output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    if cfg!(target_os = "macos") { https_handler(&text) } else { Some(text) }
}

/// Finds the app for `https` in the macOS list, where each app's name comes
/// before the kind of link it opens.
fn https_handler(list: &str) -> Option<String> {
    let mut app = None;
    for line in list.lines() {
        let Some((name, value)) = line.trim().trim_end_matches(';').split_once(" = ") else { continue };
        let value = value.trim_matches('"');
        match name {
            "LSHandlerRoleAll" => app = Some(value.to_string()),
            "LSHandlerURLScheme" if value == "https" => return app,
            _ => {}
        }
    }
    None
}

#[cfg(windows)]
fn locate(known: &Known) -> Option<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|folder| Path::new(&folder).join(known.windows))
        .find(|path| path.is_file())
}

#[cfg(target_os = "macos")]
fn locate(known: &Known) -> Option<PathBuf> {
    let program = if known.chromium.is_some() { known.name } else { "firefox" };
    let app = format!("Applications/{}.app/Contents/MacOS/{program}", known.name);
    [Some(PathBuf::from("/")), dirs::home_dir()]
        .into_iter()
        .flatten()
        .map(|folder| folder.join(&app))
        .find(|path| path.is_file())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn locate(known: &Known) -> Option<PathBuf> {
    let mut folders: Vec<PathBuf> =
        std::env::var_os("PATH").iter().flat_map(std::env::split_paths).collect();
    folders.push("/snap/bin".into());
    folders.push("/var/lib/flatpak/exports/bin".into());
    folders.extend(dirs::data_dir().map(|data| data.join("flatpak/exports/bin")));
    let folders = std::env::join_paths(folders).ok()?;
    known.programs.iter().find_map(|name| which::which_in(name, Some(&folders), "/").ok())
}

/// Where a Snap or Flatpak browser can keep a profile. Others can use the
/// system's temporary folder.
fn profile_parent(program: &Path) -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let home = dirs::home_dir()?;
    let name = program.file_name().and_then(OsStr::to_str)?;
    let folder = if program.parent()?.ends_with("flatpak/exports/bin") {
        home.join(".var/app").join(name).join("cache")
    } else {
        // Ubuntu's /usr/bin/firefox is a small script that starts the Snap.
        let snap = if program.starts_with("/snap/bin") { name.to_string() } else { snap_in(program)? };
        home.join("snap").join(snap).join("common")
    };
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
}

fn snap_in(program: &Path) -> Option<String> {
    use std::io::Read;
    let mut start = Vec::new();
    std::fs::File::open(program).ok()?.take(4096).read_to_end(&mut start).ok()?;
    snap_named_in(std::str::from_utf8(&start).ok()?)
}

fn snap_named_in(script: &str) -> Option<String> {
    let (_, rest) = script.strip_prefix("#!")?.split_once("/snap/bin/")?;
    let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_agents_own_websites_are_sign_in_pages() {
        let hosts = "claude.ai,claude.com";
        for link in [
            "https://claude.ai/oauth/authorize?code=true",
            "HTTPS://Claude.AI:443/oauth",
            "https://user@claude.com\\x",
            "https://claude.com?x=https://example.com",
        ] {
            assert!(is_sign_in(link, hosts), "{link}");
        }
        for link in [
            "https://example.com/?next=https://claude.ai/",
            "https://claude.ai.example.com/",
            "https://notclaude.ai/",
            "file://claude.ai/x",
            "claude.ai",
            "https:///",
        ] {
            assert!(!is_sign_in(link, hosts), "{link}");
        }
        assert!(!is_sign_in("https://example.com/", ""));
    }

    #[test]
    fn every_browser_gets_a_private_window_and_its_own_profile() {
        let url = "https://claude.ai/?a=1&b=$(x)";
        for known in &KNOWN {
            let browser =
                PrivateBrowser { name: known.name, program: "x".into(), chromium: known.chromium };
            let args = browser.args(Path::new("profile"), url);
            let has = |wanted: &str| args.iter().any(|arg| arg == wanted);
            assert_eq!(args.last().unwrap(), url);
            match known.chromium {
                Some(private) => assert!(has(private) && has("--user-data-dir=profile")),
                None => assert!(has("--private-window") && has("--no-remote") && has("profile")),
            }
        }
    }

    #[test]
    fn keeps_the_users_own_browser_for_other_links() {
        let value = |env: &[(OsString, OsString)], name: &str| {
            env.iter().find(|(known, _)| known == name).unwrap().1.clone()
        };
        let mut env = vec![(BROWSER.into(), "mine".into()), (KEEP_OPEN.into(), "1".into())];
        // The second time stands for a session started inside a session.
        for _ in 0..2 {
            redirect(&mut env, Path::new("multidock"), &["a.com".into(), "b.com".into()]);
            assert!(!env.iter().any(|(name, _)| name == KEEP_OPEN));
            assert_eq!(value(&env, BROWSER), "multidock");
            assert_eq!(value(&env, USER_BROWSER), "mine");
            assert_eq!(value(&env, SIGN_IN_HOSTS), "a.com,b.com");
        }
    }

    #[test]
    fn follows_arguments_in_the_users_browser_setting() {
        let program = std::env::current_exe().unwrap();
        let name = program.to_str().unwrap();
        let args = |entry: &str| browser_command(entry, "https://x.com").unwrap().1;
        assert_eq!(args(name), ["https://x.com"]);
        assert_eq!(args(&format!("{name} --new-window")), ["--new-window", "https://x.com"]);
        assert_eq!(args(&format!("{name} --url=%s -x")), ["--url=https://x.com", "-x"]);
        assert_eq!(browser_command("multidock-no-such-program", "x"), None);
    }

    #[test]
    fn reads_the_default_browser_on_macos() {
        let list = r#"(
        {
        LSHandlerPreferredVersions =         {
            LSHandlerRoleAll = "-";
        };
        LSHandlerRoleAll = "com.apple.mail";
        LSHandlerURLScheme = mailto;
    },
        {
        LSHandlerPreferredVersions =         {
            LSHandlerRoleAll = "-";
        };
        LSHandlerRoleAll = "org.mozilla.firefox";
        LSHandlerURLScheme = https;
    }
)"#;
        assert_eq!(https_handler(list).as_deref(), Some("org.mozilla.firefox"));
        assert_eq!(https_handler("()"), None);
    }

    #[test]
    fn recognises_ubuntus_script_for_a_snap() {
        let script = "#!/bin/sh\nif ! [ -x /snap/bin/firefox ]; then exit 1; fi\n";
        assert_eq!(snap_named_in(script).as_deref(), Some("firefox"));
        assert_eq!(snap_named_in("#!/bin/sh\nexec /opt/x\n"), None);
        assert_eq!(snap_named_in("/snap/bin/firefox"), None);
    }
}
