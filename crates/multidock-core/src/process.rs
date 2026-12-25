//! Finding and stopping processes by ID and start time, never by ID alone.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System};

const GRACE: Duration = Duration::from_secs(5);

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
        let mut system = System::new();
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
        Self(system)
    }

    fn get(&self, id: ProcessId) -> Option<&sysinfo::Process> {
        self.0.process(Pid::from_u32(id.pid)).filter(|process| {
            process.start_time() == id.started
                && !matches!(process.status(), ProcessStatus::Zombie | ProcessStatus::Dead)
        })
    }

    /// The process and everything it started, parents first.
    fn tree(&self, root: ProcessId) -> Vec<ProcessId> {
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
        let mut tree = vec![root];
        let mut next = 0;
        while next < tree.len() {
            let parent = tree[next];
            for child in children.get(&parent.pid).into_iter().flatten() {
                // A child can't be older than its parent, unless the ID was reused.
                if child.started >= parent.started && !tree.contains(child) {
                    tree.push(*child);
                }
            }
            next += 1;
        }
        tree
    }
}

/// Describes a running process, or `None` if it has already ended.
pub fn identify(pid: u32) -> Option<ProcessId> {
    let table = Table::read();
    let process = table.0.process(Pid::from_u32(pid))?;
    let id = ProcessId { pid, started: process.start_time() };
    table.get(id).map(|_| id)
}

pub fn running(ids: impl IntoIterator<Item = ProcessId>) -> Vec<bool> {
    let table = Table::read();
    ids.into_iter().map(|id| table.get(id).is_some()).collect()
}

/// Asks a process to stop, then ends it and anything it left behind.
/// Returns whether everything has gone.
pub fn stop(root: ProcessId) -> bool {
    let table = Table::read();
    let Some(process) = table.get(root) else { return true };
    let tree = table.tree(root);
    if cfg!(unix) {
        process.kill_with(sysinfo::Signal::Term);
        if wait_for_all(&tree, GRACE) {
            return true;
        }
    }
    let table = Table::read();
    for id in &tree {
        if let Some(process) = table.get(*id) {
            process.kill();
        }
    }
    wait_for_all(&tree, GRACE)
}

fn wait_for_all(ids: &[ProcessId], limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        if !running(ids.iter().copied()).contains(&true) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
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
}
