mod schema;

pub use schema::*;

use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum ConfigError {
    #[error("Config file not found: {0}")]
    NotFound(String),
    #[error("Failed to read config file: {0}")]
    ReadError(#[from] std::io::Error),
    #[error("Failed to parse config: {0}")]
    ParseError(#[from] toml::de::Error),
}

impl Config {
    /// Load configuration.
    ///
    /// An explicitly requested path must exist — silently falling back to the
    /// defaults made a typo'd `--config` look like it had been applied.
    pub fn load(path: Option<&str>) -> Result<Self, ConfigError> {
        if let Some(explicit) = path {
            let path = Path::new(explicit);
            if !path.exists() {
                return Err(ConfigError::NotFound(explicit.to_string()));
            }
            log::info!("Loading config from: {}", explicit);
            let contents = fs::read_to_string(path)?;
            return Ok(toml::from_str(&contents)?);
        }

        for candidate in Self::default_paths() {
            if candidate.exists() {
                log::info!("Loading config from: {}", candidate.display());
                let contents = fs::read_to_string(&candidate)?;
                return Ok(toml::from_str(&contents)?);
            }
        }

        log::warn!("No config file found, using defaults");
        Ok(Config::default())
    }

    fn default_paths() -> Vec<PathBuf> {
        let mut paths = Vec::new();
        if let Some(dir) = dirs_next::config_dir() {
            paths.push(dir.join("kylisi-dm/config.toml"));
        }
        paths.push(PathBuf::from("/etc/kylisi-dm/config.toml"));
        paths
    }

    /// Parse config from a string (used by the tests).
    #[allow(dead_code)] // exercised by the tests below
    pub fn parse_str(contents: &str) -> Result<Self, ConfigError> {
        Ok(toml::from_str(contents)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_missing_config_is_an_error() {
        let err = Config::load(Some("/nonexistent/kylisi-dm/config.toml")).unwrap_err();
        assert!(matches!(err, ConfigError::NotFound(_)), "got {:?}", err);
    }

    #[test]
    fn shipped_default_config_parses() {
        let contents = include_str!("../../config/default.toml");
        let config = Config::parse_str(contents).expect("default.toml must parse");
        assert_eq!(config.sessions.default, "Hyprland");
        assert_eq!(config.visuals.color, "#1a1a2e");
        assert_eq!(config.advanced.session_dirs.len(), 2);
    }

    #[test]
    fn partial_config_falls_back_to_defaults() {
        let config = Config::parse_str("[ui]\naccent_color = \"#00ff00\"\n").unwrap();
        assert_eq!(config.ui.accent_color, "#00ff00");
        assert_eq!(config.ui.clock_format, "%H:%M");
    }
}
