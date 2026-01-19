//! Video streaming types for USB-LAN webcam support
//!
//! This module defines types for streaming video from USB webcams
//! connected to the server to clients on the network.

use serde::{Deserialize, Serialize};

/// Default video streaming port (separate from HID to avoid blocking)
pub const VIDEO_PORT: u16 = 7879;

/// Video pixel format
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum VideoFormat {
    /// MJPEG compressed frames
    Mjpeg = 0,
    /// Raw YUYV (YUV 4:2:2)
    Yuyv = 1,
    /// Raw RGB24
    Rgb24 = 2,
    /// Raw NV12 (YUV 4:2:0)
    Nv12 = 3,
}

impl From<u8> for VideoFormat {
    fn from(value: u8) -> Self {
        match value {
            0 => VideoFormat::Mjpeg,
            1 => VideoFormat::Yuyv,
            2 => VideoFormat::Rgb24,
            3 => VideoFormat::Nv12,
            _ => VideoFormat::Mjpeg, // Default to MJPEG
        }
    }
}

/// Video resolution preset
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolution {
    pub width: u32,
    pub height: u32,
}

impl Resolution {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Common resolutions
    pub const QVGA: Resolution = Resolution::new(320, 240);
    pub const VGA: Resolution = Resolution::new(640, 480);
    pub const HD: Resolution = Resolution::new(1280, 720);
    pub const FULL_HD: Resolution = Resolution::new(1920, 1080);
}

/// Supported video format with resolution and framerate
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoFormatInfo {
    pub format: VideoFormat,
    pub width: u32,
    pub height: u32,
    pub fps: Vec<u32>,
}

/// Information about a video capture device
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoDeviceInfo {
    /// Device path (e.g., "/dev/video0")
    pub id: String,
    /// Human-readable device name
    pub name: String,
    /// Supported formats
    pub formats: Vec<VideoFormatInfo>,
}

/// Video stream configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoStreamConfig {
    /// Device ID to stream from
    pub device_id: String,
    /// Desired width
    pub width: u32,
    /// Desired height
    pub height: u32,
    /// Desired framerate
    pub fps: u32,
    /// Output format (server will convert if needed)
    pub format: VideoFormat,
    /// JPEG quality (1-100, only for MJPEG)
    pub quality: u8,
}

impl Default for VideoStreamConfig {
    fn default() -> Self {
        Self {
            device_id: String::new(),
            width: 640,
            height: 480,
            fps: 30,
            format: VideoFormat::Mjpeg,
            quality: 80,
        }
    }
}

/// A single video frame
#[derive(Debug, Clone)]
pub struct VideoFrame {
    /// Timestamp in milliseconds since stream start
    pub timestamp_ms: u64,
    /// Frame width
    pub width: u32,
    /// Frame height
    pub height: u32,
    /// Pixel format
    pub format: VideoFormat,
    /// Frame data (JPEG bytes for MJPEG, raw pixels otherwise)
    pub data: Vec<u8>,
}

impl VideoFrame {
    /// Encode frame for transmission
    /// Format: [timestamp:8][width:2][height:2][format:1][length:4][data:N]
    pub fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(17 + self.data.len());
        buf.extend_from_slice(&self.timestamp_ms.to_be_bytes());
        buf.extend_from_slice(&(self.width as u16).to_be_bytes());
        buf.extend_from_slice(&(self.height as u16).to_be_bytes());
        buf.push(self.format as u8);
        buf.extend_from_slice(&(self.data.len() as u32).to_be_bytes());
        buf.extend_from_slice(&self.data);
        buf
    }

    /// Decode frame from bytes
    pub fn decode(data: &[u8]) -> Result<Self, &'static str> {
        if data.len() < 17 {
            return Err("Frame data too short");
        }

        let timestamp_ms = u64::from_be_bytes([
            data[0], data[1], data[2], data[3],
            data[4], data[5], data[6], data[7],
        ]);
        let width = u16::from_be_bytes([data[8], data[9]]) as u32;
        let height = u16::from_be_bytes([data[10], data[11]]) as u32;
        let format = VideoFormat::from(data[12]);
        let length = u32::from_be_bytes([data[13], data[14], data[15], data[16]]) as usize;

        if data.len() < 17 + length {
            return Err("Frame data truncated");
        }

        let frame_data = data[17..17 + length].to_vec();

        Ok(Self {
            timestamp_ms,
            width,
            height,
            format,
            data: frame_data,
        })
    }
}

/// Video protocol message types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum VideoMessageType {
    /// List video devices request
    ListDevices = 0x20,
    /// Video device list response
    DeviceList = 0x21,
    /// Start video stream request
    StartStream = 0x22,
    /// Stream started response
    StreamStarted = 0x23,
    /// Stop video stream request
    StopStream = 0x24,
    /// Stream stopped response
    StreamStopped = 0x25,
    /// Video frame data
    Frame = 0x26,
    /// Error response
    VideoError = 0x27,
}

impl VideoMessageType {
    /// Convert from u8
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0x20 => Some(VideoMessageType::ListDevices),
            0x21 => Some(VideoMessageType::DeviceList),
            0x22 => Some(VideoMessageType::StartStream),
            0x23 => Some(VideoMessageType::StreamStarted),
            0x24 => Some(VideoMessageType::StopStream),
            0x25 => Some(VideoMessageType::StreamStopped),
            0x26 => Some(VideoMessageType::Frame),
            0x27 => Some(VideoMessageType::VideoError),
            _ => None,
        }
    }
}

/// Video protocol request messages
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum VideoRequest {
    /// List available video devices
    ListDevices,
    /// Start streaming from a device
    StartStream(VideoStreamConfig),
    /// Stop the current stream
    StopStream,
}

/// Video protocol response messages
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum VideoResponse {
    /// List of video devices
    DeviceList(Vec<VideoDeviceInfo>),
    /// Stream started successfully
    StreamStarted {
        width: u32,
        height: u32,
        fps: u32,
        format: VideoFormat,
    },
    /// Stream stopped
    StreamStopped,
    /// Error occurred
    Error(String),
}

/// Unified video message type
#[derive(Debug, Clone)]
pub enum VideoMessage {
    Request(VideoRequest),
    Response(VideoResponse),
    Frame(VideoFrame),
}

impl VideoMessage {
    /// Encode message to bytes for transmission
    pub fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::new();

        match self {
            VideoMessage::Request(req) => match req {
                VideoRequest::ListDevices => {
                    buf.push(VideoMessageType::ListDevices as u8);
                }
                VideoRequest::StartStream(config) => {
                    buf.push(VideoMessageType::StartStream as u8);
                    // Device ID (length-prefixed)
                    let id_bytes = config.device_id.as_bytes();
                    buf.push(id_bytes.len() as u8);
                    buf.extend_from_slice(id_bytes);
                    // Config
                    buf.extend_from_slice(&(config.width as u16).to_be_bytes());
                    buf.extend_from_slice(&(config.height as u16).to_be_bytes());
                    buf.push(config.fps as u8);
                    buf.push(config.format as u8);
                    buf.push(config.quality);
                }
                VideoRequest::StopStream => {
                    buf.push(VideoMessageType::StopStream as u8);
                }
            },
            VideoMessage::Response(resp) => match resp {
                VideoResponse::DeviceList(devices) => {
                    buf.push(VideoMessageType::DeviceList as u8);
                    // Serialize as JSON for simplicity (devices have nested structures)
                    let json = serde_json::to_vec(devices).unwrap_or_default();
                    buf.extend_from_slice(&(json.len() as u32).to_be_bytes());
                    buf.extend_from_slice(&json);
                }
                VideoResponse::StreamStarted { width, height, fps, format } => {
                    buf.push(VideoMessageType::StreamStarted as u8);
                    buf.extend_from_slice(&(*width as u16).to_be_bytes());
                    buf.extend_from_slice(&(*height as u16).to_be_bytes());
                    buf.push(*fps as u8);
                    buf.push(*format as u8);
                }
                VideoResponse::StreamStopped => {
                    buf.push(VideoMessageType::StreamStopped as u8);
                }
                VideoResponse::Error(msg) => {
                    buf.push(VideoMessageType::VideoError as u8);
                    let msg_bytes = msg.as_bytes();
                    buf.extend_from_slice(&(msg_bytes.len() as u16).to_be_bytes());
                    buf.extend_from_slice(msg_bytes);
                }
            },
            VideoMessage::Frame(frame) => {
                buf.push(VideoMessageType::Frame as u8);
                buf.extend_from_slice(&frame.encode());
            }
        }

        // Prepend length
        let len = buf.len() as u32;
        let mut result = len.to_be_bytes().to_vec();
        result.extend(buf);
        result
    }

    /// Decode message from bytes (without length prefix)
    pub fn decode(data: &[u8]) -> Result<Self, &'static str> {
        if data.is_empty() {
            return Err("Empty message");
        }

        let msg_type = VideoMessageType::from_u8(data[0])
            .ok_or("Invalid video message type")?;
        let payload = &data[1..];

        match msg_type {
            VideoMessageType::ListDevices => {
                Ok(VideoMessage::Request(VideoRequest::ListDevices))
            }
            VideoMessageType::StartStream => {
                if payload.is_empty() {
                    return Err("Missing device ID length");
                }
                let id_len = payload[0] as usize;
                if payload.len() < 1 + id_len + 6 {
                    return Err("Truncated StartStream message");
                }
                let device_id = std::str::from_utf8(&payload[1..1 + id_len])
                    .map_err(|_| "Invalid UTF-8 in device ID")?
                    .to_string();
                let offset = 1 + id_len;
                let width = u16::from_be_bytes([payload[offset], payload[offset + 1]]) as u32;
                let height = u16::from_be_bytes([payload[offset + 2], payload[offset + 3]]) as u32;
                let fps = payload[offset + 4] as u32;
                let format = VideoFormat::from(payload[offset + 5]);
                let quality = payload.get(offset + 6).copied().unwrap_or(80);

                Ok(VideoMessage::Request(VideoRequest::StartStream(VideoStreamConfig {
                    device_id,
                    width,
                    height,
                    fps,
                    format,
                    quality,
                })))
            }
            VideoMessageType::StopStream => {
                Ok(VideoMessage::Request(VideoRequest::StopStream))
            }
            VideoMessageType::DeviceList => {
                if payload.len() < 4 {
                    return Err("Missing device list length");
                }
                let json_len = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
                if payload.len() < 4 + json_len {
                    return Err("Truncated device list");
                }
                let devices: Vec<VideoDeviceInfo> = serde_json::from_slice(&payload[4..4 + json_len])
                    .map_err(|_| "Invalid JSON in device list")?;
                Ok(VideoMessage::Response(VideoResponse::DeviceList(devices)))
            }
            VideoMessageType::StreamStarted => {
                if payload.len() < 6 {
                    return Err("Truncated StreamStarted message");
                }
                let width = u16::from_be_bytes([payload[0], payload[1]]) as u32;
                let height = u16::from_be_bytes([payload[2], payload[3]]) as u32;
                let fps = payload[4] as u32;
                let format = VideoFormat::from(payload[5]);
                Ok(VideoMessage::Response(VideoResponse::StreamStarted {
                    width,
                    height,
                    fps,
                    format,
                }))
            }
            VideoMessageType::StreamStopped => {
                Ok(VideoMessage::Response(VideoResponse::StreamStopped))
            }
            VideoMessageType::VideoError => {
                if payload.len() < 2 {
                    return Err("Missing error message length");
                }
                let msg_len = u16::from_be_bytes([payload[0], payload[1]]) as usize;
                if payload.len() < 2 + msg_len {
                    return Err("Truncated error message");
                }
                let msg = std::str::from_utf8(&payload[2..2 + msg_len])
                    .map_err(|_| "Invalid UTF-8 in error message")?
                    .to_string();
                Ok(VideoMessage::Response(VideoResponse::Error(msg)))
            }
            VideoMessageType::Frame => {
                let frame = VideoFrame::decode(payload)?;
                Ok(VideoMessage::Frame(frame))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_frame_roundtrip() {
        let frame = VideoFrame {
            timestamp_ms: 12345,
            width: 640,
            height: 480,
            format: VideoFormat::Mjpeg,
            data: vec![0xFF, 0xD8, 0xFF, 0xE0], // Fake JPEG header
        };

        let encoded = frame.encode();
        let decoded = VideoFrame::decode(&encoded).unwrap();

        assert_eq!(decoded.timestamp_ms, 12345);
        assert_eq!(decoded.width, 640);
        assert_eq!(decoded.height, 480);
        assert_eq!(decoded.format, VideoFormat::Mjpeg);
        assert_eq!(decoded.data, vec![0xFF, 0xD8, 0xFF, 0xE0]);
    }

    #[test]
    fn test_message_roundtrip() {
        let msg = VideoMessage::Request(VideoRequest::StartStream(VideoStreamConfig {
            device_id: "/dev/video0".to_string(),
            width: 1280,
            height: 720,
            fps: 30,
            format: VideoFormat::Mjpeg,
            quality: 85,
        }));

        let encoded = msg.encode();
        let decoded = VideoMessage::decode(&encoded[4..]).unwrap();

        match decoded {
            VideoMessage::Request(VideoRequest::StartStream(config)) => {
                assert_eq!(config.device_id, "/dev/video0");
                assert_eq!(config.width, 1280);
                assert_eq!(config.height, 720);
                assert_eq!(config.fps, 30);
            }
            _ => panic!("Wrong message type"),
        }
    }
}
