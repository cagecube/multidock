use crate::{Error, Result};

const MAX_LENGTH: usize = 40;

/// Device names Windows reserves, whatever the case or extension.
const RESERVED: [&str; 4] = ["con", "prn", "aux", "nul"];

/// Checks an account name and returns the folder name for it.
///
/// Names that differ only in case, spaces, dashes or underscores give the same
/// folder, so they count as the same account on every system.
pub fn folder_for(name: &str) -> Result<String> {
    let invalid = |reason| Error::InvalidName { name: name.escape_default().to_string(), reason };
    if name.is_empty() {
        return Err(invalid("it is empty"));
    }
    if name.len() > MAX_LENGTH {
        return Err(invalid("it is longer than 40 characters"));
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_')) {
        return Err(invalid("use only the letters A to Z, digits, spaces, dashes and underscores"));
    }
    let edges = [name.chars().next(), name.chars().last()];
    if !edges.iter().flatten().all(char::is_ascii_alphanumeric) {
        return Err(invalid("it must start and end with a letter or digit"));
    }
    let folder = name.to_ascii_lowercase().replace([' ', '_'], "-");
    if is_reserved(&folder) {
        return Err(invalid("Windows reserves this name"));
    }
    Ok(folder)
}

fn is_reserved(folder: &str) -> bool {
    RESERVED.contains(&folder)
        || ["com", "lpt"].iter().any(|port| {
            folder
                .strip_prefix(port)
                .is_some_and(|rest| rest.len() == 1 && rest.chars().all(|c| c.is_ascii_digit()))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_ordinary_names() {
        assert_eq!(folder_for("Work").unwrap(), "work");
        assert_eq!(folder_for("Client A").unwrap(), "client-a");
        assert_eq!(folder_for("client_a").unwrap(), "client-a");
        assert_eq!(folder_for("7").unwrap(), "7");
    }

    #[test]
    fn rejects_unsafe_names() {
        let long = "a".repeat(41);
        for name in [
            "", " ", ".", "..", "../x", "a/b", "a\\b", "/etc", "C:", "a.b", "a\0b", "a\nb", "-rf", "a ",
            " a", "_a", "$HOME", "a;b", "é", "con", "NUL", "Com1", "lpt9", "a\u{1b}b", &long,
        ] {
            assert!(folder_for(name).is_err(), "{name:?} should be rejected");
        }
    }

    #[test]
    fn allows_names_that_only_resemble_reserved_ones() {
        for name in ["console", "com", "com10", "auxiliary"] {
            assert!(folder_for(name).is_ok(), "{name:?} should be accepted");
        }
    }
}
