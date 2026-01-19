//! Video capture using V4L2 (Video for Linux 2)
//!
//! This module provides video capture functionality for USB webcams
//! connected to the Raspberry Pi.

use anyhow::{anyhow, Result};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tracing::{debug, error, info, warn};
use v4l::buffer::Type;
use v4l::io::mmap::Stream;
use v4l::io::traits::CaptureStream;
use v4l::prelude::*;
use v4l::video::Capture;
use v4l::{Format, FourCC};

use usb_lan_core::video::{VideoDeviceInfo, VideoFormat, VideoFormatInfo, VideoFrame, VideoStreamConfig};

/// List all available video capture devices
pub fn list_video_devices() -> Result<Vec<VideoDeviceInfo>> {
    let mut devices = Vec::new();

    // Scan /dev/video* devices
    for i in 0..16 {
        let path = format!("/dev/video{}", i);
        if !Path::new(&path).exists() {
            continue;
        }

        match Device::with_path(&path) {
            Ok(dev) => {
                // Check if it's a capture device
                let caps = match dev.query_caps() {
                    Ok(c) => c,
                    Err(_) => continue,
                };

                if !caps.capabilities.contains(v4l::capability::Flags::VIDEO_CAPTURE) {
                    continue;
                }

                let name = caps.card.clone();

                // Get supported formats
                let mut formats = Vec::new();
                if let Ok(format_iter) = dev.enum_formats() {
                    for format_desc in format_iter {
                        let fourcc = format_desc.fourcc;
                        let video_format = match fourcc.str() {
                            Ok("MJPG") => VideoFormat::Mjpeg,
                            Ok("YUYV") => VideoFormat::Yuyv,
                            Ok("RGB3") => VideoFormat::Rgb24,
                            Ok("NV12") => VideoFormat::Nv12,
                            _ => continue, // Skip unsupported formats
                        };

                        // Get supported frame sizes for this format
                        if let Ok(sizes) = dev.enum_framesizes(fourcc) {
                            for size in sizes {
                                match size.size {
                                    v4l::framesize::FrameSizeEnum::Discrete(d) => {
                                        // Get framerates for this size
                                        let mut fps_list = Vec::new();
                                        if let Ok(intervals) = dev.enum_frameintervals(fourcc, d.width, d.height) {
                                            for interval in intervals {
                                                if let v4l::frameinterval::FrameIntervalEnum::Discrete(frac) = interval.interval {
                                                    let fps = frac.denominator / frac.numerator.max(1);
                                                    if !fps_list.contains(&fps) {
                                                        fps_list.push(fps);
                                                    }
                                                }
                                            }
                                        }

                                        if fps_list.is_empty() {
                                            fps_list.push(30); // Default
                                        }
                                        fps_list.sort_by(|a, b| b.cmp(a)); // Sort descending

                                        formats.push(VideoFormatInfo {
                                            format: video_format,
                                            width: d.width,
                                            height: d.height,
                                            fps: fps_list,
                                        });
                                    }
                                    v4l::framesize::FrameSizeEnum::Stepwise(s) => {
                                        // Add common resolutions within the range
                                        for (w, h) in [(640, 480), (1280, 720), (1920, 1080)] {
                                            if w >= s.min_width && w <= s.max_width
                                                && h >= s.min_height && h <= s.max_height
                                            {
                                                formats.push(VideoFormatInfo {
                                                    format: video_format,
                                                    width: w,
                                                    height: h,
                                                    fps: vec![30, 15],
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Remove duplicates
                formats.sort_by(|a, b| {
                    (b.width, b.height).cmp(&(a.width, a.height))
                });
                formats.dedup_by(|a, b| {
                    a.format == b.format && a.width == b.width && a.height == b.height
                });

                if !formats.is_empty() {
                    devices.push(VideoDeviceInfo {
                        id: path,
                        name,
                        formats,
                    });
                }
            }
            Err(e) => {
                debug!("Failed to open {}: {}", path, e);
            }
        }
    }

    Ok(devices)
}

/// Video capture stream
pub struct VideoCapturer {
    device: Device,
    stream: Option<Stream<'static>>,
    config: VideoStreamConfig,
    start_time: Instant,
    frame_count: u64,
}

impl VideoCapturer {
    /// Open a video device and configure it for capture
    pub fn new(config: VideoStreamConfig) -> Result<Self> {
        let device = Device::with_path(&config.device_id)?;

        // Set the format
        let fourcc = match config.format {
            VideoFormat::Mjpeg => FourCC::new(b"MJPG"),
            VideoFormat::Yuyv => FourCC::new(b"YUYV"),
            VideoFormat::Rgb24 => FourCC::new(b"RGB3"),
            VideoFormat::Nv12 => FourCC::new(b"NV12"),
        };

        let format = Format::new(config.width, config.height, fourcc);
        let actual_format = device.set_format(&format)?;

        info!(
            "Video capture configured: {}x{} {:?}",
            actual_format.width, actual_format.height, actual_format.fourcc
        );

        // Try to set framerate
        if let Ok(mut params) = device.params() {
            params.interval = v4l::Fraction::new(1, config.fps);
            let _ = device.set_params(&params);
        }

        Ok(Self {
            device,
            stream: None,
            config,
            start_time: Instant::now(),
            frame_count: 0,
        })
    }

    /// Start the capture stream
    pub fn start(&mut self) -> Result<()> {
        if self.stream.is_some() {
            return Ok(());
        }

        // Create memory-mapped stream with 4 buffers
        // SAFETY: We're creating a static stream that we'll manage manually
        let stream = unsafe {
            std::mem::transmute::<Stream<'_>, Stream<'static>>(
                Stream::with_buffers(&self.device, Type::VideoCapture, 4)?
            )
        };

        self.stream = Some(stream);
        self.start_time = Instant::now();
        self.frame_count = 0;

        info!("Video capture started");
        Ok(())
    }

    /// Capture the next frame
    pub fn capture_frame(&mut self) -> Result<VideoFrame> {
        let stream = self.stream.as_mut().ok_or_else(|| anyhow!("Stream not started"))?;

        let (buf, _meta) = stream.next()?;

        let timestamp_ms = self.start_time.elapsed().as_millis() as u64;
        self.frame_count += 1;

        // Get current format
        let format = self.device.format()?;

        // If the camera outputs MJPEG, use it directly
        // Otherwise, we'd need to convert (not implemented yet)
        let data = if format.fourcc == FourCC::new(b"MJPG") {
            buf.to_vec()
        } else {
            // For now, just pass raw data
            // TODO: Convert YUYV/RGB to MJPEG
            buf.to_vec()
        };

        let actual_format = match format.fourcc.str() {
            Ok("MJPG") => VideoFormat::Mjpeg,
            Ok("YUYV") => VideoFormat::Yuyv,
            Ok("RGB3") => VideoFormat::Rgb24,
            Ok("NV12") => VideoFormat::Nv12,
            _ => VideoFormat::Mjpeg,
        };

        Ok(VideoFrame {
            timestamp_ms,
            width: format.width,
            height: format.height,
            format: actual_format,
            data,
        })
    }

    /// Stop the capture stream
    pub fn stop(&mut self) {
        self.stream = None;
        info!("Video capture stopped after {} frames", self.frame_count);
    }

    /// Get actual width after configuration
    pub fn width(&self) -> u32 {
        self.device.format().map(|f| f.width).unwrap_or(self.config.width)
    }

    /// Get actual height after configuration
    pub fn height(&self) -> u32 {
        self.device.format().map(|f| f.height).unwrap_or(self.config.height)
    }

    /// Get actual format after configuration
    pub fn format(&self) -> VideoFormat {
        self.device
            .format()
            .ok()
            .and_then(|f| match f.fourcc.str() {
                Ok("MJPG") => Some(VideoFormat::Mjpeg),
                Ok("YUYV") => Some(VideoFormat::Yuyv),
                Ok("RGB3") => Some(VideoFormat::Rgb24),
                Ok("NV12") => Some(VideoFormat::Nv12),
                _ => None,
            })
            .unwrap_or(self.config.format)
    }
}

impl Drop for VideoCapturer {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_list_devices() {
        // This will only work on a system with video devices
        let devices = list_video_devices();
        println!("Found {} video devices", devices.as_ref().map(|d| d.len()).unwrap_or(0));
        if let Ok(devices) = devices {
            for dev in devices {
                println!("  {} - {}", dev.id, dev.name);
                for fmt in &dev.formats {
                    println!("    {:?} {}x{} @ {:?}fps", fmt.format, fmt.width, fmt.height, fmt.fps);
                }
            }
        }
    }
}
