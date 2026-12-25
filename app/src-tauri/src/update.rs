//! Asks GitHub for the newest release. Sends nothing about the user or accounts.

use std::time::Duration;

use semver::Version;
use serde::{Deserialize, Serialize};
use ureq::tls::{RootCerts, TlsConfig};

const LATEST: &str = "https://api.github.com/repos/cagecube/multidock/releases/latest";
const RELEASES: &str = "https://github.com/cagecube/multidock/releases";
const LIMIT: Duration = Duration::from_secs(15);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

/// `None` when this is the newest version.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Update {
    version: String,
}

pub fn check() -> Result<Option<Update>, String> {
    let failed = |error: ureq::Error| format!("Couldn't check for updates: {error}");
    // Trusts what the system trusts, as browsers do.
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent =
        ureq::Agent::config_builder().timeout_global(Some(LIMIT)).tls_config(tls).build().into();
    let reply = agent
        .get(LATEST)
        .header("User-Agent", "multidock")
        .header("Accept", "application/vnd.github+json")
        .call();
    let release: Release = match reply {
        Ok(mut reply) => reply.body_mut().read_json().map_err(failed)?,
        // Nothing has been released yet.
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(error) => return Err(failed(error)),
    };
    Ok(newer(&release.tag_name, env!("CARGO_PKG_VERSION")))
}

fn newer(tag: &str, current: &str) -> Option<Update> {
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()?;
    (version > Version::parse(current).ok()?).then(|| Update { version: version.to_string() })
}

/// The page with downloads. Built here, so a reply can never choose another site.
pub fn page() -> String {
    format!("{RELEASES}/latest")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_version_is_an_update() {
        assert_eq!(newer("v0.10.0", "0.9.1"), Some(Update { version: "0.10.0".into() }));
        for tag in ["v0.9.1", "0.9.0", "v0.9.1-beta.1", "nightly", ""] {
            assert_eq!(newer(tag, "0.9.1"), None, "{tag}");
        }
    }
}
