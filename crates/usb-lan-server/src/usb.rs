//! USB device enumeration and HID reading

use anyhow::{Context, Result};
use nusb::transfer::{Direction, EndpointType, RequestBuffer};
use std::fs;
use std::time::Instant;
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};
use usb_lan_core::device::{DeviceClass, DeviceInfo};
use usb_lan_core::HidReport;

/// List all USB devices on the system
pub fn list_devices() -> Result<Vec<DeviceInfo>> {
    let mut devices = Vec::new();

    for device_info in nusb::list_devices()? {
        let vendor_id = device_info.vendor_id();
        let product_id = device_info.product_id();
        let bus = device_info.bus_number();
        let address = device_info.device_address();
        let class = device_info.class();

        // Get string descriptors directly from DeviceInfo
        let manufacturer = device_info.manufacturer_string().map(|s| s.to_string());
        let product = device_info.product_string().map(|s| s.to_string());
        let serial = device_info.serial_number().map(|s| s.to_string());

        // Determine device name
        let name = product
            .clone()
            .or_else(|| manufacturer.clone())
            .unwrap_or_else(|| format!("USB Device {:04x}:{:04x}", vendor_id, product_id));

        // Check if device or any interface is HID
        let device_class = determine_device_class(&device_info, class);

        devices.push(DeviceInfo {
            vendor_id,
            product_id,
            bus,
            address,
            device_class,
            name,
            manufacturer,
            product,
            serial,
        });
    }

    Ok(devices)
}

/// Determine the effective device class, checking interfaces if needed
fn determine_device_class(device_info: &nusb::DeviceInfo, class: u8) -> DeviceClass {
    // If device class is specified at device level, use it
    if class != 0 {
        return DeviceClass::from(class);
    }

    // Otherwise, check interface classes
    // Try to open device and check configurations
    if let Ok(device) = device_info.open() {
        if let Some(config) = device.configurations().next() {
            for interface in config.interfaces() {
                for alt in interface.alt_settings() {
                    let iface_class = alt.class();
                    if iface_class == 0x03 {
                        return DeviceClass::Hid;
                    }
                }
            }
            // Return first interface class if no HID found
            if let Some(interface) = config.interfaces().next() {
                if let Some(alt) = interface.alt_settings().next() {
                    return DeviceClass::from(alt.class());
                }
            }
        }
    }

    DeviceClass::Unknown
}

/// Find a device by bus and address
pub fn find_device(bus: u8, address: u8) -> Result<nusb::DeviceInfo> {
    for device_info in nusb::list_devices()? {
        if device_info.bus_number() == bus && device_info.device_address() == address {
            return Ok(device_info);
        }
    }
    anyhow::bail!("Device not found at {}:{}", bus, address)
}

/// Try to unbind the usbhid driver from a device's HID interfaces
/// This is needed on Linux because the kernel usbhid driver claims HID devices
pub fn unbind_usbhid_driver(device_info: &nusb::DeviceInfo) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        // Find the sysfs path for this device
        // Format: /sys/bus/usb/devices/<busnum>-<port>...
        let sysfs_base = "/sys/bus/usb/devices";

        // Read the directory to find matching device
        if let Ok(entries) = fs::read_dir(sysfs_base) {
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();

                // Skip non-device entries
                if name.starts_with("usb") || name.contains(':') {
                    continue;
                }

                // Check if this is our device by reading busnum and devnum
                let busnum_path = path.join("busnum");
                let devnum_path = path.join("devnum");

                if let (Ok(busnum_str), Ok(devnum_str)) = (
                    fs::read_to_string(&busnum_path),
                    fs::read_to_string(&devnum_path),
                ) {
                    let busnum: u8 = busnum_str.trim().parse().unwrap_or(0);
                    let devnum: u8 = devnum_str.trim().parse().unwrap_or(0);

                    if busnum == device_info.bus_number() && devnum == device_info.device_address() {
                        // Found our device, now unbind all HID interfaces
                        info!("Found device at sysfs path: {}", name);

                        // Look for interface directories (e.g., 1-1.2:1.0)
                        if let Ok(dev_entries) = fs::read_dir(&path) {
                            for dev_entry in dev_entries.flatten() {
                                let iface_name = dev_entry.file_name().to_string_lossy().to_string();
                                if iface_name.contains(':') {
                                    // This is an interface, check if it's bound to usbhid
                                    let driver_link = dev_entry.path().join("driver");
                                    if let Ok(driver_path) = fs::read_link(&driver_link) {
                                        if driver_path.to_string_lossy().contains("usbhid") {
                                            // Unbind this interface
                                            let unbind_path = "/sys/bus/usb/drivers/usbhid/unbind";
                                            info!("Unbinding usbhid from interface: {}", iface_name);
                                            if let Err(e) = fs::write(unbind_path, &iface_name) {
                                                warn!("Failed to unbind usbhid from {}: {}", iface_name, e);
                                            } else {
                                                info!("Successfully unbound usbhid from {}", iface_name);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        break;
                    }
                }
            }
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = device_info; // Suppress unused warning
    }

    Ok(())
}

/// HID reader that streams HID reports from a device
pub struct HidReader {
    device_id: u8,
    start_time: Instant,
}

impl HidReader {
    pub fn new(device_id: u8) -> Self {
        Self {
            device_id,
            start_time: Instant::now(),
        }
    }

    /// Start reading HID reports and send them to the channel
    pub async fn read_reports(
        &self,
        device_info: nusb::DeviceInfo,
        tx: mpsc::Sender<HidReport>,
    ) -> Result<()> {
        // Try to unbind usbhid driver first (needed for hotplug on Linux)
        if let Err(e) = unbind_usbhid_driver(&device_info) {
            warn!("Failed to unbind usbhid driver: {}", e);
        }

        let device = device_info
            .open()
            .context("Failed to open USB device")?;

        // Find HID interface and interrupt IN endpoint
        let (interface_num, endpoint_addr) = self.find_hid_endpoint(&device)?;

        info!(
            "Found HID endpoint: interface {}, endpoint 0x{:02x}",
            interface_num, endpoint_addr
        );

        // Claim interface
        let interface = device
            .claim_interface(interface_num)
            .context("Failed to claim HID interface")?;

        // Create interrupt IN queue
        let mut queue = interface.interrupt_in_queue(endpoint_addr);

        // Pre-submit some buffers for reading
        const NUM_BUFFERS: usize = 4;
        const BUFFER_SIZE: usize = 64; // Standard HID report max size

        for _ in 0..NUM_BUFFERS {
            queue.submit(RequestBuffer::new(BUFFER_SIZE));
        }

        info!("Starting HID report reading loop");
        debug!("Submitted {} buffers of size {} bytes", NUM_BUFFERS, BUFFER_SIZE);

        let mut report_count = 0u64;
        loop {
            debug!("Waiting for HID transfer completion...");
            // Wait for a transfer to complete
            let completion = queue.next_complete().await;
            debug!("Transfer completed, status: {:?}, data len: {}", completion.status, completion.data.len());

            match completion.status {
                Ok(()) => {
                    let data = completion.data;
                    if !data.is_empty() {
                        let elapsed = self.start_time.elapsed();
                        let report = HidReport {
                            device_id: self.device_id,
                            timestamp_us: elapsed.as_micros() as u64,
                            data: data.to_vec(),
                        };

                        report_count += 1;
                        debug!("HID report #{}: {:02x?}", report_count, report.data);

                        if tx.send(report).await.is_err() {
                            info!("Client disconnected, stopping HID reader");
                            break;
                        }
                    }

                    // Resubmit buffer
                    queue.submit(RequestBuffer::new(BUFFER_SIZE));
                }
                Err(e) => {
                    error!("HID transfer error: {:?}", e);
                    // Check if this is a fatal error (device disconnected)
                    let err_str = format!("{:?}", e);
                    if err_str.contains("Disconnected") || err_str.contains("NoDevice") {
                        info!("Device disconnected, stopping HID reader");
                        break;
                    }
                    // For other errors, resubmit buffer and continue
                    queue.submit(RequestBuffer::new(BUFFER_SIZE));
                }
            }
        }

        Ok(())
    }

    /// Find HID interface and interrupt IN endpoint
    /// For keyboards: prefer extended interface (interface 0) over boot interface for full key support
    /// For mice: prefer boot mouse interface
    fn find_hid_endpoint(&self, device: &nusb::Device) -> Result<(u8, u8)> {
        let mut extended_keyboard: Option<(u8, u8)> = None; // subclass=0, has full key support
        let mut boot_keyboard: Option<(u8, u8)> = None;     // subclass=1, protocol=1
        let mut boot_mouse: Option<(u8, u8)> = None;        // subclass=1, protocol=2
        let mut any_hid: Option<(u8, u8)> = None;

        for config in device.configurations() {
            for interface in config.interfaces() {
                for alt in interface.alt_settings() {
                    // Check if this is a HID interface (class 0x03)
                    if alt.class() != 0x03 {
                        continue;
                    }

                    let subclass = alt.subclass();
                    let protocol = alt.protocol();

                    // Find interrupt IN endpoint
                    for endpoint in alt.endpoints() {
                        if endpoint.transfer_type() == EndpointType::Interrupt
                            && endpoint.direction() == Direction::In
                        {
                            let iface_num = interface.interface_number();
                            let ep_addr = endpoint.address();

                            info!(
                                "Found HID interface {}: subclass={}, protocol={}, endpoint=0x{:02x}",
                                iface_num, subclass, protocol, ep_addr
                            );

                            // Extended keyboard interface (subclass 0, protocol 0)
                            // This is interface 0 on Apple keyboards and has ALL keys including Ctrl
                            if subclass == 0 && protocol == 0 && extended_keyboard.is_none() {
                                extended_keyboard = Some((iface_num, ep_addr));
                            }
                            // Boot interface (subclass 1) with keyboard protocol (1)
                            else if subclass == 1 && protocol == 1 && boot_keyboard.is_none() {
                                boot_keyboard = Some((iface_num, ep_addr));
                            }
                            // Boot interface (subclass 1) with mouse protocol (2)
                            else if subclass == 1 && protocol == 2 && boot_mouse.is_none() {
                                boot_mouse = Some((iface_num, ep_addr));
                            }
                            // Any HID interface as fallback
                            else if any_hid.is_none() {
                                any_hid = Some((iface_num, ep_addr));
                            }
                        }
                    }
                }
            }
        }

        // For mice: prefer boot mouse interface
        if let Some((iface, ep)) = boot_mouse {
            info!("Using boot mouse interface {}, endpoint 0x{:02x}", iface, ep);
            return Ok((iface, ep));
        }

        // For keyboards: use boot keyboard interface
        // Note: Extended interface (interface 0) on Apple keyboards requires vendor-specific init
        if let Some((iface, ep)) = boot_keyboard {
            info!("Using boot keyboard interface {}, endpoint 0x{:02x}", iface, ep);
            return Ok((iface, ep));
        }

        // Fallback to extended keyboard only if no boot interface available
        if let Some((iface, ep)) = extended_keyboard {
            info!("Using extended keyboard interface {}, endpoint 0x{:02x}", iface, ep);
            return Ok((iface, ep));
        }

        if let Some((iface, ep)) = any_hid {
            info!("Using generic HID interface {}, endpoint 0x{:02x}", iface, ep);
            return Ok((iface, ep));
        }

        anyhow::bail!("No HID interrupt IN endpoint found")
    }
}

/// Check if a device is a HID device
pub fn is_hid_device(device_info: &nusb::DeviceInfo) -> bool {
    // Check device class
    if device_info.class() == 0x03 {
        return true;
    }

    // Check interface classes
    if let Ok(device) = device_info.open() {
        for config in device.configurations() {
            for interface in config.interfaces() {
                for alt in interface.alt_settings() {
                    if alt.class() == 0x03 {
                        return true;
                    }
                }
            }
        }
    }

    false
}
