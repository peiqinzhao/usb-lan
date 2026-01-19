//! Application state management

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex, RwLock};
use tracing::{debug, error, info};

use crate::discovery::MdnsBrowser;
use crate::input_worker::InputWorker;
use usb_lan_client::DeviceSelector;
use usb_lan_core::DeviceInfo;

/// Atomic flag for hide_on_close setting (accessible from sync context)
static HIDE_ON_CLOSE: AtomicBool = AtomicBool::new(true);

/// Get hide_on_close setting (thread-safe, sync)
pub fn get_hide_on_close() -> bool {
    HIDE_ON_CLOSE.load(Ordering::SeqCst)
}

/// Set hide_on_close setting (thread-safe, sync)
pub fn set_hide_on_close(value: bool) {
    HIDE_ON_CLOSE.store(value, Ordering::SeqCst);
}

/// Connection status
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "status")]
pub enum ConnectionStatus {
    #[serde(rename = "disconnected")]
    Disconnected,
    #[serde(rename = "connecting")]
    Connecting { device: String },
    #[serde(rename = "connected")]
    Connected { device: String, device_type: String },
    #[serde(rename = "reconnecting")]
    Reconnecting { device: String, attempt: u32 },
    #[serde(rename = "error")]
    Error { message: String },
}

/// Connection settings
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ConnectionSettings {
    pub host: String,
    pub port: u16,
    pub sensitivity: f64,
    pub invert_y: bool,
    pub auto_reconnect: bool,
    pub reconnect_delay_ms: u64,
    #[serde(default)]
    pub host_history: Vec<String>,
    #[serde(default)]
    pub hide_on_close: bool,
    #[serde(default)]
    pub start_minimized: bool,
}

impl Default for ConnectionSettings {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: 7878,
            sensitivity: 1.0,
            invert_y: false,
            auto_reconnect: true,
            reconnect_delay_ms: 1000,
            host_history: Vec::new(),
            hide_on_close: true,  // Default to menu bar mode
            start_minimized: false,
        }
    }
}

impl ConnectionSettings {
    /// Get the settings file path
    fn settings_path() -> Option<PathBuf> {
        dirs::config_dir().map(|p| p.join("usb-lan-gui").join("settings.json"))
    }

    /// Load settings from disk
    pub fn load() -> Self {
        if let Some(path) = Self::settings_path() {
            if path.exists() {
                match std::fs::read_to_string(&path) {
                    Ok(content) => {
                        match serde_json::from_str(&content) {
                            Ok(settings) => {
                                info!("Loaded settings from {:?}", path);
                                return settings;
                            }
                            Err(e) => {
                                error!("Failed to parse settings: {}", e);
                            }
                        }
                    }
                    Err(e) => {
                        error!("Failed to read settings file: {}", e);
                    }
                }
            }
        }
        debug!("Using default settings");
        Self::default()
    }

    /// Save settings to disk
    pub fn save(&self) {
        if let Some(path) = Self::settings_path() {
            // Create parent directory if needed
            if let Some(parent) = path.parent() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    error!("Failed to create settings directory: {}", e);
                    return;
                }
            }
            match serde_json::to_string_pretty(self) {
                Ok(content) => {
                    if let Err(e) = std::fs::write(&path, content) {
                        error!("Failed to write settings: {}", e);
                    } else {
                        debug!("Saved settings to {:?}", path);
                    }
                }
                Err(e) => {
                    error!("Failed to serialize settings: {}", e);
                }
            }
        }
    }

    /// Add a host to history (if not already present)
    pub fn add_to_history(&mut self, host: &str) {
        if host.is_empty() {
            return;
        }
        // Remove if already exists (to move to front)
        self.host_history.retain(|h| h != host);
        // Add to front
        self.host_history.insert(0, host.to_string());
        // Keep only last 10 entries
        self.host_history.truncate(10);
    }
}

/// Active connection info
pub struct ActiveConnection {
    pub selector: DeviceSelector,
    pub device_info: DeviceInfo,
    pub cancel_token: Arc<AtomicBool>,
}

/// Shared application state
pub struct AppState {
    /// Current connection status
    pub status: RwLock<ConnectionStatus>,
    /// Current connection settings
    pub settings: RwLock<ConnectionSettings>,
    /// Active connection (if any)
    pub active_connection: Mutex<Option<ActiveConnection>>,
    /// Input worker for processing HID reports
    pub input_worker: Mutex<Option<InputWorker>>,
    /// Channel to send shutdown signal
    pub shutdown_tx: Mutex<Option<mpsc::Sender<()>>>,
    /// mDNS browser for server discovery
    pub mdns_browser: Mutex<Option<MdnsBrowser>>,
}

impl AppState {
    pub fn new() -> Self {
        // Load settings from disk
        let settings = ConnectionSettings::load();
        // Update atomic for sync access
        set_hide_on_close(settings.hide_on_close);

        // Start mDNS browser for server discovery
        let mdns_browser = match MdnsBrowser::new() {
            Ok(browser) => {
                info!("mDNS discovery enabled");
                Some(browser)
            }
            Err(e) => {
                error!("Failed to start mDNS browser: {}. Discovery disabled.", e);
                None
            }
        };

        Self {
            status: RwLock::new(ConnectionStatus::Disconnected),
            settings: RwLock::new(settings),
            active_connection: Mutex::new(None),
            input_worker: Mutex::new(None),
            shutdown_tx: Mutex::new(None),
            mdns_browser: Mutex::new(mdns_browser),
        }
    }

    pub async fn set_status(&self, status: ConnectionStatus) {
        let mut s = self.status.write().await;
        *s = status;
    }

    pub async fn get_status(&self) -> ConnectionStatus {
        self.status.read().await.clone()
    }

    pub async fn get_settings(&self) -> ConnectionSettings {
        self.settings.read().await.clone()
    }

    pub async fn update_settings(&self, settings: ConnectionSettings) {
        // Update the atomic for sync access
        set_hide_on_close(settings.hide_on_close);
        // Save to disk
        settings.save();
        let mut s = self.settings.write().await;
        *s = settings;
    }

    pub async fn is_connected(&self) -> bool {
        matches!(*self.status.read().await, ConnectionStatus::Connected { .. })
    }

    pub async fn cancel_connection(&self) {
        // Signal cancellation
        if let Some(conn) = self.active_connection.lock().await.as_ref() {
            conn.cancel_token.store(true, Ordering::SeqCst);
        }

        // Send shutdown signal
        if let Some(tx) = self.shutdown_tx.lock().await.take() {
            let _ = tx.send(()).await;
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}
