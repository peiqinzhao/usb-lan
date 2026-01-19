//! Configuration file support for USB-LAN
//!
//! Configuration files are stored in:
//! - Linux: ~/.config/usb-lan/config.toml
//! - macOS: ~/Library/Application Support/usb-lan/config.toml

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Server configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    /// Port to listen on
    #[serde(default = "default_port")]
    pub port: u16,

    /// Bind address
    #[serde(default = "default_bind")]
    pub bind: String,

    /// Automatically unbind kernel drivers from HID devices
    #[serde(default)]
    pub auto_unbind_drivers: bool,

    /// Device filters (vendor_id:product_id patterns to expose)
    #[serde(default)]
    pub device_filters: Vec<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            port: default_port(),
            bind: default_bind(),
            auto_unbind_drivers: false,
            device_filters: Vec::new(),
        }
    }
}

/// Client configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientConfig {
    /// Default server hostname or IP
    pub default_host: Option<String>,

    /// Default server port
    #[serde(default = "default_port")]
    pub port: u16,

    /// Auto-reconnect on disconnect
    #[serde(default = "default_true")]
    pub auto_reconnect: bool,

    /// Reconnect delay in milliseconds
    #[serde(default = "default_reconnect_delay")]
    pub reconnect_delay_ms: u64,

    /// Maximum reconnect attempts (0 = infinite)
    #[serde(default)]
    pub max_reconnect_attempts: u32,

    /// Default device to connect (bus:address format)
    pub default_device: Option<String>,

    /// Mouse sensitivity multiplier (1.0 = normal)
    #[serde(default = "default_sensitivity")]
    pub mouse_sensitivity: f64,

    /// Invert mouse Y axis
    #[serde(default)]
    pub invert_mouse_y: bool,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            default_host: None,
            port: default_port(),
            auto_reconnect: true,
            reconnect_delay_ms: default_reconnect_delay(),
            max_reconnect_attempts: 0,
            default_device: None,
            mouse_sensitivity: default_sensitivity(),
            invert_mouse_y: false,
        }
    }
}

/// Combined configuration
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Config {
    #[serde(default)]
    pub server: ServerConfig,

    #[serde(default)]
    pub client: ClientConfig,
}

fn default_port() -> u16 {
    7878
}

fn default_bind() -> String {
    "0.0.0.0".to_string()
}

fn default_true() -> bool {
    true
}

fn default_reconnect_delay() -> u64 {
    1000
}

fn default_sensitivity() -> f64 {
    1.0
}

impl Config {
    /// Load configuration from the default config file location
    pub fn load() -> Result<Self> {
        let config_path = Self::config_path()?;

        if config_path.exists() {
            let contents = std::fs::read_to_string(&config_path)
                .with_context(|| format!("Failed to read config file: {}", config_path.display()))?;

            toml::from_str(&contents)
                .with_context(|| format!("Failed to parse config file: {}", config_path.display()))
        } else {
            // Return default config if file doesn't exist
            Ok(Self::default())
        }
    }

    /// Load configuration from a specific path
    pub fn load_from(path: &PathBuf) -> Result<Self> {
        let contents = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read config file: {}", path.display()))?;

        toml::from_str(&contents)
            .with_context(|| format!("Failed to parse config file: {}", path.display()))
    }

    /// Save configuration to the default config file location
    pub fn save(&self) -> Result<()> {
        let config_path = Self::config_path()?;

        // Create config directory if it doesn't exist
        if let Some(parent) = config_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create config directory: {}", parent.display()))?;
        }

        let contents = toml::to_string_pretty(self)
            .context("Failed to serialize config")?;

        std::fs::write(&config_path, contents)
            .with_context(|| format!("Failed to write config file: {}", config_path.display()))
    }

    /// Get the default config file path
    pub fn config_path() -> Result<PathBuf> {
        let config_dir = dirs::config_dir()
            .ok_or_else(|| anyhow::anyhow!("Could not determine config directory"))?;

        Ok(config_dir.join("usb-lan").join("config.toml"))
    }

    /// Create a default config file with comments
    pub fn create_default_config() -> Result<PathBuf> {
        let config_path = Self::config_path()?;

        // Create config directory if it doesn't exist
        if let Some(parent) = config_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let default_config = r#"# USB-LAN Configuration File
# Location: ~/.config/usb-lan/config.toml (Linux) or ~/Library/Application Support/usb-lan/config.toml (macOS)

[server]
# Port to listen on
port = 7878

# Bind address (0.0.0.0 for all interfaces)
bind = "0.0.0.0"

# Automatically unbind kernel drivers from HID devices
auto_unbind_drivers = false

# Device filters (empty = expose all devices)
# Format: "vendor_id:product_id" or "*" for any
# Example: device_filters = ["054c:036b", "046d:*"]
device_filters = []

[client]
# Default server hostname or IP (optional)
# default_host = "192.168.86.237"

# Server port
port = 7878

# Auto-reconnect on disconnect
auto_reconnect = true

# Reconnect delay in milliseconds
reconnect_delay_ms = 1000

# Maximum reconnect attempts (0 = infinite)
max_reconnect_attempts = 0

# Default device to connect (bus:address format, optional)
# default_device = "1:6"

# Mouse sensitivity multiplier (1.0 = normal)
mouse_sensitivity = 1.0

# Invert mouse Y axis
invert_mouse_y = false
"#;

        std::fs::write(&config_path, default_config)?;
        Ok(config_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = Config::default();
        assert_eq!(config.server.port, 7878);
        assert_eq!(config.client.port, 7878);
        assert!(config.client.auto_reconnect);
    }

    #[test]
    fn test_parse_config() {
        let toml_str = r#"
[server]
port = 8080

[client]
default_host = "192.168.1.100"
auto_reconnect = false
"#;
        let config: Config = toml::from_str(toml_str).unwrap();
        assert_eq!(config.server.port, 8080);
        assert_eq!(config.client.default_host, Some("192.168.1.100".to_string()));
        assert!(!config.client.auto_reconnect);
    }
}
