# USB-LAN

Share USB HID devices (mouse, keyboard) from a Raspberry Pi to your Mac over your local network.

USB-LAN allows you to connect USB input devices to a Raspberry Pi and use them on your Mac as if they were directly connected. This is useful for:

- **KVM-like setups** - Control your Mac from a different location
- **USB device sharing** - Use devices that aren't near your Mac
- **Remote workstations** - Keep peripherals at a desk while your Mac is elsewhere

![USB-LAN GUI](docs/images/demo.png)

## Features

### HID Devices (Mouse & Keyboard)
- **Mouse support** - Full mouse movement, left/right/middle click, scroll wheel
- **Keyboard support** - All keys including modifiers (Cmd, Ctrl, Alt, Shift)
- **Auto-discovery** - Automatically find USB-LAN servers on your network via mDNS/Bonjour
- **Auto-reconnect** - Automatically reconnects if the connection drops
- **Hot-plug support** - Connect/disconnect USB devices without restarting
- **System tray app** - Runs quietly in your menu bar
- **Low latency** - Direct TCP connection for minimal input lag
- **Multiple devices** - Connect multiple HID devices simultaneously

### Webcam Streaming (Experimental)
- **Virtual camera** - Stream USB webcam from Pi to Mac as a virtual camera
- **Works with any app** - Appears in Zoom, FaceTime, and other video apps
- **MJPEG streaming** - Efficient compression for LAN streaming
- **Multiple resolutions** - Support for 480p, 720p, 1080p

## Platform Support

| Component | Platform | Status |
|-----------|----------|--------|
| Server | Raspberry Pi (Linux ARM) | Supported |
| Server | Linux x86_64 | Supported |
| Client GUI | macOS (Apple Silicon) | Supported |
| Client GUI | macOS (Intel) | Supported |
| Client CLI | macOS | Supported |
| Client | Windows | Not yet supported |
| Client | Linux | Not yet supported |

## Quick Start

### 1. Set up the Server (Raspberry Pi)

Download the pre-built server binary or build from source:

```bash
# Download the latest release
wget https://github.com/pqzx/usb-lan/releases/latest/download/usb-lan-server-linux-arm
chmod +x usb-lan-server-linux-arm

# Run the server (requires sudo for USB access)
sudo ./usb-lan-server-linux-arm
```

The server will:
- Start listening on port 7878
- Advertise itself via mDNS for auto-discovery
- List all connected USB devices

### 2. Set up the Client (Mac)

Download and install the USB-LAN app:

1. Download `USB-LAN.dmg` from the [releases page](https://github.com/pqzx/usb-lan/releases)
2. Open the DMG and drag USB-LAN to Applications
3. Launch USB-LAN from Applications

The app will appear in your menu bar. Click the icon to open the main window.

### 3. Connect

1. Your Raspberry Pi should appear automatically under "Discovered Servers"
2. Click on it to select it, or manually enter the IP address
3. Click "Test Connection" to verify connectivity
4. Click "Refresh" to see available USB devices
5. Click "Auto-Connect" to connect all HID devices, or click "Connect" on individual devices

## Usage Guide

### GUI Application (Recommended)

The USB-LAN GUI app provides an easy-to-use interface:

**Server Connection Panel:**
- **Discovered Servers** - Automatically shows USB-LAN servers found on your network
- **Host/Port** - Manually enter server address if auto-discovery doesn't work
- **Test Connection** - Verify the server is reachable

**Device List Panel:**
- **Refresh** - Scan for USB devices connected to the server
- **Auto-Connect** - Connect to all HID devices at once
- **Connect/Disconnect** - Control individual device connections

**Settings Panel:**
- **Mouse Sensitivity** - Adjust mouse movement speed (0.1x to 3.0x)
- **Invert Y-Axis** - Flip vertical mouse movement
- **Auto-Reconnect** - Automatically reconnect on connection loss
- **Hide to Menu Bar** - Keep running in background when window is closed

### CLI Application

For advanced users, a command-line client is also available:

```bash
# List devices on the server
usb-lan-client list --host 192.168.1.100

# Connect to a specific device by bus:address
usb-lan-client hid --host 192.168.1.100 --device 1:5

# Connect with custom settings
usb-lan-client hid --host 192.168.1.100 --device 1:5 --sensitivity 1.5 --invert-y
```

## Connecting New Devices

When you connect a new USB device to the Raspberry Pi:

1. **Physically connect** the USB device to the Pi
2. In the USB-LAN app, click **"Refresh"** to rescan devices
3. The new device will appear in the list with its name and type
4. Click **"Connect"** next to the device, or use **"Auto-Connect"** for all HID devices

**Supported device types:**
- USB mice (including gaming mice)
- USB keyboards (including mechanical keyboards)
- Combo keyboard/mouse devices
- USB receivers for wireless peripherals

**Note:** Some devices may require unbinding from the Linux kernel driver:

```bash
# Find the device interface
ls /sys/bus/usb/devices/

# Unbind from usbhid driver (example for device 1-1.2)
echo -n "1-1.2:1.0" | sudo tee /sys/bus/usb/drivers/usbhid/unbind
```

## Building from Source

### Prerequisites

- [Rust](https://rustup.rs/) (1.70 or later)
- [Node.js](https://nodejs.org/) (18 or later) - for GUI only
- Xcode Command Line Tools (macOS)

### Build the Server (for Raspberry Pi)

On the Raspberry Pi:

```bash
# Clone the repository
git clone https://github.com/pqzx/usb-lan.git
cd usb-lan

# Build the server
cargo build --release -p usb-lan-server

# The binary will be at target/release/usb-lan-server
```

### Build the Client GUI (for macOS)

On your Mac:

```bash
# Clone the repository
git clone https://github.com/pqzx/usb-lan.git
cd usb-lan

# Install Tauri CLI
cargo install tauri-cli

# Build the GUI app
cd crates/usb-lan-gui
cargo tauri build

# The app will be at target/release/bundle/macos/USB-LAN.app
```

### Build the Client CLI (for macOS)

```bash
cargo build --release -p usb-lan-client
# Binary at target/release/usb-lan-client
```

## Running as a Service (Raspberry Pi)

To run the server automatically on boot:

```bash
# Create systemd service file
sudo tee /etc/systemd/system/usb-lan-server.service << 'EOF'
[Unit]
Description=USB-LAN Server
After=network.target

[Service]
Type=simple
ExecStart=/usr/local/bin/usb-lan-server
Restart=always
RestartSec=5
Environment=RUST_LOG=info

[Install]
WantedBy=multi-user.target
EOF

# Copy binary to /usr/local/bin
sudo cp target/release/usb-lan-server /usr/local/bin/

# Enable and start the service
sudo systemctl daemon-reload
sudo systemctl enable usb-lan-server
sudo systemctl start usb-lan-server

# Check status
sudo systemctl status usb-lan-server
```

## Webcam Streaming (Experimental)

USB-LAN can also stream video from a USB webcam connected to the Raspberry Pi.

### Setup

1. Connect a USB webcam to your Raspberry Pi
2. The server will automatically detect video devices
3. Build and install the Camera Extension on your Mac (see `crates/usb-lan-camera/BUILD_GUIDE.md`)
4. The virtual camera "USB-LAN Camera" will appear in video apps

### Supported Cameras

Most USB webcams that work with V4L2 (Video for Linux) are supported:
- Logitech webcams
- Generic UVC cameras
- Many other USB cameras

### Limitations

- Webcam feature is experimental
- Requires building the Camera Extension with Xcode
- Higher latency than local camera (~100-200ms on good LAN)
- Bandwidth requirements: ~5-15 Mbps for 720p @ 30fps

## Architecture

```
┌─────────────────────────────────────────────────────┐
│              Raspberry Pi (Server)                   │
│                                                      │
│  USB Device ──► nusb ──► HID Reader ──► TCP Server  │
│                              │                       │
│                        mDNS Advertiser               │
│                      (_usb-lan._tcp.local.)          │
└──────────────────────────┬──────────────────────────┘
                           │
                     TCP/IP (port 7878)
                           │
┌──────────────────────────▼──────────────────────────┐
│                   Mac (Client)                       │
│                                                      │
│  mDNS Browser ──► TCP Client ──► Input Injector     │
│       │                              │               │
│  Auto-discovery              CGEvent API            │
│                         (Mouse + Keyboard events)    │
└─────────────────────────────────────────────────────┘
```

### Protocol

USB-LAN uses a simple length-prefixed binary protocol over TCP:

| Message | Direction | Description |
|---------|-----------|-------------|
| ListDevices | Client → Server | Request device list |
| DeviceList | Server → Client | List of USB devices |
| ConnectHid | Client → Server | Connect to HID device |
| HidReport | Server → Client | Raw HID input data |
| Connected | Server → Client | Connection confirmed |
| Disconnect | Client → Server | Disconnect device |
| Ping/Pong | Bidirectional | Keepalive |

## Troubleshooting

### Server not discovered automatically

- Ensure both devices are on the same network/subnet
- Check if mDNS/Bonjour is working: `dns-sd -B _usb-lan._tcp local.`
- Try entering the IP address manually

### "Permission denied" when running server

- Run with `sudo` for USB device access
- Or set up udev rules for your user

### Device not appearing in list

- Check if the device is connected: `lsusb`
- The device might be claimed by the kernel - unbind it first
- Refresh the device list in the app

### Mouse/keyboard not responding

- Check the connection status in the app
- Try disconnecting and reconnecting
- Check sensitivity settings if mouse movement seems off

### High latency

- Use a wired network connection if possible
- Ensure both devices are on the same local network
- Check for network congestion

## Configuration

Settings are stored in:
- **macOS:** `~/Library/Application Support/usb-lan-gui/settings.json`

```json
{
  "host": "192.168.1.100",
  "port": 7878,
  "sensitivity": 1.0,
  "invert_y": false,
  "auto_reconnect": true,
  "reconnect_delay_ms": 1000,
  "host_history": ["192.168.1.100"],
  "hide_on_close": true,
  "start_minimized": false
}
```

## Contributing

Contributions are welcome! Please feel free to submit issues and pull requests.

### Development Setup

```bash
# Clone the repo
git clone https://github.com/pqzx/usb-lan.git
cd usb-lan

# Run tests
cargo test

# Run server in development mode
RUST_LOG=debug cargo run -p usb-lan-server

# Run GUI in development mode
cd crates/usb-lan-gui
cargo tauri dev
```

## License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.

## Acknowledgments

- [nusb](https://crates.io/crates/nusb) - Pure Rust USB library
- [Tauri](https://tauri.app/) - Desktop app framework
- [mdns-sd](https://crates.io/crates/mdns-sd) - mDNS/DNS-SD library

---

**Note:** This software is provided as-is. Use at your own risk. The authors are not responsible for any damage or security issues that may arise from using this software.
