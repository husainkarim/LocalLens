use serde::Deserialize;
use std::fs;

use crate::config::error::ConfigError;

/// Represents the application's configuration settings.
#[derive(Debug, Deserialize)]
pub struct AppConfig {
    /// Server configuration.
    pub server: ServerConfig,
}

/// Holds the HTTP server configuration.
#[derive(Debug, Deserialize)]
pub struct ServerConfig {
    /// Host address the server will bind to.
    pub host: String,

    /// Port number the server will listen on.
    pub port: u16,
}

/// Loads and deserializes application configuration from a TOML file.
///
/// Reads `config.toml` from the current working directory and
/// converts its contents into an `AppConfig` instance.
///
/// # Errors
///
/// Returns `ConfigError::FileRead` if the configuration file cannot be read.
///
/// Returns `ConfigError::TomlParse` if the TOML contents are invalid
/// or do not match the expected configuration structure.
pub fn load_config() -> Result<AppConfig, ConfigError> {

    // Read the configuration file.
    let contents = fs::read_to_string("config.toml")
        .map_err(|source| ConfigError::FileRead {
            path: "config.toml".into(),
            source,
        })?;

    // Deserialize the TOML contents into the application configuration.
    let config = toml::from_str(&contents)?;

    Ok(config)
}