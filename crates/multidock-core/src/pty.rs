//! Runs a terminal agent below a row that names its account.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, IsTerminal, Read, Write};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use rustix::process::{Pid, Signal, WaitOptions, kill_process_group, waitpid};
use rustix::termios::{OptionalActions, Termios, tcgetattr, tcgetwinsize, tcsetattr};
use signal_hook::consts::SIGWINCH;
use signal_hook::iterator::Signals;

use crate::bar::{Input, Output};
use crate::launch::Launch;

/// Smaller windows have no room to spare.
const FEWEST_ROWS: u16 = 8;
/// Time for an agent's last words to arrive after it ended.
const LAST_WORDS: Duration = Duration::from_millis(300);

/// The user's own terminal, if there is one with room for the row.
pub(crate) fn available() -> bool {
    io::stdin().is_terminal()
        && io::stdout().is_terminal()
        && size().is_ok_and(|size| size.rows >= FEWEST_ROWS)
}

fn size() -> io::Result<PtySize> {
    let size = tcgetwinsize(io::stdout())?;
    Ok(PtySize {
        rows: size.ws_row,
        cols: size.ws_col,
        pixel_width: size.ws_xpixel,
        pixel_height: size.ws_ypixel,
    })
}

/// The size that the agent sees. Pixels shrink too, so the shape of a character
/// that an agent works out from them stays right.
fn below(size: PtySize) -> PtySize {
    let rows = size.rows.saturating_sub(1).max(1);
    let height = u32::from(size.pixel_height) * u32::from(rows) / u32::from(size.rows.max(1));
    PtySize { rows, pixel_height: height as u16, ..size }
}

/// Passes keys on unprocessed until dropped.
struct RawTerminal(Termios);

impl RawTerminal {
    fn start() -> io::Result<Self> {
        let before = tcgetattr(io::stdin())?;
        let mut raw = before.clone();
        raw.make_raw();
        tcsetattr(io::stdin(), OptionalActions::Now, &raw)?;
        Ok(Self(before))
    }
}

impl Drop for RawTerminal {
    fn drop(&mut self) {
        let _ = tcsetattr(io::stdin(), OptionalActions::Now, &self.0);
    }
}

pub(crate) struct Agent {
    pub pid: u32,
    process: Pid,
    master: Box<dyn MasterPty + Send>,
}

impl Agent {
    pub fn start(launch: &Launch, env: &[(OsString, OsString)]) -> io::Result<Self> {
        let pair = native_pty_system().openpty(below(size()?)).map_err(io::Error::other)?;
        let mut command = CommandBuilder::new(&launch.program);
        command.args(&launch.args);
        command.env_clear();
        for (name, value) in env {
            command.env(name, value);
        }
        command.cwd(&launch.project);
        let child = pair.slave.spawn_command(command).map_err(io::Error::other)?;
        let pid = child.process_id().ok_or_else(|| io::Error::other("it closed straight away"))?;
        let process = i32::try_from(pid).ok().and_then(Pid::from_raw);
        let process = process.ok_or_else(|| io::Error::other("it has no process ID"))?;
        Ok(Self { pid, process, master: pair.master })
    }

    /// Ends an agent that can't be recorded.
    pub fn abandon(self) {
        end(self.process);
    }

    /// Connects the agent to the terminal until it ends. Returns its exit code.
    /// If that fails, the agent is ended.
    pub fn attach(self, text: String, color: String) -> io::Result<i32> {
        let process = self.process;
        self.connect(text, color).inspect_err(|_| end(process))
    }

    fn connect(self, text: String, color: String) -> io::Result<i32> {
        let window = size()?;
        let output = Arc::new(Mutex::new(Output::new(text, color, window.rows, window.cols)));
        let mut reader = self.master.try_clone_reader().map_err(io::Error::other)?;
        let mut writer = self.master.take_writer().map_err(io::Error::other)?;
        let master = Arc::new(Mutex::new(self.master));
        let mut resized = Signals::new([SIGWINCH])?;
        let terminal = RawTerminal::start()?;
        show(&locked(&output).first_line())?;

        let shared = output.clone();
        let (ended, end) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            let _ended = ended;
            let mut buffer = vec![0; 65536];
            // Reading fails once the agent and everything it started have closed.
            while let Ok(count @ 1..) = reader.read(&mut buffer) {
                // Shown under the lock, so nothing can be shown after `finish`.
                let mut output = locked(&shared);
                let bytes = output.write(&buffer[..count]);
                if show(&bytes).is_err() {
                    break;
                }
            }
        });

        let shared = output.clone();
        std::thread::spawn(move || -> io::Result<()> {
            // Not `Stdin`, which would keep bytes in a buffer of its own.
            let mut keys = File::from(rustix::io::dup(io::stdin())?);
            let mut input = Input::default();
            let mut buffer = vec![0; 65536];
            loop {
                let count = keys.read(&mut buffer)?;
                if count == 0 {
                    return Ok(());
                }
                let full_screen = locked(&shared).is_full_screen();
                writer.write_all(&input.write(&buffer[..count], full_screen))?;
                writer.flush()?;
            }
        });

        let (shared, pty) = (output.clone(), master.clone());
        std::thread::spawn(move || {
            for _ in resized.forever() {
                if let Ok(window) = size() {
                    let mut output = locked(&shared);
                    let _ = show(&output.resize(window.rows, window.cols));
                    drop(output);
                    let _ = locked(&pty).resize(below(window));
                }
            }
        });

        let code = loop {
            let status = match waitpid(Some(self.process), WaitOptions::empty()) {
                Ok(Some((_, status))) => status,
                Ok(None) | Err(rustix::io::Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
            };
            break status
                .exit_status()
                .or_else(|| status.terminating_signal().map(|signal| 128 + signal));
        };
        let _ = end.recv_timeout(LAST_WORDS);
        let output = locked(&output);
        // The agent has ended, so a terminal that has gone too is no failure.
        let _ = show(output.finish());
        drop(terminal);
        // Still locked while the process ends, so a program that the agent left
        // behind can't write over the shell.
        std::mem::forget(output);
        Ok(code.unwrap_or(1))
    }
}

/// Ends an agent and what it started. It leads a process group of its own.
fn end(process: Pid) {
    let _ = kill_process_group(process, Signal::KILL);
    let _ = waitpid(Some(process), WaitOptions::empty());
}

fn show(bytes: &[u8]) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    stdout.write_all(bytes)?;
    stdout.flush()
}

fn locked<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(|error| error.into_inner())
}
