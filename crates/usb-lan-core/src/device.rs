//! USB device information types

use serde::{Deserialize, Serialize};

/// USB device class codes
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum DeviceClass {
    /// Device class is specified at interface level
    PerInterface = 0x00,
    /// Audio device
    Audio = 0x01,
    /// Communications device (CDC)
    Cdc = 0x02,
    /// Human Interface Device (mouse, keyboard, etc.)
    Hid = 0x03,
    /// Physical device
    Physical = 0x05,
    /// Image device (camera, scanner)
    Image = 0x06,
    /// Printer
    Printer = 0x07,
    /// Mass storage device
    MassStorage = 0x08,
    /// USB hub
    Hub = 0x09,
    /// CDC data
    CdcData = 0x0A,
    /// Smart card
    SmartCard = 0x0B,
    /// Content security
    ContentSecurity = 0x0D,
    /// Video device
    Video = 0x0E,
    /// Personal healthcare device
    PersonalHealthcare = 0x0F,
    /// Audio/Video device
    AudioVideo = 0x10,
    /// Billboard device
    Billboard = 0x11,
    /// USB Type-C bridge
    TypeCBridge = 0x12,
    /// Diagnostic device
    Diagnostic = 0xDC,
    /// Wireless controller
    Wireless = 0xE0,
    /// Miscellaneous
    Miscellaneous = 0xEF,
    /// Application specific
    ApplicationSpecific = 0xFE,
    /// Vendor specific
    VendorSpecific = 0xFF,
    /// Unknown class
    Unknown = 0xFD,
}

impl From<u8> for DeviceClass {
    fn from(value: u8) -> Self {
        match value {
            0x00 => DeviceClass::PerInterface,
            0x01 => DeviceClass::Audio,
            0x02 => DeviceClass::Cdc,
            0x03 => DeviceClass::Hid,
            0x05 => DeviceClass::Physical,
            0x06 => DeviceClass::Image,
            0x07 => DeviceClass::Printer,
            0x08 => DeviceClass::MassStorage,
            0x09 => DeviceClass::Hub,
            0x0A => DeviceClass::CdcData,
            0x0B => DeviceClass::SmartCard,
            0x0D => DeviceClass::ContentSecurity,
            0x0E => DeviceClass::Video,
            0x0F => DeviceClass::PersonalHealthcare,
            0x10 => DeviceClass::AudioVideo,
            0x11 => DeviceClass::Billboard,
            0x12 => DeviceClass::TypeCBridge,
            0xDC => DeviceClass::Diagnostic,
            0xE0 => DeviceClass::Wireless,
            0xEF => DeviceClass::Miscellaneous,
            0xFE => DeviceClass::ApplicationSpecific,
            0xFF => DeviceClass::VendorSpecific,
            _ => DeviceClass::Unknown,
        }
    }
}

impl DeviceClass {
    /// Returns true if this is a HID device class
    pub fn is_hid(&self) -> bool {
        matches!(self, DeviceClass::Hid)
    }

    /// Human-readable name for the device class
    pub fn name(&self) -> &'static str {
        match self {
            DeviceClass::PerInterface => "Per-Interface",
            DeviceClass::Audio => "Audio",
            DeviceClass::Cdc => "CDC",
            DeviceClass::Hid => "HID",
            DeviceClass::Physical => "Physical",
            DeviceClass::Image => "Image",
            DeviceClass::Printer => "Printer",
            DeviceClass::MassStorage => "Mass Storage",
            DeviceClass::Hub => "Hub",
            DeviceClass::CdcData => "CDC Data",
            DeviceClass::SmartCard => "Smart Card",
            DeviceClass::ContentSecurity => "Content Security",
            DeviceClass::Video => "Video",
            DeviceClass::PersonalHealthcare => "Personal Healthcare",
            DeviceClass::AudioVideo => "Audio/Video",
            DeviceClass::Billboard => "Billboard",
            DeviceClass::TypeCBridge => "Type-C Bridge",
            DeviceClass::Diagnostic => "Diagnostic",
            DeviceClass::Wireless => "Wireless",
            DeviceClass::Miscellaneous => "Miscellaneous",
            DeviceClass::ApplicationSpecific => "Application Specific",
            DeviceClass::VendorSpecific => "Vendor Specific",
            DeviceClass::Unknown => "Unknown",
        }
    }
}

/// Information about a USB device
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    /// USB vendor ID
    pub vendor_id: u16,
    /// USB product ID
    pub product_id: u16,
    /// Bus number
    pub bus: u8,
    /// Device address on bus
    pub address: u8,
    /// Device class
    pub device_class: DeviceClass,
    /// Human-readable device name (from USB descriptor or inferred)
    pub name: String,
    /// Manufacturer string (if available)
    pub manufacturer: Option<String>,
    /// Product string (if available)
    pub product: Option<String>,
    /// Serial number (if available)
    pub serial: Option<String>,
}

impl DeviceInfo {
    /// Creates a unique identifier string for this device (bus:address)
    pub fn id(&self) -> String {
        format!("{}:{}", self.bus, self.address)
    }

    /// Returns true if this device is a HID device
    pub fn is_hid(&self) -> bool {
        self.device_class.is_hid()
    }
}

impl std::fmt::Display for DeviceInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "[{}:{}] {:04x}:{:04x} {} - {}",
            self.bus,
            self.address,
            self.vendor_id,
            self.product_id,
            self.device_class.name(),
            self.name
        )
    }
}
