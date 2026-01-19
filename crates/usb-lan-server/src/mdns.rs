//! mDNS service advertising for USB-LAN server discovery

use anyhow::Result;
use mdns_sd::{ServiceDaemon, ServiceInfo};
use tracing::{error, info};

/// Service type for USB-LAN discovery
pub const SERVICE_TYPE: &str = "_usb-lan._tcp.local.";

/// mDNS advertiser for the USB-LAN server
pub struct MdnsAdvertiser {
    daemon: ServiceDaemon,
    service_fullname: String,
}

impl MdnsAdvertiser {
    /// Start advertising the USB-LAN service
    pub fn new(port: u16) -> Result<Self> {
        let daemon = ServiceDaemon::new()?;

        // Get hostname
        let hostname = hostname::get()
            .map(|h| h.to_string_lossy().to_string())
            .unwrap_or_else(|_| "usb-lan-server".to_string());

        // Get local IP addresses
        let ips: Vec<std::net::IpAddr> = if_addrs::get_if_addrs()
            .map(|addrs| {
                addrs
                    .into_iter()
                    .filter_map(|iface| {
                        let ip = iface.ip();
                        // Skip loopback
                        if !ip.is_loopback() {
                            return Some(ip);
                        }
                        None
                    })
                    .collect()
            })
            .unwrap_or_default();

        info!("mDNS: Local IPs for advertising: {:?}", ips);

        // Create service info
        let instance_name = format!("USB-LAN on {}", hostname);
        let service_info = ServiceInfo::new(
            SERVICE_TYPE,
            &instance_name,
            &format!("{}.local.", hostname),
            ips.as_slice(),  // Explicitly set IPs
            port,
            None, // No TXT properties for now
        )?;

        let service_fullname = service_info.get_fullname().to_string();

        // Register the service
        daemon.register(service_info)?;

        info!(
            "mDNS: Advertising '{}' on port {}",
            instance_name, port
        );

        Ok(Self {
            daemon,
            service_fullname,
        })
    }

    /// Shutdown the advertiser
    pub fn shutdown(self) {
        if let Err(e) = self.daemon.unregister(&self.service_fullname) {
            error!("Failed to unregister mDNS service: {}", e);
        }
        if let Err(e) = self.daemon.shutdown() {
            error!("Failed to shutdown mDNS daemon: {}", e);
        }
        info!("mDNS: Service unregistered");
    }
}

impl Drop for MdnsAdvertiser {
    fn drop(&mut self) {
        // Note: We can't call shutdown() here because it consumes self
        // The daemon will be cleaned up when dropped
    }
}
