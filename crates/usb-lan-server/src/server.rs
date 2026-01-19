//! TCP server for USB-LAN protocol

use anyhow::{Context, Result};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tracing::{error, info, warn};
use usb_lan_core::protocol::{Message, Request, Response};
use usb_lan_core::HidReport;

use crate::usb::{self, HidReader};

/// Run the TCP server
pub async fn run_server(addr: &str) -> Result<()> {
    let listener = TcpListener::bind(addr)
        .await
        .context("Failed to bind to address")?;

    info!("Server listening on {}", addr);

    loop {
        match listener.accept().await {
            Ok((stream, peer_addr)) => {
                info!("New connection from {}", peer_addr);
                tokio::spawn(async move {
                    if let Err(e) = handle_client(stream).await {
                        error!("Client error: {}", e);
                    }
                    info!("Client {} disconnected", peer_addr);
                });
            }
            Err(e) => {
                error!("Accept error: {}", e);
            }
        }
    }
}

/// Handle a single client connection
async fn handle_client(mut stream: TcpStream) -> Result<()> {
    let mut hid_task: Option<tokio::task::JoinHandle<()>> = None;

    loop {
        // Read message length
        let mut len_buf = [0u8; 4];
        match stream.read_exact(&mut len_buf).await {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                // Client closed connection
                break;
            }
            Err(e) => return Err(e.into()),
        }

        let len = u32::from_be_bytes(len_buf) as usize;
        if len > 1024 * 1024 {
            warn!("Message too large: {} bytes", len);
            continue;
        }

        // Read message payload
        let mut data = vec![0u8; len];
        stream.read_exact(&mut data).await?;

        // Decode and handle message
        let message = match Message::decode(&data) {
            Ok(msg) => msg,
            Err(e) => {
                warn!("Failed to decode message: {}", e);
                let response = Message::Response(Response::Error(format!("Decode error: {}", e)));
                send_message(&mut stream, &response).await?;
                continue;
            }
        };

        match message {
            Message::Request(Request::ListDevices) => {
                info!("Client requested device list");
                let devices = usb::list_devices()?;
                let response = Message::Response(Response::DeviceList(devices));
                send_message(&mut stream, &response).await?;
            }

            Message::Request(Request::ConnectHid { bus, address }) => {
                info!("Client requesting HID connection to {}:{}", bus, address);

                // Cancel existing HID task if any
                if let Some(task) = hid_task.take() {
                    task.abort();
                }

                // Find and validate device
                match usb::find_device(bus, address) {
                    Ok(device_info) => {
                        if !usb::is_hid_device(&device_info) {
                            let response = Message::Response(Response::Error(
                                "Device is not a HID device".to_string(),
                            ));
                            send_message(&mut stream, &response).await?;
                            continue;
                        }

                        // Create channel for HID reports
                        let (tx, mut rx) = mpsc::channel::<HidReport>(100);

                        // Generate device ID
                        let device_id = 1u8;

                        // Send connected response
                        let response = Message::Response(Response::Connected { device_id });
                        send_message(&mut stream, &response).await?;

                        // Clone stream for the HID streaming task
                        let stream_clone = stream.into_std()?;
                        stream_clone.set_nonblocking(true)?;
                        let mut stream_async = TcpStream::from_std(stream_clone)?;

                        // Start HID reader in background
                        let reader = HidReader::new(device_id);
                        let hid_handle = tokio::spawn(async move {
                            if let Err(e) = reader.read_reports(device_info, tx).await {
                                error!("HID reader error: {}", e);
                            }
                        });

                        // Stream HID reports to client
                        loop {
                            tokio::select! {
                                // Receive HID report
                                report = rx.recv() => {
                                    match report {
                                        Some(report) => {
                                            let msg = Message::HidReport(report);
                                            if let Err(e) = send_message(&mut stream_async, &msg).await {
                                                error!("Failed to send HID report: {}", e);
                                                break;
                                            }
                                        }
                                        None => {
                                            info!("HID reader closed (device disconnected)");
                                            // Notify client that device disconnected
                                            let disconnect_msg = Message::Response(Response::DeviceDisconnected {
                                                bus,
                                                address,
                                            });
                                            let _ = send_message(&mut stream_async, &disconnect_msg).await;
                                            break;
                                        }
                                    }
                                }

                                // Check for client messages (disconnect)
                                result = read_message_nonblocking(&mut stream_async) => {
                                    match result {
                                        Ok(Some(Message::Request(Request::Disconnect))) => {
                                            info!("Client requested disconnect");
                                            break;
                                        }
                                        Ok(Some(_)) => {
                                            // Ignore other messages during HID mode
                                        }
                                        Ok(None) => {
                                            // No data available, continue
                                        }
                                        Err(_) => {
                                            // Client disconnected
                                            break;
                                        }
                                    }
                                }
                            }
                        }

                        hid_handle.abort();
                        stream = stream_async;
                    }
                    Err(e) => {
                        let response =
                            Message::Response(Response::Error(format!("Device not found: {}", e)));
                        send_message(&mut stream, &response).await?;
                    }
                }
            }

            Message::Request(Request::Disconnect) => {
                info!("Client requested disconnect");
                if let Some(task) = hid_task.take() {
                    task.abort();
                }
            }

            _ => {
                warn!("Unexpected message type");
            }
        }
    }

    // Clean up HID task
    if let Some(task) = hid_task.take() {
        task.abort();
    }

    Ok(())
}

/// Send a message to the client
async fn send_message(stream: &mut TcpStream, message: &Message) -> Result<()> {
    let encoded = message.encode();
    stream.write_all(&encoded).await?;
    stream.flush().await?;
    Ok(())
}

/// Try to read a message without blocking
async fn read_message_nonblocking(stream: &mut TcpStream) -> Result<Option<Message>> {
    let mut len_buf = [0u8; 4];

    // Use a short timeout to check for data
    match tokio::time::timeout(std::time::Duration::from_millis(10), stream.read_exact(&mut len_buf)).await {
        Ok(Ok(_)) => {
            let len = u32::from_be_bytes(len_buf) as usize;
            let mut data = vec![0u8; len];
            stream.read_exact(&mut data).await?;
            let message = Message::decode(&data)?;
            Ok(Some(message))
        }
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
        Ok(Err(e)) => Err(e.into()),
        Err(_) => Ok(None), // Timeout, no data
    }
}
