//! Launch and account separation logic for Multidock.
//!
//! Profile mode gives each account its own login, settings and sessions. It is
//! not a sandbox: the agent still runs as the current user and can read the
//! same files. Nothing here opens an agent's login files.

pub mod account;
pub mod agent;
pub mod appimage;
#[cfg_attr(not(unix), allow(dead_code))]
mod bar;
pub mod browser;
pub mod environment;
mod error;
pub mod keys;
pub mod launch;
pub mod name;
pub mod paths;
pub mod process;
#[cfg(unix)]
mod pty;
pub mod session;
pub mod settings;
pub mod shortcut;
pub mod terminal;

pub use error::{Error, Result};
