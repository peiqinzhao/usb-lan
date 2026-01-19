//! Tauri commands for frontend communication

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, State};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};

use crate::discovery::DiscoveredServer;
use crate::events::{emit_status, DeviceInfoJson};
use crate::input_worker::InputWorker;
use crate::state::{AppState, ConnectionSettings, ConnectionStatus};
use usb_lan_client::{DeviceSelector, HidDeviceType, InputDeviceType};
use usb_lan_core::protocol::{Message, Request, Response};

/// List devices on the server
#[tauri::command]
pub async fn list_devices(host: String, port: u16) -> Result<Vec<DeviceInfoJson>, String> {
    let addr = format!("{}:{}", host, port);
    debug!("Listing devices at {}", addr);

    match usb_lan_client::list_devices(&addr).await {
        Ok(devices) => {
            info!("Found {} devices", devices.len());
            Ok(devices.iter().map(DeviceInfoJson::from).collect())
        }
        Err(e) => {
            error!("Failed to list devices: {}", e);
            Err(e.to_string())
        }
    }
}

/// Test connection to server
#[tauri::command]
pub async fn test_connection(
    state: State<'_, Arc<AppState>>,
    host: String,
    port: u16,
) -> Result<bool, String> {
    let addr = format!("{}:{}", host, port);
    debug!("Testing connection to {}", addr);

    match TcpStream::connect(&addr).await {
        Ok(_) => {
            info!("Connection test successful");
            // Add to host history on successful connection
            let mut settings = state.get_settings().await;
            settings.add_to_history(&host);
            state.update_settings(settings).await;
            Ok(true)
        }
        Err(e) => {
            error!("Connection test failed: {}", e);
            Err(e.to_string())
        }
    }
}

/// Get current connection status
#[tauri::command]
pub async fn get_connection_status(state: State<'_, Arc<AppState>>) -> Result<ConnectionStatus, String> {
    Ok(state.get_status().await)
}

/// Get current settings
#[tauri::command]
pub async fn get_settings(state: State<'_, Arc<AppState>>) -> Result<ConnectionSettings, String> {
    Ok(state.get_settings().await)
}

/// Get discovered servers via mDNS
#[tauri::command]
pub async fn get_discovered_servers(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<DiscoveredServer>, String> {
    let browser = state.mdns_browser.lock().await;
    if let Some(browser) = browser.as_ref() {
        Ok(browser.get_servers())
    } else {
        Ok(Vec::new())
    }
}

/// Update settings
#[tauri::command]
pub async fn update_settings(
    state: State<'_, Arc<AppState>>,
    settings: ConnectionSettings,
) -> Result<(), String> {
    state.update_settings(settings).await;
    Ok(())
}

/// Update mouse sensitivity at runtime
#[tauri::command]
pub async fn update_mouse_settings(
    state: State<'_, Arc<AppState>>,
    sensitivity: f64,
    invert_y: bool,
) -> Result<(), String> {
    debug!("Updating mouse settings: sensitivity={}, invert_y={}", sensitivity, invert_y);

    // Update the input worker if connected
    if let Some(worker) = state.input_worker.lock().await.as_ref() {
        worker.set_sensitivity(sensitivity);
        worker.set_invert_y(invert_y);
    }

    // Also save to settings
    let mut settings = state.get_settings().await;
    settings.sensitivity = sensitivity;
    settings.invert_y = invert_y;
    state.update_settings(settings).await;

    Ok(())
}

/// Connect to a specific device
#[tauri::command]
pub async fn connect_device(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    bus: u8,
    address: u8,
) -> Result<(), String> {
    let settings = state.get_settings().await;
    let addr = format!("{}:{}", settings.host, settings.port);

    info!("Connecting to device {}:{} at {}", bus, address, addr);

    // Update status
    let device_desc = format!("{}:{}", bus, address);
    state
        .set_status(ConnectionStatus::Connecting {
            device: device_desc.clone(),
        })
        .await;
    emit_status(&app, &state.get_status().await);

    // Get device info to classify the device type
    let device_type = match get_device_type(&addr, bus, address).await {
        Ok(dt) => dt,
        Err(_) => HidDeviceType::Unknown,
    };
    info!("Device {}:{} classified as {:?}", bus, address, device_type);

    // Create input worker
    let worker = InputWorker::spawn(settings.sensitivity, settings.invert_y)
        .map_err(|e| e.to_string())?;

    // Store worker
    *state.input_worker.lock().await = Some(worker);

    // Create cancellation token
    let cancel_token = Arc::new(AtomicBool::new(false));

    // Create shutdown channel
    let (shutdown_tx, shutdown_rx) = mpsc::channel::<()>(1);
    *state.shutdown_tx.lock().await = Some(shutdown_tx);

    // Spawn connection task
    let state_clone = Arc::clone(&state.inner());
    let app_clone = app.clone();
    let cancel_clone = cancel_token.clone();

    tokio::spawn(async move {
        let result = run_connection(
            &addr,
            DeviceSelector::BusAddress { bus, address },
            device_type,
            &settings,
            state_clone.clone(),
            app_clone.clone(),
            cancel_clone,
            shutdown_rx,
        )
        .await;

        if let Err(e) = result {
            error!("Connection error: {}", e);
            state_clone
                .set_status(ConnectionStatus::Error {
                    message: e.to_string(),
                })
                .await;
            emit_status(&app_clone, &state_clone.get_status().await);
        }

        // Cleanup
        *state_clone.active_connection.lock().await = None;
        if let Some(worker) = state_clone.input_worker.lock().await.take() {
            worker.shutdown();
        }
    });

    Ok(())
}

/// Connect by vendor:product ID (survives hotplug)
#[tauri::command]
pub async fn connect_device_by_id(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    vendor_id: u16,
    product_id: u16,
) -> Result<(), String> {
    let settings = state.get_settings().await;
    let addr = format!("{}:{}", settings.host, settings.port);

    info!(
        "Connecting to device {:04x}:{:04x} at {}",
        vendor_id, product_id, addr
    );

    let device_desc = format!("{:04x}:{:04x}", vendor_id, product_id);
    state
        .set_status(ConnectionStatus::Connecting {
            device: device_desc.clone(),
        })
        .await;
    emit_status(&app, &state.get_status().await);

    // Get device info to classify the device type
    let device_type = match get_device_type_by_id(&addr, vendor_id, product_id).await {
        Ok(dt) => dt,
        Err(_) => HidDeviceType::Unknown,
    };
    info!("Device {:04x}:{:04x} classified as {:?}", vendor_id, product_id, device_type);

    // Create input worker
    let worker = InputWorker::spawn(settings.sensitivity, settings.invert_y)
        .map_err(|e| e.to_string())?;
    *state.input_worker.lock().await = Some(worker);

    let cancel_token = Arc::new(AtomicBool::new(false));
    let (shutdown_tx, shutdown_rx) = mpsc::channel::<()>(1);
    *state.shutdown_tx.lock().await = Some(shutdown_tx);

    let state_clone = Arc::clone(&state.inner());
    let app_clone = app.clone();
    let cancel_clone = cancel_token.clone();

    tokio::spawn(async move {
        let result = run_connection(
            &addr,
            DeviceSelector::VendorProduct {
                vendor: vendor_id,
                product: product_id,
            },
            device_type,
            &settings,
            state_clone.clone(),
            app_clone.clone(),
            cancel_clone,
            shutdown_rx,
        )
        .await;

        if let Err(e) = result {
            error!("Connection error: {}", e);
            state_clone
                .set_status(ConnectionStatus::Error {
                    message: e.to_string(),
                })
                .await;
            emit_status(&app_clone, &state_clone.get_status().await);
        }

        *state_clone.active_connection.lock().await = None;
        if let Some(worker) = state_clone.input_worker.lock().await.take() {
            worker.shutdown();
        }
    });

    Ok(())
}

/// Disconnect from current device
#[tauri::command]
pub async fn disconnect_device(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    info!("Disconnecting...");

    state.cancel_connection().await;

    // Release all keys
    if let Some(worker) = state.input_worker.lock().await.as_ref() {
        worker.release_all();
    }

    state.set_status(ConnectionStatus::Disconnected).await;
    emit_status(&app, &state.get_status().await);

    Ok(())
}

/// Start auto-connect mode (connect to all HID devices)
#[tauri::command]
pub async fn start_auto_connect(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let settings = state.get_settings().await;
    let addr = format!("{}:{}", settings.host, settings.port);

    info!("Starting auto-connect mode at {}", addr);

    state
        .set_status(ConnectionStatus::Connecting {
            device: "Auto-connecting...".to_string(),
        })
        .await;
    emit_status(&app, &state.get_status().await);

    // List devices first
    let devices = usb_lan_client::list_devices(&addr)
        .await
        .map_err(|e| e.to_string())?;

    let hid_devices: Vec<_> = devices.iter().filter(|d| d.is_hid()).collect();

    if hid_devices.is_empty() {
        state.set_status(ConnectionStatus::Disconnected).await;
        emit_status(&app, &state.get_status().await);
        return Err("No HID devices found".to_string());
    }

    info!("Found {} HID devices for auto-connect", hid_devices.len());

    // Create input worker
    let worker = InputWorker::spawn(settings.sensitivity, settings.invert_y)
        .map_err(|e| e.to_string())?;
    *state.input_worker.lock().await = Some(worker);

    let cancel_token = Arc::new(AtomicBool::new(false));
    let (shutdown_tx, shutdown_rx) = mpsc::channel::<()>(1);
    *state.shutdown_tx.lock().await = Some(shutdown_tx);

    // Build selectors for all HID devices
    let selectors: Vec<DeviceSelector> = hid_devices
        .iter()
        .map(|d| DeviceSelector::VendorProduct {
            vendor: d.vendor_id,
            product: d.product_id,
        })
        .collect();

    let state_clone = Arc::clone(&state.inner());
    let app_clone = app.clone();
    let cancel_clone = cancel_token.clone();

    tokio::spawn(async move {
        let result = run_multi_connection(
            &addr,
            selectors,
            &settings,
            state_clone.clone(),
            app_clone.clone(),
            cancel_clone,
            shutdown_rx,
        )
        .await;

        if let Err(e) = result {
            error!("Auto-connect error: {}", e);
            state_clone
                .set_status(ConnectionStatus::Error {
                    message: e.to_string(),
                })
                .await;
            emit_status(&app_clone, &state_clone.get_status().await);
        }

        *state_clone.active_connection.lock().await = None;
        if let Some(worker) = state_clone.input_worker.lock().await.take() {
            worker.shutdown();
        }
    });

    Ok(())
}

/// Run a single device connection
async fn run_connection(
    addr: &str,
    selector: DeviceSelector,
    device_type: HidDeviceType,
    settings: &ConnectionSettings,
    state: Arc<AppState>,
    app: AppHandle,
    cancel: Arc<AtomicBool>,
    mut shutdown_rx: mpsc::Receiver<()>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut attempt = 0u32;

    loop {
        if cancel.load(Ordering::SeqCst) {
            info!("Connection cancelled");
            state.set_status(ConnectionStatus::Disconnected).await;
            emit_status(&app, &state.get_status().await);
            return Ok(());
        }

        attempt += 1;

        match try_connect(addr, &selector, device_type, &state, &app).await {
            Ok(()) => {
                info!("Connection closed gracefully");
                if !settings.auto_reconnect {
                    state.set_status(ConnectionStatus::Disconnected).await;
                    emit_status(&app, &state.get_status().await);
                    return Ok(());
                }
            }
            Err(e) => {
                if !settings.auto_reconnect {
                    return Err(e);
                }
                warn!("Connection error: {}", e);
            }
        }

        // Check for shutdown signal
        if shutdown_rx.try_recv().is_ok() {
            state.set_status(ConnectionStatus::Disconnected).await;
            emit_status(&app, &state.get_status().await);
            return Ok(());
        }

        // Reconnecting
        state
            .set_status(ConnectionStatus::Reconnecting {
                device: selector.description(),
                attempt,
            })
            .await;
        emit_status(&app, &state.get_status().await);

        tokio::time::sleep(std::time::Duration::from_millis(settings.reconnect_delay_ms)).await;
    }
}

/// Attempt a single connection
async fn try_connect(
    addr: &str,
    selector: &DeviceSelector,
    device_type: HidDeviceType,
    state: &Arc<AppState>,
    app: &AppHandle,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Resolve selector to bus:address
    let (bus, address) = resolve_device(addr, selector).await?;

    let mut stream = TcpStream::connect(addr).await?;

    // Send connect request
    let request = Message::Request(Request::ConnectHid { bus, address });
    send_message(&mut stream, &request).await?;

    let response = read_message(&mut stream).await?;

    let _device_id = match response {
        Message::Response(Response::Connected { device_id }) => {
            info!("Connected to device {}:{}, id={}", bus, address, device_id);
            device_id
        }
        Message::Response(Response::Error(msg)) => {
            return Err(format!("Server error: {}", msg).into());
        }
        _ => return Err("Unexpected response".into()),
    };

    // Update status with device type
    let type_str = match device_type {
        HidDeviceType::Keyboard => "Keyboard",
        HidDeviceType::Mouse => "Mouse",
        HidDeviceType::Unknown => "HID",
    };
    state
        .set_status(ConnectionStatus::Connected {
            device: selector.description(),
            device_type: type_str.to_string(),
        })
        .await;
    emit_status(app, &state.get_status().await);

    // Convert HidDeviceType to InputDeviceType for the worker
    let input_type = match device_type {
        HidDeviceType::Keyboard => InputDeviceType::Keyboard,
        HidDeviceType::Mouse => InputDeviceType::Mouse,
        HidDeviceType::Unknown => InputDeviceType::Unknown,
    };

    // Receive HID reports
    loop {
        match tokio::time::timeout(
            std::time::Duration::from_millis(100),
            read_message(&mut stream),
        )
        .await
        {
            Ok(Ok(Message::HidReport(report))) => {
                if let Some(worker) = state.input_worker.lock().await.as_ref() {
                    // Use known device type instead of auto-detection
                    worker.process_report(report.data, input_type);
                }
            }
            Ok(Ok(Message::Response(Response::DeviceDisconnected {
                bus: db,
                address: da,
            }))) => {
                if db == bus && da == address {
                    warn!("Device disconnected");
                    break;
                }
            }
            Ok(Ok(Message::Response(Response::Error(msg)))) => {
                error!("Server error: {}", msg);
                break;
            }
            Ok(Ok(_)) => {}
            Ok(Err(e)) => {
                let err_str = e.to_string();
                if err_str.contains("UnexpectedEof") || err_str.contains("early eof") {
                    info!("Server closed connection");
                } else {
                    error!("Error reading: {}", e);
                }
                break;
            }
            Err(_) => {
                // Timeout, check if we should stop
                if !state.is_connected().await {
                    break;
                }
            }
        }
    }

    // Disconnect
    let disconnect = Message::Request(Request::Disconnect);
    let _ = send_message(&mut stream, &disconnect).await;

    Ok(())
}

/// Run multi-device connection (auto-connect mode)
async fn run_multi_connection(
    addr: &str,
    selectors: Vec<DeviceSelector>,
    _settings: &ConnectionSettings,
    state: Arc<AppState>,
    app: AppHandle,
    cancel: Arc<AtomicBool>,
    mut shutdown_rx: mpsc::Receiver<()>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    use std::collections::{HashMap, HashSet};

    info!("Starting multi-device connection with {} devices", selectors.len());

    // Channel for HID reports from all devices
    let (report_tx, mut report_rx) = mpsc::channel::<(u16, u16, Vec<u8>)>(256);
    let (disconnect_tx, mut disconnect_rx) = mpsc::channel::<(u16, u16)>(32);

    // Track connected devices
    let connected: Arc<tokio::sync::Mutex<HashSet<(u16, u16)>>> =
        Arc::new(tokio::sync::Mutex::new(HashSet::new()));

    // Device type map
    let mut device_types: HashMap<(u16, u16), HidDeviceType> = HashMap::new();

    // Classify devices
    if let Ok(devices) = usb_lan_client::list_devices(addr).await {
        for d in &devices {
            if d.is_hid() {
                let dev_type = classify_hid_device(&d.name, d.vendor_id, d.product_id);
                device_types.insert((d.vendor_id, d.product_id), dev_type);
            }
        }
    }

    // Spawn tasks for initial devices
    let mut handles = Vec::new();
    for selector in &selectors {
        if let DeviceSelector::VendorProduct { vendor, product } = selector {
            connected.lock().await.insert((*vendor, *product));
        }

        let handle = spawn_device_task(
            addr.to_string(),
            selector.clone(),
            report_tx.clone(),
            disconnect_tx.clone(),
            cancel.clone(),
        );
        handles.push(handle);
    }

    // Update status
    state
        .set_status(ConnectionStatus::Connected {
            device: format!("{} HID devices", selectors.len()),
            device_type: "Auto".to_string(),
        })
        .await;
    emit_status(&app, &state.get_status().await);

    // Discovery timer
    let mut discovery_interval = tokio::time::interval(std::time::Duration::from_secs(3));
    discovery_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        if cancel.load(Ordering::SeqCst) {
            break;
        }

        tokio::select! {
            // HID reports
            Some((vendor, product, data)) = report_rx.recv() => {
                let device_type = device_types
                    .get(&(vendor, product))
                    .copied()
                    .unwrap_or(HidDeviceType::Unknown);

                if let Some(worker) = state.input_worker.lock().await.as_ref() {
                    let input_type = match device_type {
                        HidDeviceType::Keyboard => InputDeviceType::Keyboard,
                        HidDeviceType::Mouse => InputDeviceType::Mouse,
                        HidDeviceType::Unknown => InputDeviceType::Unknown,
                    };
                    worker.process_report(data, input_type);
                }
            }

            // Device disconnections
            Some((vendor, product)) = disconnect_rx.recv() => {
                info!("Device {:04x}:{:04x} disconnected", vendor, product);
                connected.lock().await.remove(&(vendor, product));
            }

            // Shutdown signal
            _ = shutdown_rx.recv() => {
                info!("Shutdown signal received");
                break;
            }

            // Device discovery
            _ = discovery_interval.tick() => {
                if let Ok(devices) = usb_lan_client::list_devices(addr).await {
                    for d in devices {
                        if d.is_hid() {
                            let key = (d.vendor_id, d.product_id);
                            if !connected.lock().await.contains(&key) {
                                info!("Discovered new HID device: {:04x}:{:04x} - {}", d.vendor_id, d.product_id, d.name);

                                let dev_type = classify_hid_device(&d.name, d.vendor_id, d.product_id);
                                device_types.insert(key, dev_type);
                                connected.lock().await.insert(key);

                                let selector = DeviceSelector::VendorProduct {
                                    vendor: d.vendor_id,
                                    product: d.product_id,
                                };
                                let handle = spawn_device_task(
                                    addr.to_string(),
                                    selector,
                                    report_tx.clone(),
                                    disconnect_tx.clone(),
                                    cancel.clone(),
                                );
                                handles.push(handle);
                            }
                        }
                    }
                }
            }
        }
    }

    // Cancel all tasks
    for handle in handles {
        handle.abort();
    }

    state.set_status(ConnectionStatus::Disconnected).await;
    emit_status(&app, &state.get_status().await);

    Ok(())
}

/// Spawn a task to read from a single device
fn spawn_device_task(
    addr: String,
    selector: DeviceSelector,
    report_tx: mpsc::Sender<(u16, u16, Vec<u8>)>,
    disconnect_tx: mpsc::Sender<(u16, u16)>,
    cancel: Arc<AtomicBool>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let (vendor, product) = match &selector {
            DeviceSelector::VendorProduct { vendor, product } => (*vendor, *product),
            DeviceSelector::BusAddress { .. } => (0, 0),
        };

        if let Err(e) = device_reader_task(&addr, &selector, &report_tx, &cancel).await {
            debug!("Device {} error: {}", selector.description(), e);
        }

        // Signal disconnect
        let _ = disconnect_tx.send((vendor, product)).await;
    })
}

/// Read HID reports from a single device
async fn device_reader_task(
    addr: &str,
    selector: &DeviceSelector,
    tx: &mpsc::Sender<(u16, u16, Vec<u8>)>,
    cancel: &Arc<AtomicBool>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (vendor, product) = match selector {
        DeviceSelector::VendorProduct { vendor, product } => (*vendor, *product),
        DeviceSelector::BusAddress { .. } => (0, 0),
    };

    let (bus, address) = resolve_device(addr, selector).await?;
    let mut stream = TcpStream::connect(addr).await?;

    let request = Message::Request(Request::ConnectHid { bus, address });
    send_message(&mut stream, &request).await?;

    let response = read_message(&mut stream).await?;
    match response {
        Message::Response(Response::Connected { device_id }) => {
            info!("Device {} connected, id={}", selector.description(), device_id);
        }
        Message::Response(Response::Error(msg)) => {
            return Err(format!("Server error: {}", msg).into());
        }
        _ => return Err("Unexpected response".into()),
    }

    while !cancel.load(Ordering::SeqCst) {
        match tokio::time::timeout(
            std::time::Duration::from_millis(100),
            read_message(&mut stream),
        )
        .await
        {
            Ok(Ok(Message::HidReport(report))) => {
                if tx.send((vendor, product, report.data)).await.is_err() {
                    break;
                }
            }
            Ok(Ok(Message::Response(Response::DeviceDisconnected {
                bus: db,
                address: da,
            }))) => {
                if db == bus && da == address {
                    break;
                }
            }
            Ok(Ok(Message::Response(Response::Error(_)))) => break,
            Ok(Ok(_)) => {}
            Ok(Err(_)) => break,
            Err(_) => {} // Timeout
        }
    }

    let _ = send_message(&mut stream, &Message::Request(Request::Disconnect)).await;
    Ok(())
}

/// Resolve device selector to bus:address
async fn resolve_device(
    addr: &str,
    selector: &DeviceSelector,
) -> Result<(u8, u8), Box<dyn std::error::Error + Send + Sync>> {
    match selector {
        DeviceSelector::BusAddress { bus, address } => Ok((*bus, *address)),
        DeviceSelector::VendorProduct { vendor, product } => {
            let devices = usb_lan_client::list_devices(addr).await?;
            for d in devices {
                if d.vendor_id == *vendor && d.product_id == *product {
                    return Ok((d.bus, d.address));
                }
            }
            Err(format!("Device {:04x}:{:04x} not found", vendor, product).into())
        }
    }
}

/// Classify HID device type
fn classify_hid_device(name: &str, vendor: u16, product: u16) -> HidDeviceType {
    let name_lower = name.to_lowercase();

    if name_lower.contains("keyboard") {
        return HidDeviceType::Keyboard;
    }
    if name_lower.contains("mouse") {
        return HidDeviceType::Mouse;
    }

    // Known Apple devices
    if vendor == 0x05ac {
        if matches!(product, 0x0321 | 0x024f | 0x0256 | 0x0267 | 0x026c) {
            return HidDeviceType::Keyboard;
        }
        if matches!(product, 0x030d | 0x0265 | 0x0269) {
            return HidDeviceType::Mouse;
        }
    }

    // Known Sony mice
    if vendor == 0x054c {
        return HidDeviceType::Mouse;
    }

    // Known Logitech
    if vendor == 0x046d {
        return HidDeviceType::Mouse;
    }

    HidDeviceType::Unknown
}

/// Get device type by bus:address
async fn get_device_type(
    addr: &str,
    bus: u8,
    address: u8,
) -> Result<HidDeviceType, Box<dyn std::error::Error + Send + Sync>> {
    let devices = usb_lan_client::list_devices(addr).await?;
    for d in devices {
        if d.bus == bus && d.address == address {
            return Ok(classify_hid_device(&d.name, d.vendor_id, d.product_id));
        }
    }
    Ok(HidDeviceType::Unknown)
}

/// Get device type by vendor:product ID
async fn get_device_type_by_id(
    addr: &str,
    vendor_id: u16,
    product_id: u16,
) -> Result<HidDeviceType, Box<dyn std::error::Error + Send + Sync>> {
    let devices = usb_lan_client::list_devices(addr).await?;
    for d in devices {
        if d.vendor_id == vendor_id && d.product_id == product_id {
            return Ok(classify_hid_device(&d.name, d.vendor_id, d.product_id));
        }
    }
    // Fall back to classification without name if device not found
    Ok(classify_hid_device("", vendor_id, product_id))
}

/// Send a message to the server
async fn send_message(
    stream: &mut TcpStream,
    message: &Message,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let encoded = message.encode();
    stream.write_all(&encoded).await?;
    stream.flush().await?;
    Ok(())
}

/// Read a message from the server
async fn read_message(
    stream: &mut TcpStream,
) -> Result<Message, Box<dyn std::error::Error + Send + Sync>> {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;

    if len > 1024 * 1024 {
        return Err("Message too large".into());
    }

    let mut data = vec![0u8; len];
    stream.read_exact(&mut data).await?;

    Message::decode(&data).map_err(|e| format!("Decode error: {}", e).into())
}
