//! Runs the real `multidock` command with fake agents that report their environment.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use multidock_core::account::{Accounts, Isolation};
use multidock_core::paths::Paths;
use serde_json::Value;

/// Each terminal agent and the variable that holds its account folder.
const AGENTS: [(&str, &str); 4] = [
    ("claude", "CLAUDE_CONFIG_DIR"),
    ("codex", "CODEX_HOME"),
    ("grok", "GROK_HOME"),
    ("gemini", "GEMINI_CLI_HOME"),
];
const ACCOUNTS: [&str; 2] = ["Work", "Client A"];

struct Setup {
    root: tempfile::TempDir,
    running: Vec<Child>,
}

impl Setup {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        for folder in ["bin", "out", "project"] {
            fs::create_dir(root.path().join(folder)).unwrap();
        }
        let fake = Path::new(env!("CARGO_BIN_EXE_multidock"))
            .with_file_name("examples")
            .join(format!("fake_agent{}", std::env::consts::EXE_SUFFIX));
        build_if_missing(&fake);
        for (agent, _) in AGENTS {
            let name = format!("{agent}{}", std::env::consts::EXE_SUFFIX);
            fs::copy(&fake, root.path().join("bin").join(name)).unwrap();
        }
        let setup = Self { root, running: Vec::new() };
        let paths = setup.paths();
        for account in ACCOUNTS {
            Accounts::new(&paths).create(account, Isolation::Profile).unwrap();
        }
        setup
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn paths(&self) -> Paths {
        Paths::open(self.path("home")).unwrap()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut path = vec![self.path("bin")];
        path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
        let mut command = Command::new(env!("CARGO_BIN_EXE_multidock"));
        command
            .args(args)
            .env("PATH", std::env::join_paths(path).unwrap())
            .env("MULTIDOCK_HOME", self.path("home"))
            .env("FAKE_AGENT_OUT", self.path("out"))
            .env_remove("BROWSER")
            .stdin(Stdio::null());
        for name in ["ANTHROPIC_API_KEY", "OPENAI_API_KEY", "XAI_API_KEY", "GEMINI_API_KEY"] {
            command.env(name, "inherited-secret");
        }
        for (_, variable) in AGENTS {
            command.env(variable, "inherited-folder");
        }
        command
    }

    fn output(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    fn start(&mut self, agent: &str, account: &str) {
        let project = self.path("project");
        let args =
            ["run", agent, account, "--project", project.to_str().unwrap(), "--", "a b; $X", account];
        let child = self.command(&args).stdout(Stdio::null()).spawn().unwrap();
        self.running.push(child);
    }

    fn report(&self, agent: &str, account: &str) -> Value {
        let file = self.path("out").join(format!("{agent}-{account}.json"));
        wait_until(&format!("{agent} to start for {account}"), || file.exists());
        serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
    }

    fn session_count(&self) -> usize {
        let output = self.output(&["list"]);
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        if text.starts_with("No sessions") { 0 } else { text.lines().count() - 1 }
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = fs::write(self.path("out").join("release"), "");
        for child in &mut self.running {
            let _ = child.wait();
        }
    }
}

/// `cargo test --test sessions` doesn't build examples, unlike `cargo test`.
fn build_if_missing(fake: &Path) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if !fake.exists() {
            let args = ["build", "--package", "multidock-cli", "--example", "fake_agent"];
            assert!(Command::new(env!("CARGO")).args(args).status().unwrap().success());
        }
    });
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn accounts_running_at_once_share_no_folder_or_login_variable() {
    let mut setup = Setup::new();
    for (agent, _) in AGENTS {
        for account in ACCOUNTS {
            setup.start(agent, account);
        }
    }
    let mut folders = HashSet::new();
    for (agent, variable) in AGENTS {
        for account in ACCOUNTS {
            let report = setup.report(agent, account);
            let env = report["env"].as_object().unwrap();
            let folder = env[variable].as_str().unwrap().to_string();
            assert!(Path::new(&folder).starts_with(setup.path("home").join("accounts")));
            assert!(Path::new(&folder).is_dir());
            assert!(folders.insert(folder.clone()), "{folder} is shared");

            for (name, value) in env {
                assert!(!value.as_str().unwrap().contains("inherited-"), "{agent} inherited {name}");
            }
            for (_, other) in AGENTS.iter().filter(|(_, other)| *other != variable) {
                assert!(!env.contains_key(*other), "{agent} can see {other}");
            }
            let args = report["args"].as_array().unwrap();
            assert_eq!(args[args.len() - 2..], ["a b; $X", account]);
            assert!(report["cwd"].as_str().unwrap().ends_with("project"));
        }
    }
    assert_eq!(folders.len(), 8);
    wait_until("all sessions to be listed", || setup.session_count() == 8);
}

#[test]
fn an_account_keeps_its_folder_between_runs() {
    let folder = |setup: &mut Setup| {
        setup.start("codex", "Work");
        let report = setup.report("codex", "Work");
        report["env"]["CODEX_HOME"].as_str().unwrap().to_string()
    };
    let mut setup = Setup::new();
    let first = folder(&mut setup);
    fs::write(Path::new(&first).join("login"), "made up").unwrap();
    wait_until("the session", || setup.session_count() == 1);
    assert!(setup.output(&["stop", "work-codex-1"]).status.success());
    fs::remove_file(setup.path("out").join("codex-Work.json")).unwrap();
    let second = folder(&mut setup);
    assert_eq!(first, second);
    assert_eq!(fs::read_to_string(Path::new(&second).join("login")).unwrap(), "made up");
}

#[test]
fn stop_ends_only_the_chosen_session() {
    let mut setup = Setup::new();
    for account in ACCOUNTS {
        setup.start("claude", account);
        setup.report("claude", account);
    }
    wait_until("both sessions", || setup.session_count() == 2);
    let output = setup.output(&["stop", "work-claude-1"]);
    assert!(output.status.success(), "{}", stderr(&output));
    wait_until("the stopped process to end", || setup.running[0].try_wait().unwrap().is_some());
    assert!(setup.running[1].try_wait().unwrap().is_none());
    let list = String::from_utf8(setup.output(&["list"]).stdout).unwrap();
    assert!(list.contains("client-a-claude-1") && !list.contains("work-claude-1"), "{list}");
    assert!(!setup.output(&["stop", "work-claude-1"]).status.success());
}

#[test]
fn passes_on_the_agents_exit_code() {
    let setup = Setup::new();
    let output = setup.output(&["run", "grok", "Work", "--", "exit-7"]);
    assert_eq!(output.status.code(), Some(7), "{}", stderr(&output));
}

#[test]
fn explains_what_went_wrong() {
    let setup = Setup::new();
    for (args, expected) in [
        (vec!["run", "nothing", "Work"], "There is no agent called"),
        (vec!["run", "claude", "Unknown"], "There is no account called"),
        (vec!["run", "claude", "../Work"], "can't be used as an account name"),
        (vec!["run", "claude", "Work", "--project", "missing-folder"], "doesn't exist"),
        (vec!["stop", "../../x"], "There is no running session"),
    ] {
        let output = setup.output(&args);
        assert!(!output.status.success(), "{args:?}");
        assert!(stderr(&output).contains(expected), "{args:?}: {}", stderr(&output));
    }
    assert_eq!(Accounts::new(&setup.paths()).list().unwrap().len(), 2);
}

#[test]
fn doctor_names_removed_variables_but_never_their_values() {
    let setup = Setup::new();
    let output = setup.output(&["doctor"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("ANTHROPIC_API_KEY") && !text.contains("inherited-secret"), "{text}");
    assert!(text.contains("isn't a sandbox"));
}

/// Runs `multidock` the way an agent does, with stand-ins for the browsers.
#[cfg(target_os = "linux")]
#[test]
fn sign_in_pages_open_only_in_a_private_window() {
    use std::os::unix::fs::PermissionsExt;
    let mut setup = Setup::new();
    let script = |name: &str, body: &str| {
        let file = setup.path("bin").join(name);
        fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    };
    let save = |name: &str| {
        let file = setup.path("out").join(name);
        format!("printf '%s\\n' \"$BROWSER\" \"$@\" > '{0}.new'; mv '{0}.new' '{0}'", file.display())
    };
    script("google-chrome", &save("private"));
    script("xdg-open", &save("normal"));
    script("xdg-settings", "echo google-chrome.desktop");
    setup.start("claude", "Work");
    let report = setup.report("claude", "Work");
    let env = report["env"].as_object().unwrap();

    let open = |link: &str, name: &str| {
        let output = Command::new(env["BROWSER"].as_str().unwrap())
            .arg(link)
            .env_clear()
            .envs(env.iter().map(|(name, value)| (name, value.as_str().unwrap())))
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", stderr(&output));
        let file = setup.path("out").join(name);
        wait_until(name, || file.exists());
        let text = fs::read_to_string(file).unwrap();
        text.lines().map(String::from).collect::<Vec<_>>()
    };
    let link = "https://claude.ai/oauth/authorize?a=1&b=$(x)";
    let private = open(link, "private");
    assert!(private.contains(&"--incognito".to_string()));
    assert_eq!(private.last().unwrap(), link);
    assert!(!setup.path("out").join("normal").exists());
    let profile = private.iter().find_map(|arg| arg.strip_prefix("--user-data-dir=")).unwrap();
    wait_until("the profile to be deleted", || !Path::new(profile).exists());

    fs::remove_file(setup.path("out").join("private")).unwrap();
    let normal = open("https://example.com/docs", "normal");
    assert_ne!(normal[0], env["BROWSER"].as_str().unwrap(), "xdg-open would come back here");
    assert_eq!(normal[1], "https://example.com/docs");
    assert!(!setup.path("out").join("private").exists());
}

/// Claude desktop starts the user's shell to read its settings. That shell stops
/// itself and the app if they still belong to the terminal Multidock runs in.
#[cfg(unix)]
#[test]
fn a_desktop_agent_is_free_of_the_terminal() {
    use portable_pty::{CommandBuilder, PtySize, native_pty_system};
    use std::os::unix::fs::PermissionsExt;
    let setup = Setup::new();
    let program = setup.path("bin").join("desk");
    let ready = setup.path("out").join("ready");
    let release = setup.path("out").join("release");
    let script = format!(
        "#!/bin/sh\nbash -ic true\ntouch '{}'\nwhile [ ! -e '{}' ]; do sleep 0.1; done\n",
        ready.display(),
        release.display()
    );
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let agent = "id = \"desk\"\nname = \"Desk\"\nkind = \"desktop\"\ncommand = [\"desk\"]\n\
                 start_gap_seconds = 1\n";
    fs::write(setup.paths().custom_agents().join("desk.toml"), agent).unwrap();

    let pair = native_pty_system().openpty(PtySize::default()).unwrap();
    // As from a terminal: a shell stays in front while the agent runs.
    let plain = setup.command(&["run", "desk", "Work"]);
    let mut command = CommandBuilder::new("sh");
    command.args(["-c", "\"$0\" \"$@\"; sleep 60"]);
    command.arg(plain.get_program());
    command.args(plain.get_args());
    for (name, value) in plain.get_envs() {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        }
    }
    let mut shell = pair.slave.spawn_command(command).unwrap();
    // On macOS, the shell can't exit while the terminal holds unread text.
    let mut screen = pair.master.try_clone_reader().unwrap();
    std::thread::spawn(move || std::io::copy(&mut screen, &mut std::io::sink()));
    let started = Instant::now();
    while !ready.exists() && started.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let was_ready = ready.exists();
    wait_until("multidock to finish", || {
        started.elapsed() > Duration::from_secs(3) || setup.session_count() == 1
    });
    // Closing the terminal must not close the agent either.
    shell.kill().unwrap();
    shell.wait().unwrap();
    drop(pair);
    std::thread::sleep(Duration::from_millis(500));
    let still_open = setup.session_count() == 1;
    fs::write(&release, "").unwrap();
    assert!(was_ready, "the agent was stopped by the terminal");
    assert!(still_open, "the agent closed with the terminal");
}

/// Runs `multidock` in a terminal of 24 rows and returns what it showed.
#[cfg(unix)]
fn in_terminal(setup: &Setup, agent: &str, args: &[&str]) -> (String, u32) {
    use portable_pty::{CommandBuilder, PtySize, native_pty_system};
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;
    let file = setup.path("bin").join("claude");
    fs::remove_file(&file).unwrap();
    fs::write(&file, format!("#!/bin/sh\n{agent}\n")).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();

    let size = PtySize { rows: 24, cols: 60, pixel_width: 0, pixel_height: 0 };
    let pair = native_pty_system().openpty(size).unwrap();
    let plain = setup.command(args);
    let mut command = CommandBuilder::new(plain.get_program());
    command.args(plain.get_args());
    for (name, value) in plain.get_envs() {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        }
    }
    let mut child = pair.slave.spawn_command(command).unwrap();
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().unwrap();
    let shown = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        // Linux reports an error when the other side closes.
        let _ = reader.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let code = child.wait().unwrap().exit_code();
    drop(pair.master);
    (shown.join().unwrap(), code)
}

#[cfg(unix)]
#[test]
fn a_row_names_the_account_above_a_full_screen_agent() {
    let agent = r"printf '\033[?1049h\033[H'; stty size; echo $CLAUDE_CODE_NO_FLICKER; exit 7";
    let (shown, code) = in_terminal(&Setup::new(), agent, &["run", "claude", "Client A"]);
    assert_eq!(code, 7, "{shown:?}");
    let start = shown.find("\x1b[?1049h\x1b[2;24r").unwrap_or_else(|| panic!("{shown:?}"));
    assert!(shown[start..].contains(" Client A - Claude Code "), "{shown:?}");
    assert!(shown[start..].contains("\x1b[2;1H23 60\r\n1\r\n"), "{shown:?}");
    // The agent left the full screen on, so Multidock turned it off.
    assert!(shown[start..].contains("\x1b[?1049l"), "{shown:?}");
}

#[cfg(unix)]
#[test]
fn the_account_row_can_be_left_out() {
    let args = ["run", "--no-account-row", "claude", "Work"];
    let (shown, code) = in_terminal(&Setup::new(), "stty size; exit 7", &args);
    assert_eq!(code, 7, "{shown:?}");
    assert!(shown.contains("24 60\r\n") && !shown.contains("Work - Claude Code "), "{shown:?}");
}

#[cfg(unix)]
#[test]
fn shows_what_an_agent_wrote_before_ending_at_once() {
    for _ in 0..10 {
        let (shown, code) =
            in_terminal(&Setup::new(), "echo broken; exit 3", &["run", "claude", "Work"]);
        assert_eq!(code, 3, "{shown:?}");
        assert!(shown.contains("broken\r\n"), "{shown:?}");
    }
}
