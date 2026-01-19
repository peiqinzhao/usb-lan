//! USB device hotplug detection
//!
//! This module monitors for USB device connection and disconnection events.

use anyhow::Result;
use tokio::sync::mpsc;
use tracing::{info, warn};
use usb_lan_core::device::DeviceInfo;
use std::collections::HashMap;
use std::time::Duration;

/// Hotplug event types
#[derive(Debug, Clone)]
pub enum HotplugEvent {
    /// Device was connected
    Connected(DeviceInfo),
    /// Device was disconnected (bus, address)
    Disconnected { bus: u8, address: u8 },
}

/// Hotplug monitor that watches for USB device changes
pub struct HotplugMonitor {
    /// Channel to send events
    tx: mpsc::Sender<HotplugEvent>,
    /// Polling interval
    poll_interval: Duration,
}

impl HotplugMonitor {
    /// Create a new hotplug monitor
    pub fn new(tx: mpsc::Sender<HotplugEvent>) -> Self {
        Self {
            tx,
            poll_interval: Duration::from_millis(500),
        }
    }

    /// Set the polling interval
    pub fn with_poll_interval(mut self, interval: Duration) -> Self {
        self.poll_interval = interval;
        self
    }

    /// Start monitoring for device changes
    /// This runs in a loop and should be spawned as a task
    pub async fn run(&self) -> Result<()> {
        info!("Starting USB hotplug monitor (polling every {:?})", self.poll_interval);

        let mut known_devices: HashMap<(u8, u8), DeviceInfo> = HashMap::new();

        // Initial scan
        if let Ok(devices) = crate::usb::list_devices() {
            for device in devices {
                known_devices.insert((device.bus, device.address), device);
            }
        }

        loop {
            tokio::time::sleep(self.poll_interval).await;

            // Scan for current devices
            let current_devices = match crate::usb::list_devices() {
                Ok(devices) => devices,
                Err(e) => {
                    warn!("Failed to list USB devices: {}", e);
                    continue;
                }
            };

            // Build a map of current devices
            let current_map: HashMap<(u8, u8), DeviceInfo> = current_devices
                .into_iter()
                .map(|d| ((d.bus, d.address), d))
                .collect();

            // Find disconnected devices
            let disconnected: Vec<(u8, u8)> = known_devices
                .keys()
                .filter(|key| !current_map.contains_key(*key))
                .copied()
                .collect();

            for (bus, address) in disconnected {
                if let Some(device) = known_devices.remove(&(bus, address)) {
                    info!("Device disconnected: {}:{} - {}", bus, address, device.name);
                    let _ = self.tx.send(HotplugEvent::Disconnected { bus, address }).await;
                }
            }

            // Find newly connected devices
            for (key, device) in &current_map {
                if !known_devices.contains_key(key) {
                    info!("Device connected: {}:{} - {}", device.bus, device.address, device.name);
                    let _ = self.tx.send(HotplugEvent::Connected(device.clone())).await;
                    known_devices.insert(*key, device.clone());
                }
            }
        }
    }
}

/// Create a hotplug event channel and monitor
pub fn create_hotplug_channel() -> (mpsc::Receiver<HotplugEvent>, HotplugMonitor) {
    let (tx, rx) = mpsc::channel(32);
    let monitor = HotplugMonitor::new(tx);
    (rx, monitor)
}
