use std::ffi::OsString;

use crate::agent::Agent;
use crate::appimage;

/// Windows treats `Path` and `PATH` as the same variable.
const IGNORE_CASE: bool = cfg!(windows);

/// The variables that this process was started with, for starting other programs.
pub fn inherited() -> Vec<(OsString, OsString)> {
    let variables = std::env::vars_os().collect();
    if cfg!(target_os = "linux") { appimage::clean(variables) } else { variables }
}

/// Removes every variable that could carry another account into a session.
///
/// All agents' rules apply, not only the one being started, because one agent
/// can start another.
pub fn clean(
    inherited: impl IntoIterator<Item = (OsString, OsString)>,
    agents: &[Agent],
) -> Vec<(OsString, OsString)> {
    inherited.into_iter().filter(|(name, _)| !is_removed(&name.to_string_lossy(), agents)).collect()
}

/// Whether a variable is taken out of every session.
pub fn is_removed(name: &str, agents: &[Agent]) -> bool {
    is_removed_with(name, agents, IGNORE_CASE)
}

fn is_removed_with(name: &str, agents: &[Agent], ignore_case: bool) -> bool {
    agents.iter().any(|agent| {
        let listed = |rules: &[String]| rules.iter().any(|rule| matches(rule, name, ignore_case));
        let sets = agent.env.keys().any(|key| same(key, name, ignore_case));
        let key = listed(&agent.api_key_env);
        sets || key || (listed(&agent.remove_env) && !listed(&agent.keep_env))
    })
}

/// Sets a variable, replacing any earlier value.
pub fn set(env: &mut Vec<(OsString, OsString)>, name: &str, value: impl Into<OsString>) {
    env.retain(|(known, _)| !same(&known.to_string_lossy(), name, IGNORE_CASE));
    env.push((name.into(), value.into()));
}

fn matches(rule: &str, name: &str, ignore_case: bool) -> bool {
    match rule.strip_suffix('*') {
        Some(start) => name.get(..start.len()).is_some_and(|head| same(head, start, ignore_case)),
        None => same(rule, name, ignore_case),
    }
}

fn same(a: &str, b: &str, ignore_case: bool) -> bool {
    if ignore_case { a.eq_ignore_ascii_case(b) } else { a == b }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Catalog;

    #[test]
    fn removes_every_login_and_folder_variable() {
        let catalog = Catalog::built_in().unwrap();
        for name in [
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_BASE_URL",
            "ANTHROPIC_PROFILE",
            "CLAUDECODE",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "CLAUDE_CODE_OAUTH_REFRESH_TOKEN",
            "CLAUDE_CODE_USE_BEDROCK",
            "CLAUDE_CONFIG_DIR",
            "CLAUDE_SECURESTORAGE_CONFIG_DIR",
            "OPENAI_API_KEY",
            "OPENAI_IDENTITY_TOKEN_FILE",
            "CODEX_API_KEY",
            "CODEX_ACCESS_TOKEN",
            "CODEX_HOME",
            "CODEX_SQLITE_HOME",
            "XAI_API_KEY",
            "GROK_HOME",
            "GROK_AUTH_PATH",
            "GROK_AUTH_PROVIDER_COMMAND",
            "GEMINI_API_KEY",
            "GEMINI_CLI_HOME",
            "GEMINI_FORCE_ENCRYPTED_FILE_STORAGE",
            "GOOGLE_API_KEY",
            "GOOGLE_APPLICATION_CREDENTIALS",
            "GOOGLE_GENAI_USE_VERTEXAI",
        ] {
            assert!(is_removed(name, catalog.agents()), "{name} should be removed");
        }
        for name in ["PATH", "HOME", "HTTPS_PROXY", "CODEX_CA_CERTIFICATE", "XAUTHORITY", "é"] {
            assert!(!is_removed(name, catalog.agents()), "{name} should be kept");
        }
    }

    #[test]
    fn windows_ignores_case_and_other_systems_do_not() {
        let catalog = Catalog::built_in().unwrap();
        assert!(is_removed_with("anthropic_api_key", catalog.agents(), true));
        assert!(!is_removed_with("anthropic_api_key", catalog.agents(), false));
    }

    #[test]
    fn set_replaces_the_old_value() {
        let mut env = vec![("A".into(), "1".into()), ("B".into(), "2".into())];
        set(&mut env, "A", "3");
        assert_eq!(env, [("B".into(), "2".into()), ("A".into(), OsString::from("3"))]);
    }
}
