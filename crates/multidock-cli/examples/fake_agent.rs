//! Stands in for a real agent in tests. It saves what it was given, then waits.
//!
//! It writes `<name>-<account>.json` to FAKE_AGENT_OUT, and runs until a file
//! called `release` appears there.

use std::path::PathBuf;
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "exit-7") {
        std::process::exit(7);
    }
    let Some(out) = std::env::var_os("FAKE_AGENT_OUT").map(PathBuf::from) else { return };
    let program = std::env::current_exe().unwrap();
    let env: std::collections::BTreeMap<String, String> = std::env::vars_os()
        .map(|(name, value)| (name.to_string_lossy().into(), value.to_string_lossy().into()))
        .collect();
    let report = serde_json::json!({
        "args": args,
        "env": env,
        "cwd": std::env::current_dir().unwrap(),
    });
    let label = args.last().cloned().unwrap_or_default();
    let name = format!("{}-{label}", program.file_stem().unwrap().to_string_lossy());
    let partial = out.join(format!("{name}.partial"));
    std::fs::write(&partial, report.to_string()).unwrap();
    std::fs::rename(partial, out.join(format!("{name}.json"))).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while !out.join("release").exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
}
