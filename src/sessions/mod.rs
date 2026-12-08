mod parser;

#[allow(unused_imports)] // error type is part of the module's surface
pub use parser::{ParseError, Session, SessionKind};

use crate::config::Config;
use std::collections::HashSet;
use std::path::Path;
use walkdir::WalkDir;

pub fn detect_sessions(config: &Config) -> Vec<Session> {
    let mut sessions = Vec::new();

    for dir in &config.advanced.session_dirs {
        let path = Path::new(dir);
        if !path.exists() {
            log::debug!("Session directory not found: {}", dir);
            continue;
        }

        let kind = if dir.contains("xsessions") {
            SessionKind::X11
        } else {
            SessionKind::Wayland
        };

        for entry in WalkDir::new(path).max_depth(1).into_iter().flatten() {
            let path = entry.path();
            if path.extension().map(|e| e == "desktop").unwrap_or(false) {
                match parser::parse_desktop_file(path, kind) {
                    Ok(Some(session)) => {
                        log::info!("Found session: {} ({})", session.name, session.command);
                        sessions.push(session);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        log::warn!("Failed to parse {}: {}", path.display(), e);
                    }
                }
            }
        }
    }

    for custom in &config.sessions.custom {
        sessions.push(Session {
            name: custom.name.clone(),
            command: custom.command.clone(),
            desktop_names: Vec::new(),
            kind: SessionKind::Wayland,
        });
    }

    sessions.sort_by(|a, b| a.name.cmp(&b.name));

    // The same session shows up in several directories; keep the first entry
    // for each name so the list has no duplicates.
    let mut seen = HashSet::new();
    sessions.retain(|session| {
        if seen.insert(session.name.clone()) {
            true
        } else {
            log::debug!("Ignoring duplicate session: {}", session.name);
            false
        }
    });

    sessions
}
