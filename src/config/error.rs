use std::path::PathBuf;

/// Represents errors that can occur while loading application configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// Occurs when the configuration file cannot be read.
    #[error("Failed to read configuration file '{path}': {source}")]
    FileRead {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// Occurs when the TOML configuration cannot be parsed.
    #[error("Failed to parse TOML configuration: {0}")]
    TomlParse(#[from] toml::de::Error),
}
