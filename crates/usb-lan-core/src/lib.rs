//! usb-lan-core: Shared types and protocol definitions for USB-LAN
//!
//! This crate contains the common types used by both the server (Raspberry Pi)
//! and client (macOS) components of the USB-LAN system.

pub mod config;
pub mod device;
pub mod hid;
pub mod protocol;
pub mod video;

pub use config::Config;
pub use device::DeviceInfo;
pub use hid::{HidDeviceType, KeyboardModifiers, KeyboardReport, MouseReport};
pub use protocol::{HidReport, Message, Request, Response};
pub use video::{VideoDeviceInfo, VideoFormat, VideoFrame, VideoMessage, VideoStreamConfig};
