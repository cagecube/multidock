//! Finding and stopping processes by ID and start time, never by ID alone.

use std::collections::HashMap;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, Signal, System};

const GRACE: Duration = Duration::from_secs(5);

/// Keeps Windows from opening a console window for a program that only answers
/// a question. The app has no console that such a program could share.
pub fn without_window(command: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(command, CREATE_NO_WINDOW);
    }
    command
}

/// Lets a program outlive Multidock and keeps it away from Multidock's terminal.
///
/// A process group of its own isn't enough: a shell that the program starts in the
/// background can still ask for the terminal, and the system then stops them all.
/// On Windows, a program without a window of its own gets a separate hidden console.
pub fn detach(command: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(unix)]
    {
        use process_wrap::std::{CommandWrap, CommandWrapper, ProcessSession};
        // Only prepares the command. The second argument isn't used.
        let unused = CommandWrap::from(std::process::Command::new(""));
        ProcessSession.pre_spawn(command, &unused).expect("only registers a step");
    }
    without_window(command).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

/// One exact process. The start time tells it apart from a later process that
/// was given the same ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProcessId {
    pub pid: u32,
    pub started: u64,
}

struct Table(System);

impl Table {
    fn read() -> Self {
        Self::load(ProcessesToUpdate::All)
    }

    fn read_one(pid: u32) -> Self {
        Self::load(ProcessesToUpdate::Some(&[Pid::from_u32(pid)]))
    }

    fn load(which: ProcessesToUpdate) -> Self {
        let mut system = System::new();
        system.refresh_processes_specifics(which, true, ProcessRefreshKind::nothing());
        Self(system)
    }

    fn get(&self, id: ProcessId) -> Option<&sysinfo::Process> {
        self.0.process(Pid::from_u32(id.pid)).filter(|process| {
            process.start_time() == id.started
                && !matches!(process.status(), ProcessStatus::Zombie | ProcessStatus::Dead)
        })
    }

    /// These processes and everything they started, parents first.
    fn tree(&self, mut tree: Vec<ProcessId>) -> Vec<ProcessId> {
        let mut children: HashMap<u32, Vec<ProcessId>> = HashMap::new();
        for (pid, process) in self.0.processes() {
            // On Linux the table also lists threads.
            if process.thread_kind().is_some() {
                continue;
            }
            if let Some(parent) = process.parent() {
                children
                    .entry(parent.as_u32())
                    .or_default()
                    .push(ProcessId { pid: pid.as_u32(), started: process.start_time() });
            }
        }
        let mut next = 0;
        while next < tree.len() {
            let parent = tree[next];
            next += 1;
            // Its ID now belongs to another process, whose children aren't ours.
            let current = self.0.process(Pid::from_u32(parent.pid));
            if current.is_some_and(|process| process.start_time() != parent.started) {
                continue;
            }
            for child in children.get(&parent.pid).into_iter().flatten() {
                // A child can't be older than its parent, unless the ID was reused.
                if child.started >= parent.started && !tree.contains(child) {
                    tree.push(*child);
                }
            }
        }
        tree
    }
}

/// Describes a running process, or `None` if it has already ended.
pub fn identify(pid: u32) -> Option<ProcessId> {
    let table = Table::read_one(pid);
    let process = table.0.process(Pid::from_u32(pid))?;
    let id = ProcessId { pid, started: process.start_time() };
    table.get(id).map(|_| id)
}

pub fn running(ids: impl IntoIterator<Item = ProcessId>) -> Vec<bool> {
    let table = Table::read();
    ids.into_iter().map(|id| table.get(id).is_some()).collect()
}

/// Asks a process to stop, then ends it and everything it started.
/// Returns whether everything has gone.
///
/// A program that deliberately detached itself earlier is not found.
pub fn stop(root: ProcessId) -> bool {
    let mut tree = Table::read().tree(vec![root]);
    if cfg!(unix) {
        signal(root, Signal::Term);
        if wait_for_all(&mut tree, GRACE, |_| {}) {
            return true;
        }
    }
    wait_for_all(&mut tree, GRACE, |id| signal(id, Signal::Kill))
}

/// Waits until the processes have gone, adding any children they start meanwhile.
fn wait_for_all(tree: &mut Vec<ProcessId>, limit: Duration, each: impl Fn(ProcessId)) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        let table = Table::read();
        *tree = table.tree(std::mem::take(tree));
        let mut alive = tree.iter().filter(|id| table.get(**id).is_some()).peekable();
        if alive.peek().is_none() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        alive.for_each(|id| each(*id));
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Signals exactly this process. Opening it before checking the start time means
/// a later process with the same ID can never receive the signal.
#[cfg(target_os = "linux")]
fn signal(id: ProcessId, signal: Signal) {
    use rustix::io::Errno;
    use rustix::process::{Pid, PidfdFlags, kill_process, pidfd_open, pidfd_send_signal};
    let Some(pid) = i32::try_from(id.pid).ok().and_then(Pid::from_raw) else { return };
    let signal = match signal {
        Signal::Term => rustix::process::Signal::TERM,
        _ => rustix::process::Signal::KILL,
    };
    let same = || identify(id.pid) == Some(id);
    let sent = pidfd_open(pid, PidfdFlags::empty())
        .and_then(|process| if same() { pidfd_send_signal(process, signal) } else { Ok(()) });
    // Old kernels and some containers don't allow this, so check and signal by
    // ID instead. If the process has already gone, there is nothing to do.
    if sent.is_err_and(|error| error != Errno::SRCH) && same() {
        let _ = kill_process(pid, signal);
    }
}

/// Signals this process, checking its start time immediately beforehand.
#[cfg(not(target_os = "linux"))]
fn signal(id: ProcessId, signal: Signal) {
    if let Some(process) = Table::read_one(id.pid).get(id) {
        process.kill_with(signal).unwrap_or_else(|| process.kill());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reused_id_is_a_different_process() {
        let me = identify(std::process::id()).unwrap();
        let earlier = ProcessId { started: me.started - 100, ..me };
        assert_eq!(running([me, earlier]), [true, false]);
        assert!(stop(earlier), "nothing to stop, and this test must survive");
    }

    #[cfg(unix)]
    #[test]
    fn stops_children_started_during_shutdown() {
        // The shell ignores the polite request and answers it by starting another child.
        let mut shell = std::process::Command::new("sh")
            .args(["-c", "trap 'sleep 61 &' TERM; sleep 60 & while :; do sleep 0.1; done"])
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let root = identify(shell.id()).unwrap();
        let reaper = std::thread::spawn(move || shell.wait());
        let before = Table::read().tree(vec![root]);
        assert!(before.len() >= 2, "{before:?}");
        let stale = ProcessId { started: root.started - 100, ..root };
        assert_eq!(Table::read().tree(vec![stale]), [stale], "children of a reused ID aren't ours");
        assert!(stop(root));
        reaper.join().unwrap().unwrap();
        assert!(!running(before).contains(&true));
    }
}
