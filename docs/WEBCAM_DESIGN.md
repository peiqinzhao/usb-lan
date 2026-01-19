# USB-LAN Webcam Streaming - Design Document

## Overview

Extend USB-LAN to support streaming video from USB webcams connected to a Raspberry Pi to a Mac, where the video appears as a virtual camera usable by any application (Zoom, FaceTime, etc.).

## Architecture

```
┌─────────────────────────────────────────────────────────┐
│                  Raspberry Pi (Server)                   │
│                                                          │
│  USB Webcam ──► V4L2 Capture ──► MJPEG Encode ──►       │
│                                                   │      │
│                              TCP Stream (port 7879) ─────┤
└──────────────────────────────────┬──────────────────────┘
                                   │
                            Video Stream
                                   │
┌──────────────────────────────────▼──────────────────────┐
│                      Mac (Client)                        │
│                                                          │
│  TCP Client ──► MJPEG Decode ──► Frame Buffer ──►       │
│                                                   │      │
│                              Virtual Camera Extension    │
│                                        │                 │
│                              Apps (Zoom, FaceTime, etc.) │
└─────────────────────────────────────────────────────────┘
```

## Components

### 1. Server: Video Capture (`usb-lan-server`)

**Responsibilities:**
- Enumerate video capture devices (V4L2)
- Open and configure webcam (resolution, format, framerate)
- Capture frames from webcam
- Encode as MJPEG (or pass through if camera outputs MJPEG)
- Stream frames to connected clients

**Dependencies:**
- `v4l` crate for Video4Linux2 access
- `image` crate for image manipulation (if needed)

**API:**
```rust
// List available video devices
GET /video/devices -> Vec<VideoDeviceInfo>

// Start streaming from a device
POST /video/stream { device_id, width, height, fps }

// Protocol messages
VideoFrame { timestamp, width, height, data: Vec<u8> }
```

### 2. Core: Protocol Extension (`usb-lan-core`)

**New message types:**
```rust
pub enum Request {
    // ... existing
    ListVideoDevices,
    StartVideoStream { device: String, width: u32, height: u32, fps: u32 },
    StopVideoStream,
}

pub enum Response {
    // ... existing
    VideoDeviceList(Vec<VideoDeviceInfo>),
    VideoStreamStarted { width: u32, height: u32, fps: u32 },
    VideoStreamStopped,
}

pub struct VideoFrame {
    pub timestamp_ms: u64,
    pub width: u32,
    pub height: u32,
    pub format: VideoFormat,
    pub data: Vec<u8>,
}

pub enum VideoFormat {
    Mjpeg,
    Yuyv,
    Rgb24,
}

pub struct VideoDeviceInfo {
    pub id: String,
    pub name: String,
    pub formats: Vec<VideoFormatInfo>,
}
```

### 3. Client: Virtual Camera (`usb-lan-camera`)

**Approach: CoreMediaIO Camera Extension (macOS 12.3+)**

Apple's modern approach for virtual cameras using Camera Extensions:
- Runs in a sandboxed process
- No kernel extension needed
- Appears as a native camera in all apps

**Structure:**
```
usb-lan-camera/
├── Extension/
│   ├── Info.plist
│   ├── CameraExtension.swift      # Main extension class
│   ├── DeviceSource.swift         # CMIOExtensionDeviceSource
│   ├── StreamSource.swift         # CMIOExtensionStreamSource
│   └── ProviderSource.swift       # CMIOExtensionProviderSource
├── Host/
│   └── CameraHost.swift           # Host app to install extension
└── Shared/
    └── FrameReceiver.swift        # TCP client for video stream
```

**Key Classes:**
- `CMIOExtensionProviderSource`: Provides the virtual camera device
- `CMIOExtensionDeviceSource`: Represents the camera device
- `CMIOExtensionStreamSource`: Provides the video stream

### 4. GUI Integration (`usb-lan-gui`)

**New UI Elements:**
- Video Devices panel (like HID Devices)
- Preview window for the stream
- Resolution/FPS selection
- Start/Stop streaming buttons

## Protocol Details

### Video Streaming Protocol

Use a dedicated TCP connection on port 7879 for video to avoid blocking HID traffic.

**Frame format (binary):**
```
+--------+--------+--------+--------+--------+--------+--------+
| Length (4 bytes, BE) | Timestamp (8 bytes) | Width (2) | Height (2) |
+--------+--------+--------+--------+--------+--------+--------+
| Format (1 byte) | JPEG Data (variable) |
+--------+--------+--------+--------+--------+
```

**Flow:**
1. Client connects to port 7879
2. Client sends `StartVideoStream` request
3. Server starts capturing and sending `VideoFrame` messages
4. Client decodes and feeds to virtual camera
5. Client sends `StopVideoStream` to end

### Bandwidth Considerations

| Resolution | FPS | MJPEG Quality | Bandwidth |
|------------|-----|---------------|-----------|
| 640x480 | 30 | 80% | ~5 Mbps |
| 1280x720 | 30 | 80% | ~15 Mbps |
| 1920x1080 | 30 | 80% | ~30 Mbps |

For LAN use, this is acceptable. Could add H.264 encoding later for lower bandwidth.

## Implementation Plan

### Phase 1: Server Video Capture
1. Add `v4l` dependency to server
2. Implement video device enumeration
3. Implement frame capture with V4L2
4. Add MJPEG encoding (or passthrough)
5. Implement video streaming over TCP

### Phase 2: Protocol Extension
1. Add video message types to `usb-lan-core`
2. Add video device info types
3. Implement serialization/deserialization

### Phase 3: macOS Virtual Camera
1. Create Camera Extension project structure
2. Implement CMIOExtension classes
3. Implement TCP client for receiving frames
4. Create host app for extension installation

### Phase 4: GUI Integration
1. Add video device list to GUI
2. Add streaming controls
3. Add preview window (optional)

## Challenges & Solutions

### Challenge 1: Camera Extension Complexity
Camera Extensions require Swift/Objective-C and specific entitlements.

**Solution:** Create a separate Xcode project for the camera extension, keep Rust for the networking layer.

### Challenge 2: Frame Synchronization
Video frames must be delivered at consistent intervals.

**Solution:** Use timestamps and a frame buffer to smooth out network jitter.

### Challenge 3: Extension Installation
Camera Extensions need to be installed via a host app.

**Solution:** Create a simple host app that installs the extension, or bundle with the main GUI app.

### Challenge 4: Entitlements & Signing
Camera Extensions require specific entitlements and must be signed.

**Solution:** Document the signing requirements, provide instructions for self-signing during development.

## Alternative Approaches Considered

### 1. OBS Virtual Camera
Use OBS's virtual camera and feed frames to it.
- Pro: No need to write camera extension
- Con: Requires OBS to be installed, complex IPC

### 2. GStreamer + macOS plugin
Use GStreamer with a virtual camera sink.
- Pro: Cross-platform
- Con: Heavy dependency, complex setup

### 3. Simple Preview Window
Just show the video in a window, no virtual camera.
- Pro: Very simple to implement
- Con: Can't use with Zoom/FaceTime

**Decision:** Go with native Camera Extension for best integration.

## Security Considerations

- Same concerns as HID: no auth, no encryption
- Video data is more sensitive (visual surveillance risk)
- Consider adding authentication before implementing

## Success Criteria

1. USB webcam on Pi appears as camera device on Mac
2. Video works in Zoom, FaceTime, and other apps
3. Latency < 200ms for acceptable video call experience
4. Stable streaming without crashes or memory leaks
