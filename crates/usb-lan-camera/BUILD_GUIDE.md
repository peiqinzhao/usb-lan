# USB-LAN Camera Build Guide

This guide explains how to build and install the USB-LAN virtual camera extension on macOS.

## Prerequisites

1. **Xcode 14.0+** - Download from the Mac App Store
2. **macOS 12.3+** - Camera Extensions require macOS Monterey 12.3 or later
3. **Apple Developer Account** - Required for code signing (free account works for development)

## Creating the Xcode Project

Since Camera Extensions require specific Xcode project settings, follow these steps:

### Step 1: Create a New Project

1. Open Xcode
2. File → New → Project
3. Choose "App" under macOS
4. Name: "USB-LAN Camera"
5. Bundle Identifier: "com.usb-lan.camera-host"
6. Language: Swift
7. Uncheck "Include Tests"

### Step 2: Add the Camera Extension Target

1. File → New → Target
2. Search for "Camera Extension"
3. Choose "Camera Extension"
4. Name: "USBLANCameraExtension"
5. Bundle Identifier: "com.usb-lan.camera-host.extension"

### Step 3: Copy Source Files

Copy the Swift files from this directory into the Xcode project:

```
USBLANCameraExtension/
├── USBLANCameraProvider.swift  → Extension target
├── USBLANCameraDevice.swift    → Extension target
├── USBLANCameraStream.swift    → Extension target
├── Info.plist                  → Extension target
└── USBLANCameraExtension.entitlements → Extension target
```

### Step 4: Configure Signing

1. Select the project in the navigator
2. Select the "USBLANCameraExtension" target
3. Go to "Signing & Capabilities"
4. Select your development team
5. Enable "Automatically manage signing"

For the extension target, ensure these capabilities are added:
- App Sandbox
- Network → Outgoing Connections (Client)

### Step 5: Configure Build Settings

For the extension target:

1. Build Settings → Search "Info.plist"
2. Set "Info.plist File" to the extension's Info.plist

### Step 6: Build and Run

1. Select the host app scheme
2. Build (⌘B)
3. Run (⌘R)

The extension will be automatically installed when you run the host app.

## Verifying Installation

After running the app:

1. Open System Preferences → Privacy & Security → Camera
2. "USB-LAN Camera" should appear in the list
3. Open a video app (FaceTime, Photo Booth, Zoom)
4. The "USB-LAN Camera" should appear as a camera option

## Troubleshooting

### "No camera devices found"

- Make sure you ran the host app at least once
- Check System Preferences → Privacy & Security → Extensions → Camera
- Restart your Mac if the extension doesn't appear

### "Untrusted developer"

- Go to System Preferences → Privacy & Security
- Click "Allow" next to the message about the developer

### Extension crashes

- Check Console.app for crash logs
- Filter by "USBLANCameraExtension"

### Code signing issues

For development:
1. In Xcode, go to Preferences → Accounts
2. Add your Apple ID
3. Select "Personal Team" for signing

For distribution:
- You'll need a paid Apple Developer account
- Create a Developer ID certificate

## Architecture Notes

### Extension Lifecycle

1. Host app installs the extension
2. System loads extension when a camera is requested
3. Extension creates virtual camera device
4. Video apps discover and use the camera

### Frame Delivery

```
Server (Pi)          Network           Extension              App
    |                   |                  |                   |
    |--MJPEG Frame----->|                  |                   |
    |                   |--TCP Packet----->|                   |
    |                   |                  |--Decode JPEG----->|
    |                   |                  |--CMSampleBuffer-->|
```

### Test Pattern

When not connected to a server, the extension generates a color test pattern
to verify the camera is working. Connect to a server to see real video.
