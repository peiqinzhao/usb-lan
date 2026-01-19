//! TCP client for USB-LAN protocol

use anyhow::{Context, Result};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};
use usb_lan_core::config::ClientConfig;
use usb_lan_core::protocol::{Message, Request, Response};
use usb_lan_core::DeviceInfo;

use crate::input::InputInjector;

/// How to select a device - either by bus:address or vendor:product
#[derive(Debug, Clone)]
pub enum DeviceSelector {
    /// Select by USB bus and address (changes on hotplug)
    BusAddress { bus: u8, address: u8 },
    /// Select by vendor and product ID (survives hotplug)
    VendorProduct { vendor: u16, product: u16 },
}

impl DeviceSelector {
    /// Get a human-readable description
    pub fn description(&self) -> String {
        match self {
            DeviceSelector::BusAddress { bus, address } => format!("{}:{}", bus, address),
            DeviceSelector::VendorProduct { vendor, product } => {
                format!("{:04x}:{:04x}", vendor, product)
            }
        }
    }
}

/// Connection options for the client
#[derive(Debug, Clone)]
pub struct ConnectionOptions {
    /// Server address (host:port)
    pub addr: String,
    /// Device selector
    pub device_selector: DeviceSelector,
    /// Auto-reconnect on disconnect
    pub auto_reconnect: bool,
    /// Reconnect delay in milliseconds
    pub reconnect_delay_ms: u64,
    /// Maximum reconnect attempts (0 = infinite)
    pub max_reconnect_attempts: u32,
    /// Mouse sensitivity
    pub sensitivity: f64,
    /// Invert Y axis
    pub invert_y: bool,
}

impl ConnectionOptions {
    /// Create from config and CLI args
    pub fn new(addr: String, bus: u8, address: u8, config: &ClientConfig) -> Self {
        Self {
            addr,
            device_selector: DeviceSelector::BusAddress { bus, address },
            auto_reconnect: config.auto_reconnect,
            reconnect_delay_ms: config.reconnect_delay_ms,
            max_reconnect_attempts: config.max_reconnect_attempts,
            sensitivity: config.mouse_sensitivity,
            invert_y: config.invert_mouse_y,
        }
    }
}

/// Connect to server and list devices
pub async fn list_devices(addr: &str) -> Result<Vec<DeviceInfo>> {
    let mut stream = TcpStream::connect(addr)
        .await
        .context("Failed to connect to server")?;

    // Send list devices request
    let request = Message::Request(Request::ListDevices);
    send_message(&mut stream, &request).await?;

    // Read response
    let response = read_message(&mut stream).await?;

    match response {
        Message::Response(Response::DeviceList(devices)) => Ok(devices),
        Message::Response(Response::Error(msg)) => {
            anyhow::bail!("Server error: {}", msg)
        }
        _ => anyhow::bail!("Unexpected response from server"),
    }
}

/// Connect to a HID device and forward events (simple version without reconnection)
pub async fn connect_hid(addr: &str, bus: u8, address: u8) -> Result<()> {
    let config = ClientConfig::default();
    let options = ConnectionOptions::new(addr.to_string(), bus, address, &config);
    connect_hid_with_options(options).await
}

/// Connect to a HID device with full options including auto-reconnection
pub async fn connect_hid_with_options(options: ConnectionOptions) -> Result<()> {
    let mut attempt = 0u32;

    loop {
        attempt += 1;

        match try_connect_hid(&options).await {
            Ok(()) => {
                info!("Connection closed gracefully");
                if !options.auto_reconnect {
                    return Ok(());
                }
            }
            Err(e) => {
                if !options.auto_reconnect {
                    return Err(e);
                }

                warn!("Connection error: {}", e);

                // Check max attempts
                if options.max_reconnect_attempts > 0 && attempt >= options.max_reconnect_attempts {
                    error!("Max reconnect attempts ({}) reached", options.max_reconnect_attempts);
                    return Err(e);
                }
            }
        }

        // Wait before reconnecting
        info!(
            "Reconnecting in {}ms (attempt {})...",
            options.reconnect_delay_ms,
            attempt + 1
        );
        tokio::time::sleep(std::time::Duration::from_millis(options.reconnect_delay_ms)).await;
    }
}

/// Resolve device selector to bus:address, listing devices if needed
async fn resolve_device(addr: &str, selector: &DeviceSelector) -> Result<(u8, u8)> {
    match selector {
        DeviceSelector::BusAddress { bus, address } => Ok((*bus, *address)),
        DeviceSelector::VendorProduct { vendor, product } => {
            // List devices and find matching one
            let devices = list_devices(addr).await?;
            for device in devices {
                if device.vendor_id == *vendor && device.product_id == *product {
                    info!(
                        "Found device {:04x}:{:04x} at {}:{} ({})",
                        vendor, product, device.bus, device.address, device.name
                    );
                    return Ok((device.bus, device.address));
                }
            }
            anyhow::bail!(
                "Device {:04x}:{:04x} not found on server",
                vendor,
                product
            )
        }
    }
}

/// Single connection attempt
async fn try_connect_hid(options: &ConnectionOptions) -> Result<()> {
    // Resolve device selector to bus:address (re-resolves each attempt for hotplug support)
    let (bus, address) = resolve_device(&options.addr, &options.device_selector).await?;

    let mut stream = TcpStream::connect(&options.addr)
        .await
        .context("Failed to connect to server")?;

    // Send connect HID request
    let request = Message::Request(Request::ConnectHid { bus, address });
    send_message(&mut stream, &request).await?;

    // Read response
    let response = read_message(&mut stream).await?;

    let _device_id = match response {
        Message::Response(Response::Connected { device_id }) => {
            info!("Connected to HID device {}:{}, device_id={}", bus, address, device_id);
            device_id
        }
        Message::Response(Response::Error(msg)) => {
            anyhow::bail!("Server error: {}", msg)
        }
        _ => anyhow::bail!("Unexpected response from server"),
    };

    // Create input injector with options
    let mut injector = InputInjector::with_options(options.sensitivity, options.invert_y)?;

    info!("Starting HID event forwarding. Press Ctrl+C to stop.");

    // Set up Ctrl+C handler
    let running = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let r = running.clone();
    ctrlc_handler(move || {
        r.store(false, std::sync::atomic::Ordering::SeqCst);
    });

    // Keepalive timer
    let mut last_ping = std::time::Instant::now();
    let ping_interval = std::time::Duration::from_secs(30);

    // Receive and process HID reports
    while running.load(std::sync::atomic::Ordering::SeqCst) {
        // Check if we should send a ping
        if last_ping.elapsed() > ping_interval {
            let ping = Message::Request(Request::Ping);
            if let Err(e) = send_message(&mut stream, &ping).await {
                warn!("Failed to send ping: {}", e);
                break;
            }
            last_ping = std::time::Instant::now();
        }

        match tokio::time::timeout(
            std::time::Duration::from_millis(100),
            read_message(&mut stream),
        )
        .await
        {
            Ok(Ok(Message::HidReport(report))) => {
                debug!(
                    "HID report: device={}, data={:02x?}",
                    report.device_id, report.data
                );

                if let Err(e) = injector.process_hid_report(&report.data) {
                    error!("Failed to process HID report: {}", e);
                }
            }
            Ok(Ok(Message::Response(Response::Pong))) => {
                debug!("Received pong");
            }
            Ok(Ok(Message::Response(Response::DeviceDisconnected { bus: db, address: da }))) => {
                warn!("Device {}:{} was disconnected from server", db, da);
                if db == bus && da == address {
                    info!("Our device was disconnected");
                    break;
                }
            }
            Ok(Ok(Message::Response(Response::Error(msg)))) => {
                error!("Server error: {}", msg);
                break;
            }
            Ok(Ok(_)) => {
                // Ignore other messages
            }
            Ok(Err(e)) => {
                let err_str = e.to_string();
                if err_str.contains("UnexpectedEof") || err_str.contains("early eof") {
                    info!("Server closed connection");
                } else {
                    error!("Error reading from server: {}", e);
                }
                break;
            }
            Err(_) => {
                // Timeout, continue loop (allows checking running flag)
            }
        }
    }

    // Send disconnect request
    info!("Disconnecting...");
    let disconnect = Message::Request(Request::Disconnect);
    let _ = send_message(&mut stream, &disconnect).await;

    Ok(())
}

/// Send a message to the server
async fn send_message(stream: &mut TcpStream, message: &Message) -> Result<()> {
    let encoded = message.encode();
    stream.write_all(&encoded).await?;
    stream.flush().await?;
    Ok(())
}

/// Read a message from the server
async fn read_message(stream: &mut TcpStream) -> Result<Message> {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;

    if len > 1024 * 1024 {
        anyhow::bail!("Message too large: {} bytes", len);
    }

    let mut data = vec![0u8; len];
    stream.read_exact(&mut data).await?;

    Message::decode(&data).map_err(|e| anyhow::anyhow!("Decode error: {}", e))
}

/// Set up Ctrl+C handler
fn ctrlc_handler<F: Fn() + Send + 'static>(handler: F) {
    tokio::spawn(async move {
        tokio::signal::ctrl_c().await.ok();
        handler();
    });
}

/// HID device type for proper report routing
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HidDeviceType {
    Mouse,
    Keyboard,
    Unknown,
}

/// Determine HID device type from device info
fn classify_hid_device(name: &str, vendor: u16, product: u16) -> HidDeviceType {
    let name_lower = name.to_lowercase();

    // Check by name first
    if name_lower.contains("keyboard") {
        return HidDeviceType::Keyboard;
    }
    if name_lower.contains("mouse") {
        return HidDeviceType::Mouse;
    }

    // Known Apple keyboards
    if vendor == 0x05ac {
        // Apple Magic Keyboard variants
        if matches!(product, 0x0321 | 0x024f | 0x0256 | 0x0267 | 0x026c) {
            return HidDeviceType::Keyboard;
        }
        // Apple Magic Mouse/Trackpad
        if matches!(product, 0x030d | 0x0265 | 0x0269) {
            return HidDeviceType::Mouse;
        }
    }

    // Known Sony mice (like OPM-U06)
    if vendor == 0x054c {
        return HidDeviceType::Mouse;
    }

    // Known Logitech
    if vendor == 0x046d {
        // Most Logitech HID devices are mice, keyboards usually have different interface
        return HidDeviceType::Mouse;
    }

    HidDeviceType::Unknown
}

/// Connect to multiple HID devices and forward events
/// This is used for --auto mode to connect keyboard + mouse together
/// Includes dynamic discovery - periodically checks for new HID devices
pub async fn connect_hid_multi(
    addr: &str,
    selectors: Vec<DeviceSelector>,
    options: ConnectionOptions,
) -> Result<()> {
    use std::collections::{HashMap, HashSet};
    use std::sync::Mutex;

    info!("Connecting to {} initial HID device(s)...", selectors.len());

    // Create a channel to receive HID reports from all device connections
    // Tuple: (vendor_id, product_id, data) to identify which device sent the report
    let (report_tx, mut report_rx) = mpsc::channel::<(u16, u16, Vec<u8>)>(256);

    // Channel for devices to signal when they disconnect (so we can reconnect them)
    let (disconnect_tx, mut disconnect_rx) = mpsc::channel::<(u16, u16)>(32);

    // Create input injector (must be in main task, not Send)
    let mut injector = InputInjector::with_options(options.sensitivity, options.invert_y)?;

    // Set up Ctrl+C handler
    let running = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let r = running.clone();
    ctrlc_handler(move || {
        r.store(false, std::sync::atomic::Ordering::SeqCst);
    });

    // Track connected devices by vendor:product to avoid duplicates (shared with tasks)
    let connected_devices = std::sync::Arc::new(Mutex::new(HashSet::<(u16, u16)>::new()));

    // Map vendor:product -> device type for proper report routing
    let mut device_types: HashMap<(u16, u16), HidDeviceType> = HashMap::new();

    // Get device info to classify initial devices
    if let Ok(devices) = list_devices(addr).await {
        for device in &devices {
            if device.is_hid() {
                let key = (device.vendor_id, device.product_id);
                let dev_type = classify_hid_device(&device.name, device.vendor_id, device.product_id);
                device_types.insert(key, dev_type);
                info!("Classified device {:04x}:{:04x} ({}) as {:?}",
                    device.vendor_id, device.product_id, device.name, dev_type);
            }
        }
    }

    let mut handles = Vec::new();

    // Connect to initial devices
    for selector in &selectors {
        if let DeviceSelector::VendorProduct { vendor, product } = selector {
            connected_devices.lock().unwrap().insert((*vendor, *product));
        }
        let addr = addr.to_string();
        let tx = report_tx.clone();
        let running = running.clone();
        let selector = selector.clone();
        let disconnect_tx = disconnect_tx.clone();

        let handle = tokio::spawn(async move {
            if let Err(e) = device_reader_task_with_disconnect(&addr, selector.clone(), tx, running, disconnect_tx).await {
                error!("Device {} error: {}", selector.description(), e);
            }
        });
        handles.push(handle);
    }

    info!("Starting multi-device HID event forwarding with dynamic discovery. Press Ctrl+C to stop.");

    // Timer for periodic device discovery
    let mut discovery_interval = tokio::time::interval(std::time::Duration::from_secs(3));
    discovery_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    // Process HID reports and check for new devices
    loop {
        if !running.load(std::sync::atomic::Ordering::SeqCst) {
            break;
        }

        tokio::select! {
            // Process HID reports
            result = report_rx.recv() => {
                match result {
                    Some((vendor, product, data)) => {
                        // Look up device type from our map
                        let device_type = device_types
                            .get(&(vendor, product))
                            .copied()
                            .unwrap_or(HidDeviceType::Unknown);

                        debug!("HID report from {:04x}:{:04x} ({:?}): {:02x?}",
                            vendor, product, device_type, data);

                        match device_type {
                            HidDeviceType::Keyboard => {
                                if let Err(e) = injector.process_keyboard_report(&data) {
                                    error!("Failed to process keyboard report: {}", e);
                                }
                            }
                            HidDeviceType::Mouse | HidDeviceType::Unknown => {
                                // Default to mouse for unknown devices
                                if let Err(e) = injector.process_mouse_report(&data) {
                                    error!("Failed to process mouse report: {}", e);
                                }
                            }
                        }
                    }
                    None => {
                        // All senders dropped - but we keep report_tx alive, so this won't happen
                        // unless we explicitly drop it
                    }
                }
            }

            // Handle device disconnections (remove from set so they can reconnect)
            result = disconnect_rx.recv() => {
                if let Some((vendor, product)) = result {
                    info!("Device {:04x}:{:04x} removed from connected set (can reconnect)", vendor, product);
                    connected_devices.lock().unwrap().remove(&(vendor, product));
                }
            }

            // Periodic device discovery
            _ = discovery_interval.tick() => {
                // Check for new HID devices
                match list_devices(addr).await {
                    Ok(devices) => {
                        for device in devices {
                            if device.is_hid() {
                                let key = (device.vendor_id, device.product_id);
                                let already_connected = connected_devices.lock().unwrap().contains(&key);
                                if !already_connected {
                                    // Classify device type
                                    let dev_type = classify_hid_device(
                                        &device.name,
                                        device.vendor_id,
                                        device.product_id,
                                    );
                                    info!("Discovered new HID device: {:04x}:{:04x} - {} ({}:{}) [{:?}]",
                                        device.vendor_id, device.product_id, device.name,
                                        device.bus, device.address, dev_type);

                                    connected_devices.lock().unwrap().insert(key);
                                    device_types.insert(key, dev_type);

                                    let selector = DeviceSelector::VendorProduct {
                                        vendor: device.vendor_id,
                                        product: device.product_id,
                                    };
                                    let addr = addr.to_string();
                                    let tx = report_tx.clone();
                                    let running = running.clone();
                                    let disconnect_tx = disconnect_tx.clone();

                                    let handle = tokio::spawn(async move {
                                        if let Err(e) = device_reader_task_with_disconnect(&addr, selector.clone(), tx, running, disconnect_tx).await {
                                            error!("Device {} error: {}", selector.description(), e);
                                        }
                                    });
                                    handles.push(handle);
                                }
                            }
                        }
                    }
                    Err(e) => {
                        warn!("Failed to list devices for discovery: {}", e);
                    }
                }
            }
        }
    }

    // Cancel all device tasks
    for handle in handles {
        handle.abort();
    }

    info!("Disconnected from all devices");
    Ok(())
}

/// Task that reads HID reports and signals disconnect
async fn device_reader_task_with_disconnect(
    addr: &str,
    selector: DeviceSelector,
    tx: mpsc::Sender<(u16, u16, Vec<u8>)>,
    running: std::sync::Arc<std::sync::atomic::AtomicBool>,
    disconnect_tx: mpsc::Sender<(u16, u16)>,
) -> Result<()> {
    let result = device_reader_task(addr, selector.clone(), tx, running).await;

    // Signal that this device disconnected so it can be reconnected later
    if let DeviceSelector::VendorProduct { vendor, product } = &selector {
        let _ = disconnect_tx.send((*vendor, *product)).await;
    }

    result
}

/// Task that reads HID reports from a single device and sends them to the channel
async fn device_reader_task(
    addr: &str,
    selector: DeviceSelector,
    tx: mpsc::Sender<(u16, u16, Vec<u8>)>,
    running: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<()> {
    // Get vendor/product for tagging reports
    let (vendor, product) = match &selector {
        DeviceSelector::VendorProduct { vendor, product } => (*vendor, *product),
        DeviceSelector::BusAddress { .. } => (0, 0), // Unknown
    };
    // Resolve device selector to bus:address
    let (bus, address) = resolve_device(addr, &selector).await?;
    info!("Device {} resolved to {}:{}", selector.description(), bus, address);

    let mut stream = TcpStream::connect(addr)
        .await
        .context("Failed to connect to server")?;

    // Send connect HID request
    let request = Message::Request(Request::ConnectHid { bus, address });
    send_message(&mut stream, &request).await?;

    // Read response
    let response = read_message(&mut stream).await?;

    let device_id = match response {
        Message::Response(Response::Connected { device_id }) => {
            info!(
                "Connected to HID device {}:{} ({}), device_id={}",
                bus, address, selector.description(), device_id
            );
            device_id
        }
        Message::Response(Response::Error(msg)) => {
            anyhow::bail!("Server error for {}: {}", selector.description(), msg)
        }
        _ => anyhow::bail!("Unexpected response from server"),
    };

    // Read HID reports and send to channel
    while running.load(std::sync::atomic::Ordering::SeqCst) {
        match tokio::time::timeout(std::time::Duration::from_millis(100), read_message(&mut stream))
            .await
        {
            Ok(Ok(Message::HidReport(report))) => {
                debug!(
                    "Device {} ({:04x}:{:04x}) report: {:02x?}",
                    device_id, vendor, product, report.data
                );
                if tx.send((vendor, product, report.data)).await.is_err() {
                    // Receiver dropped, stop
                    break;
                }
            }
            Ok(Ok(Message::Response(Response::DeviceDisconnected { bus: db, address: da }))) => {
                if db == bus && da == address {
                    warn!("Device {} disconnected", selector.description());
                    break;
                }
            }
            Ok(Ok(Message::Response(Response::Error(msg)))) => {
                error!("Server error for {}: {}", selector.description(), msg);
                break;
            }
            Ok(Ok(_)) => {
                // Ignore other messages
            }
            Ok(Err(e)) => {
                let err_str = e.to_string();
                if err_str.contains("UnexpectedEof") || err_str.contains("early eof") {
                    info!("Server closed connection for {}", selector.description());
                } else {
                    error!("Error reading from server for {}: {}", selector.description(), e);
                }
                break;
            }
            Err(_) => {
                // Timeout, continue loop
            }
        }
    }

    // Send disconnect
    let disconnect = Message::Request(Request::Disconnect);
    let _ = send_message(&mut stream, &disconnect).await;

    Ok(())
}
