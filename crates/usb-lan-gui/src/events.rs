//! Event emission to frontend

use tauri::{AppHandle, Emitter};
use tracing::debug;

use crate::state::ConnectionStatus;
use usb_lan_core::DeviceInfo;

/// Event names
pub mod event {
    pub const CONNECTION_STATUS: &str = "connection-status";
    pub const DEVICES_UPDATED: &str = "devices-updated";
    pub const ERROR: &str = "error";
}

/// Emit connection status change to frontend
pub fn emit_status(app: &AppHandle, status: &ConnectionStatus) {
    debug!("Emitting connection status: {:?}", status);
    let _ = app.emit(event::CONNECTION_STATUS, status);
}

/// Emit device list update to frontend
pub fn emit_devices(app: &AppHandle, devices: &[DeviceInfo]) {
    debug!("Emitting devices update: {} devices", devices.len());

    // Convert to serializable format
    let device_infos: Vec<DeviceInfoJson> = devices.iter().map(DeviceInfoJson::from).collect();
    let _ = app.emit(event::DEVICES_UPDATED, device_infos);
}

/// Emit error to frontend
pub fn emit_error(app: &AppHandle, message: &str) {
    debug!("Emitting error: {}", message);
    let _ = app.emit(event::ERROR, message);
}

/// Serializable device info for frontend
#[derive(serde::Serialize, Clone)]
pub struct DeviceInfoJson {
    pub vendor_id: u16,
    pub product_id: u16,
    pub bus: u8,
    pub address: u8,
    pub name: String,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub serial: Option<String>,
    pub is_hid: bool,
    pub id: String,
}

impl From<&DeviceInfo> for DeviceInfoJson {
    fn from(d: &DeviceInfo) -> Self {
        Self {
            vendor_id: d.vendor_id,
            product_id: d.product_id,
            bus: d.bus,
            address: d.address,
            name: d.name.clone(),
            manufacturer: d.manufacturer.clone(),
            product: d.product.clone(),
            serial: d.serial.clone(),
            is_hid: d.is_hid(),
            id: d.id(),
        }
    }
}
