//! Wire protocol for USB-LAN communication
//!
//! All messages are length-prefixed:
//! [4 bytes: message length (big-endian)] [N bytes: message payload]

use crate::device::DeviceInfo;
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use thiserror::Error;

/// Protocol version
pub const PROTOCOL_VERSION: u8 = 1;

/// Default server port
pub const DEFAULT_PORT: u16 = 7878;

/// Protocol errors
#[derive(Error, Debug)]
pub enum ProtocolError {
    #[error("IO error: {0}")]
    Io(#[from] io::Error),

    #[error("Invalid message type: {0}")]
    InvalidMessageType(u8),

    #[error("Message too large: {0} bytes (max {1})")]
    MessageTooLarge(usize, usize),

    #[error("Invalid UTF-8 in message")]
    InvalidUtf8,

    #[error("Unexpected end of message")]
    UnexpectedEof,

    #[error("Protocol version mismatch: expected {expected}, got {got}")]
    VersionMismatch { expected: u8, got: u8 },
}

/// Message types (first byte of payload)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MessageType {
    /// List devices request
    ListDevices = 0x01,
    /// Device list response
    DeviceList = 0x02,
    /// Connect to HID device request
    ConnectHid = 0x03,
    /// HID report data
    HidReport = 0x04,
    /// Error response
    Error = 0x05,
    /// Disconnect request
    Disconnect = 0x06,
    /// Connection accepted
    Connected = 0x07,
    /// Device connected (hotplug)
    DeviceConnected = 0x08,
    /// Device disconnected (hotplug)
    DeviceDisconnected = 0x09,
    /// Subscribe to hotplug events
    SubscribeHotplug = 0x0A,
    /// Ping/keepalive
    Ping = 0x0B,
    /// Pong/keepalive response
    Pong = 0x0C,
}

impl TryFrom<u8> for MessageType {
    type Error = ProtocolError;

    fn try_from(value: u8) -> Result<Self, ProtocolError> {
        match value {
            0x01 => Ok(MessageType::ListDevices),
            0x02 => Ok(MessageType::DeviceList),
            0x03 => Ok(MessageType::ConnectHid),
            0x04 => Ok(MessageType::HidReport),
            0x05 => Ok(MessageType::Error),
            0x06 => Ok(MessageType::Disconnect),
            0x07 => Ok(MessageType::Connected),
            0x08 => Ok(MessageType::DeviceConnected),
            0x09 => Ok(MessageType::DeviceDisconnected),
            0x0A => Ok(MessageType::SubscribeHotplug),
            0x0B => Ok(MessageType::Ping),
            0x0C => Ok(MessageType::Pong),
            _ => Err(ProtocolError::InvalidMessageType(value)),
        }
    }
}

/// Request messages from client to server
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Request {
    /// List all available USB devices
    ListDevices,
    /// Connect to a HID device for streaming
    ConnectHid { bus: u8, address: u8 },
    /// Disconnect from current HID device
    Disconnect,
    /// Subscribe to device hotplug events
    SubscribeHotplug,
    /// Ping for keepalive
    Ping,
}

/// Response messages from server to client
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Response {
    /// List of available devices
    DeviceList(Vec<DeviceInfo>),
    /// HID connection established
    Connected { device_id: u8 },
    /// Error occurred
    Error(String),
    /// Device connected notification (hotplug)
    DeviceConnected(DeviceInfo),
    /// Device disconnected notification (hotplug)
    DeviceDisconnected { bus: u8, address: u8 },
    /// Pong response
    Pong,
}

/// HID report data streamed from server to client
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HidReport {
    /// Device identifier (matches device_id from Connected response)
    pub device_id: u8,
    /// Timestamp in microseconds since connection
    pub timestamp_us: u64,
    /// Raw HID report data
    pub data: Vec<u8>,
}

/// Unified message type for the protocol
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Message {
    Request(Request),
    Response(Response),
    HidReport(HidReport),
}

impl Message {
    /// Encode message to bytes for transmission
    pub fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::new();

        match self {
            Message::Request(req) => {
                match req {
                    Request::ListDevices => {
                        buf.push(MessageType::ListDevices as u8);
                    }
                    Request::ConnectHid { bus, address } => {
                        buf.push(MessageType::ConnectHid as u8);
                        buf.push(*bus);
                        buf.push(*address);
                    }
                    Request::Disconnect => {
                        buf.push(MessageType::Disconnect as u8);
                    }
                    Request::SubscribeHotplug => {
                        buf.push(MessageType::SubscribeHotplug as u8);
                    }
                    Request::Ping => {
                        buf.push(MessageType::Ping as u8);
                    }
                }
            }
            Message::Response(resp) => {
                match resp {
                    Response::DeviceList(devices) => {
                        buf.push(MessageType::DeviceList as u8);
                        // Number of devices (2 bytes, big-endian)
                        buf.extend_from_slice(&(devices.len() as u16).to_be_bytes());
                        for device in devices {
                            encode_device_info(&mut buf, device);
                        }
                    }
                    Response::Connected { device_id } => {
                        buf.push(MessageType::Connected as u8);
                        buf.push(*device_id);
                    }
                    Response::Error(msg) => {
                        buf.push(MessageType::Error as u8);
                        let msg_bytes = msg.as_bytes();
                        buf.extend_from_slice(&(msg_bytes.len() as u16).to_be_bytes());
                        buf.extend_from_slice(msg_bytes);
                    }
                    Response::DeviceConnected(device) => {
                        buf.push(MessageType::DeviceConnected as u8);
                        encode_device_info(&mut buf, device);
                    }
                    Response::DeviceDisconnected { bus, address } => {
                        buf.push(MessageType::DeviceDisconnected as u8);
                        buf.push(*bus);
                        buf.push(*address);
                    }
                    Response::Pong => {
                        buf.push(MessageType::Pong as u8);
                    }
                }
            }
            Message::HidReport(report) => {
                buf.push(MessageType::HidReport as u8);
                buf.push(report.device_id);
                buf.extend_from_slice(&report.timestamp_us.to_be_bytes());
                buf.push(report.data.len() as u8);
                buf.extend_from_slice(&report.data);
            }
        }

        // Prepend length
        let len = buf.len() as u32;
        let mut result = len.to_be_bytes().to_vec();
        result.extend(buf);
        result
    }

    /// Decode message from bytes
    pub fn decode(data: &[u8]) -> Result<Self, ProtocolError> {
        if data.is_empty() {
            return Err(ProtocolError::UnexpectedEof);
        }

        let msg_type = MessageType::try_from(data[0])?;
        let payload = &data[1..];

        match msg_type {
            MessageType::ListDevices => Ok(Message::Request(Request::ListDevices)),

            MessageType::ConnectHid => {
                if payload.len() < 2 {
                    return Err(ProtocolError::UnexpectedEof);
                }
                Ok(Message::Request(Request::ConnectHid {
                    bus: payload[0],
                    address: payload[1],
                }))
            }

            MessageType::Disconnect => Ok(Message::Request(Request::Disconnect)),

            MessageType::DeviceList => {
                if payload.len() < 2 {
                    return Err(ProtocolError::UnexpectedEof);
                }
                let count = u16::from_be_bytes([payload[0], payload[1]]) as usize;
                let mut devices = Vec::with_capacity(count);
                let mut offset = 2;

                for _ in 0..count {
                    let (device, consumed) = decode_device_info(&payload[offset..])?;
                    devices.push(device);
                    offset += consumed;
                }

                Ok(Message::Response(Response::DeviceList(devices)))
            }

            MessageType::Connected => {
                if payload.is_empty() {
                    return Err(ProtocolError::UnexpectedEof);
                }
                Ok(Message::Response(Response::Connected {
                    device_id: payload[0],
                }))
            }

            MessageType::Error => {
                if payload.len() < 2 {
                    return Err(ProtocolError::UnexpectedEof);
                }
                let len = u16::from_be_bytes([payload[0], payload[1]]) as usize;
                if payload.len() < 2 + len {
                    return Err(ProtocolError::UnexpectedEof);
                }
                let msg = std::str::from_utf8(&payload[2..2 + len])
                    .map_err(|_| ProtocolError::InvalidUtf8)?
                    .to_string();
                Ok(Message::Response(Response::Error(msg)))
            }

            MessageType::HidReport => {
                if payload.len() < 10 {
                    return Err(ProtocolError::UnexpectedEof);
                }
                let device_id = payload[0];
                let timestamp_us = u64::from_be_bytes([
                    payload[1], payload[2], payload[3], payload[4],
                    payload[5], payload[6], payload[7], payload[8],
                ]);
                let data_len = payload[9] as usize;
                if payload.len() < 10 + data_len {
                    return Err(ProtocolError::UnexpectedEof);
                }
                let data = payload[10..10 + data_len].to_vec();

                Ok(Message::HidReport(HidReport {
                    device_id,
                    timestamp_us,
                    data,
                }))
            }

            MessageType::DeviceConnected => {
                let (device, _) = decode_device_info(payload)?;
                Ok(Message::Response(Response::DeviceConnected(device)))
            }

            MessageType::DeviceDisconnected => {
                if payload.len() < 2 {
                    return Err(ProtocolError::UnexpectedEof);
                }
                Ok(Message::Response(Response::DeviceDisconnected {
                    bus: payload[0],
                    address: payload[1],
                }))
            }

            MessageType::SubscribeHotplug => Ok(Message::Request(Request::SubscribeHotplug)),

            MessageType::Ping => Ok(Message::Request(Request::Ping)),

            MessageType::Pong => Ok(Message::Response(Response::Pong)),
        }
    }
}

/// Encode device info to bytes
fn encode_device_info(buf: &mut Vec<u8>, device: &DeviceInfo) {
    buf.extend_from_slice(&device.vendor_id.to_be_bytes());
    buf.extend_from_slice(&device.product_id.to_be_bytes());
    buf.push(device.bus);
    buf.push(device.address);
    buf.push(device.device_class as u8);

    // Name (length-prefixed)
    let name_bytes = device.name.as_bytes();
    buf.push(name_bytes.len() as u8);
    buf.extend_from_slice(name_bytes);

    // Optional fields as length-prefixed strings (0 length = None)
    encode_optional_string(buf, &device.manufacturer);
    encode_optional_string(buf, &device.product);
    encode_optional_string(buf, &device.serial);
}

fn encode_optional_string(buf: &mut Vec<u8>, s: &Option<String>) {
    match s {
        Some(val) => {
            let bytes = val.as_bytes();
            buf.push(bytes.len() as u8);
            buf.extend_from_slice(bytes);
        }
        None => {
            buf.push(0);
        }
    }
}

/// Decode device info from bytes, returns (DeviceInfo, bytes_consumed)
fn decode_device_info(data: &[u8]) -> Result<(DeviceInfo, usize), ProtocolError> {
    if data.len() < 8 {
        return Err(ProtocolError::UnexpectedEof);
    }

    let vendor_id = u16::from_be_bytes([data[0], data[1]]);
    let product_id = u16::from_be_bytes([data[2], data[3]]);
    let bus = data[4];
    let address = data[5];
    let device_class = data[6].into();

    let name_len = data[7] as usize;
    let mut offset = 8;

    if data.len() < offset + name_len {
        return Err(ProtocolError::UnexpectedEof);
    }
    let name = std::str::from_utf8(&data[offset..offset + name_len])
        .map_err(|_| ProtocolError::InvalidUtf8)?
        .to_string();
    offset += name_len;

    let (manufacturer, consumed) = decode_optional_string(&data[offset..])?;
    offset += consumed;

    let (product, consumed) = decode_optional_string(&data[offset..])?;
    offset += consumed;

    let (serial, consumed) = decode_optional_string(&data[offset..])?;
    offset += consumed;

    Ok((
        DeviceInfo {
            vendor_id,
            product_id,
            bus,
            address,
            device_class,
            name,
            manufacturer,
            product,
            serial,
        },
        offset,
    ))
}

fn decode_optional_string(data: &[u8]) -> Result<(Option<String>, usize), ProtocolError> {
    if data.is_empty() {
        return Err(ProtocolError::UnexpectedEof);
    }

    let len = data[0] as usize;
    if len == 0 {
        return Ok((None, 1));
    }

    if data.len() < 1 + len {
        return Err(ProtocolError::UnexpectedEof);
    }

    let s = std::str::from_utf8(&data[1..1 + len])
        .map_err(|_| ProtocolError::InvalidUtf8)?
        .to_string();

    Ok((Some(s), 1 + len))
}

/// Read a length-prefixed message from a reader
pub fn read_message<R: Read>(reader: &mut R) -> Result<Message, ProtocolError> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf)?;
    let len = u32::from_be_bytes(len_buf) as usize;

    const MAX_MESSAGE_SIZE: usize = 1024 * 1024; // 1MB max
    if len > MAX_MESSAGE_SIZE {
        return Err(ProtocolError::MessageTooLarge(len, MAX_MESSAGE_SIZE));
    }

    let mut data = vec![0u8; len];
    reader.read_exact(&mut data)?;

    Message::decode(&data)
}

/// Write a message to a writer
pub fn write_message<W: Write>(writer: &mut W, message: &Message) -> Result<(), ProtocolError> {
    let encoded = message.encode();
    writer.write_all(&encoded)?;
    writer.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_roundtrip_list_devices() {
        let msg = Message::Request(Request::ListDevices);
        let encoded = msg.encode();
        let decoded = Message::decode(&encoded[4..]).unwrap();

        match decoded {
            Message::Request(Request::ListDevices) => {}
            _ => panic!("Wrong message type"),
        }
    }

    #[test]
    fn test_roundtrip_device_list() {
        let devices = vec![
            DeviceInfo {
                vendor_id: 0x1234,
                product_id: 0x5678,
                bus: 1,
                address: 2,
                device_class: crate::device::DeviceClass::Hid,
                name: "Test Mouse".to_string(),
                manufacturer: Some("Test Corp".to_string()),
                product: Some("Magic Mouse".to_string()),
                serial: None,
            },
        ];

        let msg = Message::Response(Response::DeviceList(devices.clone()));
        let encoded = msg.encode();
        let decoded = Message::decode(&encoded[4..]).unwrap();

        match decoded {
            Message::Response(Response::DeviceList(decoded_devices)) => {
                assert_eq!(decoded_devices.len(), 1);
                assert_eq!(decoded_devices[0].vendor_id, 0x1234);
                assert_eq!(decoded_devices[0].name, "Test Mouse");
            }
            _ => panic!("Wrong message type"),
        }
    }

    #[test]
    fn test_roundtrip_hid_report() {
        let report = HidReport {
            device_id: 1,
            timestamp_us: 123456789,
            data: vec![0x01, 0x02, 0x03, 0x04],
        };

        let msg = Message::HidReport(report);
        let encoded = msg.encode();
        let decoded = Message::decode(&encoded[4..]).unwrap();

        match decoded {
            Message::HidReport(r) => {
                assert_eq!(r.device_id, 1);
                assert_eq!(r.timestamp_us, 123456789);
                assert_eq!(r.data, vec![0x01, 0x02, 0x03, 0x04]);
            }
            _ => panic!("Wrong message type"),
        }
    }
}
