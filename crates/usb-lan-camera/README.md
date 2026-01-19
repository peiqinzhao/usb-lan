# USB-LAN Virtual Camera

macOS virtual camera extension that displays video streamed from a USB-LAN server.

## Overview

This component creates a virtual camera device on macOS that receives video frames
from a USB webcam connected to a Raspberry Pi running the USB-LAN server. The virtual
camera appears in applications like Zoom, FaceTime, and other video conferencing apps.

## Architecture

```
USB-LAN Server (Pi)     →     TCP Stream     →     Virtual Camera (Mac)
    │                              │                       │
USB Webcam              Video Frames (MJPEG)        CMIOExtension
```

## Components

1. **USBLANCameraExtension/** - CoreMediaIO Camera Extension (Swift)
2. **usb-lan-camera-host/** - Host app to install the extension

## Building

### Prerequisites

- Xcode 14.0 or later
- macOS 12.3 or later (for Camera Extensions)
- Apple Developer account (for code signing)

### Build Steps

1. Open `USBLANCamera.xcodeproj` in Xcode
2. Select the "USB-LAN Camera" scheme
3. Build and run the host app
4. The extension will be installed automatically

### Development Signing

For development, you can use your personal team:

1. In Xcode, select the project
2. Go to "Signing & Capabilities"
3. Select your personal team
4. Enable "Automatically manage signing"

### Code Signing Requirements

Camera Extensions require specific entitlements:

```xml
<key>com.apple.developer.coremedia.allow-stop-io-plugin</key>
<true/>
<key>com.apple.developer.system-extension.install</key>
<true/>
```

## Usage

1. Start the USB-LAN server on your Raspberry Pi with a webcam connected
2. Launch the USB-LAN Camera host app on your Mac
3. Enter the server IP address and click "Connect"
4. The virtual camera "USB-LAN Camera" will appear in video apps

## Troubleshooting

### Camera not appearing

- Check System Preferences → Privacy & Security → Camera
- Make sure the extension is approved
- Try restarting the host app

### Poor video quality

- Reduce resolution on the server
- Check network connection quality
- Use a wired ethernet connection if possible

## Technical Details

### CMIOExtension Classes

- `USBLANCameraProvider`: Provides the virtual camera device to the system
- `USBLANCameraDevice`: Represents the camera device
- `USBLANCameraStream`: Provides the video stream with frames

### Frame Delivery

Frames are received over TCP on port 7879, decoded from MJPEG, and delivered
to the CMIOExtension stream using `CMSampleBuffer`.
