use std::path::Path;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKind {
    Wayland,
    X11,
}

impl SessionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SessionKind::Wayland => "wayland",
            SessionKind::X11 => "x11",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Session {
    pub name: String,
    /// The raw `Exec` value from the desktop entry.
    pub command: String,
    pub desktop_names: Vec<String>,
    pub kind: SessionKind,
}

impl Session {
    /// Split `command` into an argv, honouring quotes and dropping the
    /// field codes (`%f`, `%U`, ...) that desktop entries may contain.
    pub fn command_args(&self) -> Vec<String> {
        parse_exec(&self.command)
    }

    /// Environment greetd should hand to the session so clients and portals
    /// know which desktop they are running under.
    pub fn greetd_env(&self) -> Vec<String> {
        let mut env = vec![format!("XDG_SESSION_TYPE={}", self.kind.as_str())];

        let desktop = self.desktop_names.join(":");
        if !desktop.is_empty() {
            env.push(format!("XDG_CURRENT_DESKTOP={}", desktop));
            env.push(format!("XDG_SESSION_DESKTOP={}", self.desktop_names[0]));
        }

        env
    }
}

#[derive(Error, Debug)]
pub enum ParseError {
    #[error("Failed to read desktop file: {0}")]
    IoError(#[from] std::io::Error),
    #[error("Missing required field: {0}")]
    MissingField(String),
    #[error("Parse error: {0}")]
    Invalid(String),
}

/// Split a desktop-entry `Exec` line into argv.
///
/// Handles single and double quotes and backslash escapes, which the previous
/// `split_whitespace()` call broke on (e.g. `Exec=foo --config "/a b/c.conf"`).
pub fn parse_exec(exec: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut chars = exec.chars().peekable();
    let mut in_arg = false;
    let mut quote: Option<char> = None;

    while let Some(c) = chars.next() {
        match c {
            '\\' if quote != Some('\'') => {
                if let Some(next) = chars.next() {
                    current.push(next);
                    in_arg = true;
                }
            }
            '"' | '\'' => {
                match quote {
                    Some(open) if open == c => quote = None,
                    Some(_) => current.push(c),
                    None => {
                        quote = Some(c);
                        in_arg = true;
                    }
                }
            }
            c if c.is_whitespace() && quote.is_none() => {
                if in_arg {
                    args.push(std::mem::take(&mut current));
                    in_arg = false;
                }
            }
            // Field codes are placeholders filled in by the launcher; a
            // display manager has nothing to substitute, so drop them.
            '%' if quote.is_none() => {
                if let Some(code) = chars.next() {
                    if !matches!(code, '%') {
                        continue;
                    }
                    current.push('%');
                    in_arg = true;
                }
            }
            c => {
                current.push(c);
                in_arg = true;
            }
        }
    }

    if in_arg && !current.is_empty() {
        args.push(current);
    }

    args
}

/// Parse a session desktop entry. Returns `Ok(None)` for entries that exist but
/// should not be offered to the user (`Hidden`, `NoDisplay`, or a missing
/// `TryExec` binary).
pub fn parse_desktop_file(path: &Path, kind: SessionKind) -> Result<Option<Session>, ParseError> {
    let entry = freedesktop_entry_parser::parse_entry(path)
        .map_err(|e| ParseError::Invalid(e.to_string()))?;

    let section = entry.section("Desktop Entry");

    if is_true(section.attr("Hidden")) || is_true(section.attr("NoDisplay")) {
        log::debug!("Skipping hidden session: {}", path.display());
        return Ok(None);
    }

    if let Some(try_exec) = section.attr("TryExec") {
        let binary = try_exec.trim();
        if !binary.is_empty() && !binary_available(binary) {
            log::debug!(
                "Skipping session {}: TryExec {:?} not found",
                path.display(),
                binary
            );
            return Ok(None);
        }
    }

    let name = section
        .attr("Name")
        .ok_or_else(|| ParseError::MissingField("Name".to_string()))?
        .to_string();

    let command = section
        .attr("Exec")
        .ok_or_else(|| ParseError::MissingField("Exec".to_string()))?
        .to_string();

    let desktop_names: Vec<String> = section
        .attr("DesktopNames")
        .map(|s: &str| {
            s.split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();

    Ok(Some(Session {
        name,
        command,
        desktop_names,
        kind,
    }))
}

fn is_true(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("true") | Some("1"))
}

fn binary_available(binary: &str) -> bool {
    let candidate = Path::new(binary);
    if candidate.is_absolute() {
        return candidate.is_file();
    }

    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };

    std::env::split_paths(&path).any(|dir| dir.join(binary).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(command: &str, desktop_names: &[&str], kind: SessionKind) -> Session {
        Session {
            name: "Test".into(),
            command: command.into(),
            desktop_names: desktop_names.iter().map(|s| s.to_string()).collect(),
            kind,
        }
    }

    #[test]
    fn splits_plain_commands() {
        assert_eq!(parse_exec("Hyprland"), vec!["Hyprland"]);
        assert_eq!(
            parse_exec("dbus-run-session sway -d"),
            vec!["dbus-run-session", "sway", "-d"]
        );
    }

    #[test]
    fn keeps_quoted_arguments_together() {
        assert_eq!(
            parse_exec(r#"foo --config "/home/me/my config/conf" --x"#),
            vec!["foo", "--config", "/home/me/my config/conf", "--x"]
        );
        assert_eq!(
            parse_exec("foo --title 'hello world'"),
            vec!["foo", "--title", "hello world"]
        );
    }

    #[test]
    fn strips_field_codes_and_escapes() {
        assert_eq!(parse_exec("my-session %f"), vec!["my-session"]);
        assert_eq!(
            parse_exec(r"my-session --flag=a\%b %U"),
            vec!["my-session", "--flag=a%b"]
        );
        assert_eq!(parse_exec("100%%"), vec!["100%"]);
    }

    #[test]
    fn handles_empty_and_unbalanced_input() {
        assert!(parse_exec("").is_empty());
        assert!(parse_exec("   ").is_empty());
        assert_eq!(parse_exec("foo 'bar"), vec!["foo", "bar"]);
    }

    #[test]
    fn env_describes_the_desktop() {
        let env = session("sway", &["sway", "wlroots"], SessionKind::Wayland).greetd_env();
        assert!(env.contains(&"XDG_SESSION_TYPE=wayland".to_string()));
        assert!(env.contains(&"XDG_CURRENT_DESKTOP=sway:wlroots".to_string()));
        assert!(env.contains(&"XDG_SESSION_DESKTOP=sway".to_string()));

        let env = session("i3", &[], SessionKind::X11).greetd_env();
        assert_eq!(env, vec!["XDG_SESSION_TYPE=x11".to_string()]);
    }
}
