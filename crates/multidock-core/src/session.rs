use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::paths::{Paths, write_private};
use crate::process::{self, ProcessId};
use crate::{Error, Result, name};

/// One agent running under one account. Arguments are not kept, because they
/// can contain private text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub account: String,
    pub agent: String,
    pub project: PathBuf,
    pub process: ProcessId,
    /// Seconds since 1970.
    pub started_at: u64,
}

impl Session {
    pub fn running_time(&self) -> Duration {
        Duration::from_secs(now().saturating_sub(self.started_at))
    }
}

pub struct Sessions<'a> {
    paths: &'a Paths,
}

impl<'a> Sessions<'a> {
    pub fn new(paths: &'a Paths) -> Self {
        Self { paths }
    }

    fn file(&self, id: &str) -> PathBuf {
        self.paths.sessions().join(format!("{id}.json"))
    }

    /// Lists running sessions, oldest first, and forgets the ones that ended.
    pub fn list(&self) -> Result<Vec<Session>> {
        let _lock = self.lock()?;
        self.list_locked()
    }

    pub(crate) fn lock(&self) -> Result<fs::File> {
        self.paths.lock("sessions")
    }

    /// As [`Sessions::list`], for a caller that already holds the lock.
    pub(crate) fn list_locked(&self) -> Result<Vec<Session>> {
        let folder = self.paths.sessions();
        let mut saved = Vec::new();
        for entry in fs::read_dir(&folder).map_err(Error::io(&folder))? {
            let path = entry.map_err(Error::io(&folder))?.path();
            if path.extension().is_none_or(|extension| extension != "json") {
                continue;
            }
            match fs::read(&path) {
                // A damaged record can't be matched to a process, so it is skipped.
                Ok(bytes) => saved.extend(serde_json::from_slice::<Session>(&bytes)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(Error::io(&path)(error)),
            }
        }
        let alive = process::running(saved.iter().map(|session| session.process));
        let mut sessions = Vec::new();
        for (session, alive) in saved.into_iter().zip(alive) {
            if alive {
                sessions.push(session);
            } else {
                self.forget_locked(&session)?;
            }
        }
        sessions.sort_by(|a, b| (a.started_at, &a.id).cmp(&(b.started_at, &b.id)));
        Ok(sessions)
    }

    pub fn get(&self, id: &str) -> Result<Session> {
        self.list()?
            .into_iter()
            .find(|session| session.id == id)
            .ok_or_else(|| Error::UnknownSession(id.escape_default().to_string()))
    }

    /// Records a session. The caller must hold the lock.
    pub(crate) fn record(
        &self,
        account: &str,
        agent: &str,
        project: &Path,
        process: ProcessId,
    ) -> Result<Session> {
        let used: Vec<String> = self.list_locked()?.into_iter().map(|session| session.id).collect();
        let base = format!("{}-{agent}", name::folder_for(account)?);
        let id = (1..)
            .map(|number| format!("{base}-{number}"))
            .find(|id| !used.contains(id))
            .expect("there is always a free number");
        let session = Session {
            id,
            account: account.to_string(),
            agent: agent.to_string(),
            // For display only. Paths that aren't valid text can't be saved as they are.
            project: project.to_string_lossy().into_owned().into(),
            process,
            started_at: now(),
        };
        let bytes = serde_json::to_vec(&session).expect("sessions always serialize");
        write_private(&self.file(&session.id), &bytes)?;
        Ok(session)
    }

    /// Removes a record, unless the ID now belongs to a newer session.
    pub(crate) fn forget(&self, session: &Session) -> Result<()> {
        let _lock = self.lock()?;
        self.forget_locked(session)
    }

    fn forget_locked(&self, session: &Session) -> Result<()> {
        let path = self.file(&session.id);
        let current = fs::read(&path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
        if current.as_ref() != Some(session) {
            return Ok(());
        }
        match fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(Error::io(&path)(error)),
            _ => Ok(()),
        }
    }

    pub fn stop(&self, id: &str) -> Result<Session> {
        let session = self.get(id)?;
        if !process::stop(session.process) {
            return Err(Error::StopFailed(session.id));
        }
        self.forget(&session)?;
        Ok(session)
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_sessions_and_forgets_dead_ones() {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::open(folder.path().join("home")).unwrap();
        let sessions = Sessions::new(&paths);
        let alive = process::identify(std::process::id()).unwrap();
        let dead = ProcessId { started: 1, ..alive };
        let project = Path::new("/project");
        let lock = sessions.lock().unwrap();
        let first = sessions.record("Client A", "codex", project, alive).unwrap();
        let second = sessions.record("Client A", "codex", project, dead).unwrap();
        drop(lock);
        assert_eq!((first.id.as_str(), second.id.as_str()), ("client-a-codex-1", "client-a-codex-2"));
        assert_eq!(sessions.list().unwrap(), [first]);
        assert!(matches!(sessions.stop("client-a-codex-2"), Err(Error::UnknownSession(_))));
        assert!(sessions.stop("../accounts").is_err());
    }
}
