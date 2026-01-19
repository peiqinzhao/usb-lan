//! mDNS service discovery for USB-LAN servers

use mdns_sd::{ServiceDaemon, ServiceEvent, Receiver};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tracing::{debug, error, info, warn};

/// Service type for USB-LAN discovery
pub const SERVICE_TYPE: &str = "_usb-lan._tcp.local.";

/// Discovered server information
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DiscoveredServer {
    /// Display name of the server
    pub name: String,
    /// IP address
    pub host: String,
    /// Port number
    pub port: u16,
}

/// mDNS browser for discovering USB-LAN servers
pub struct MdnsBrowser {
    daemon: ServiceDaemon,
    receiver: Receiver<ServiceEvent>,
    servers: Arc<RwLock<HashMap<String, DiscoveredServer>>>,
}

impl MdnsBrowser {
    /// Create a new mDNS browser
    pub fn new() -> Result<Self, mdns_sd::Error> {
        let daemon = ServiceDaemon::new()?;
        let receiver = daemon.browse(SERVICE_TYPE)?;

        info!("mDNS: Started browsing for USB-LAN servers");

        Ok(Self {
            daemon,
            receiver,
            servers: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    /// Get a clone of the servers map for background processing
    pub fn servers_handle(&self) -> Arc<RwLock<HashMap<String, DiscoveredServer>>> {
        Arc::clone(&self.servers)
    }

    /// Process discovery events (call this periodically)
    pub fn process_events(&self) {
        // Process events with a short timeout
        while let Ok(event) = self.receiver.try_recv() {
            match event {
                ServiceEvent::ServiceResolved(info) => {
                    let name = info.get_fullname().to_string();

                    // Get the first IPv4 address
                    let host = info
                        .get_addresses()
                        .iter()
                        .find(|addr| addr.is_ipv4())
                        .map(|addr| addr.to_string());

                    if let Some(host) = host {
                        let server = DiscoveredServer {
                            name: info.get_property_val_str("name")
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| {
                                    // Extract instance name from fullname
                                    info.get_fullname()
                                        .split('.')
                                        .next()
                                        .unwrap_or("USB-LAN Server")
                                        .to_string()
                                }),
                            host,
                            port: info.get_port(),
                        };

                        info!("mDNS: Discovered server '{}' at {}:{}",
                              server.name, server.host, server.port);

                        if let Ok(mut servers) = self.servers.write() {
                            servers.insert(name, server);
                        }
                    }
                }
                ServiceEvent::ServiceRemoved(_, fullname) => {
                    info!("mDNS: Server removed: {}", fullname);
                    if let Ok(mut servers) = self.servers.write() {
                        servers.remove(&fullname);
                    }
                }
                ServiceEvent::SearchStarted(_) => {
                    debug!("mDNS: Search started");
                }
                ServiceEvent::SearchStopped(_) => {
                    debug!("mDNS: Search stopped");
                }
                _ => {}
            }
        }
    }

    /// Get list of currently discovered servers
    pub fn get_servers(&self) -> Vec<DiscoveredServer> {
        self.process_events();
        if let Ok(servers) = self.servers.read() {
            servers.values().cloned().collect()
        } else {
            Vec::new()
        }
    }

    /// Shutdown the browser
    pub fn shutdown(self) {
        if let Err(e) = self.daemon.shutdown() {
            error!("Failed to shutdown mDNS daemon: {}", e);
        }
        info!("mDNS: Browser stopped");
    }
}
