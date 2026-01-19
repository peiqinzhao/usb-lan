//! USB-LAN Client Library
//!
//! This library provides the core functionality for connecting to USB-LAN servers
//! and processing HID events.

pub mod client;
pub mod input;

// Re-export commonly used types for convenience
pub use client::{
    connect_hid, connect_hid_multi, connect_hid_with_options, list_devices, ConnectionOptions,
    DeviceSelector, HidDeviceType,
};
pub use input::{InputDeviceType, InputInjector};
