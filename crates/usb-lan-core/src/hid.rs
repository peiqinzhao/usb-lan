//! HID report parsing for mouse and keyboard devices
//!
//! This module provides structures and parsers for USB HID reports.

use serde::{Deserialize, Serialize};

/// HID device type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HidDeviceType {
    /// Mouse device (protocol 2)
    Mouse,
    /// Keyboard device (protocol 1)
    Keyboard,
    /// Unknown HID device
    Unknown,
}

impl HidDeviceType {
    /// Determine device type from HID interface protocol
    pub fn from_protocol(protocol: u8) -> Self {
        match protocol {
            1 => HidDeviceType::Keyboard,
            2 => HidDeviceType::Mouse,
            _ => HidDeviceType::Unknown,
        }
    }
}

/// Parsed mouse report
#[derive(Debug, Clone, Default)]
pub struct MouseReport {
    /// Button state bitmap (bit 0 = left, bit 1 = right, bit 2 = middle)
    pub buttons: u8,
    /// Relative X movement (-127 to 127)
    pub dx: i8,
    /// Relative Y movement (-127 to 127)
    pub dy: i8,
    /// Scroll wheel delta
    pub wheel: i8,
    /// Horizontal scroll (for some mice)
    pub hwheel: i8,
}

impl MouseReport {
    /// Parse a mouse HID report
    pub fn parse(data: &[u8]) -> Option<Self> {
        if data.len() < 3 {
            return None;
        }

        // Detect report format based on length and content
        let (buttons, dx, dy, wheel, hwheel) = if data.len() == 7 && data[0] >= 1 && data[0] <= 3 && (data[1] & 0xF8) == 0 {
            // 12-bit packed format for wireless/gaming mice (7 bytes with report ID)
            // Format: [report_id, buttons, x_lo, x_hi|y_hi, y_lo, wheel, hwheel]
            // X = byte2 | ((byte3 & 0x0F) << 8)  (12-bit)
            // Y = (byte3 >> 4) | (byte4 << 4)    (12-bit)
            let x_raw = (data[2] as u16) | (((data[3] & 0x0F) as u16) << 8);
            let y_raw = ((data[3] >> 4) as u16) | ((data[4] as u16) << 4);

            // Sign extend 12-bit to i16
            let x = if x_raw & 0x800 != 0 {
                (x_raw | 0xF000) as i16
            } else {
                x_raw as i16
            };
            let y = if y_raw & 0x800 != 0 {
                (y_raw | 0xF000) as i16
            } else {
                y_raw as i16
            };

            // Scale to i8 range (divide by 4 for reasonable cursor speed)
            let dx = (x / 4).clamp(-127, 127) as i8;
            let dy = (y / 4).clamp(-127, 127) as i8;

            (
                data[1],
                dx,
                dy,
                data[5] as i8,  // Wheel at byte 5
                data[6] as i8,  // Horizontal wheel at byte 6
            )
        } else if data.len() >= 5 && data[0] != 0 && data[0] < 8 {
            // Standard format with report ID: [report_id, buttons, x, y, wheel]
            (
                data[1],
                data[2] as i8,
                data[3] as i8,
                data.get(4).map(|&w| w as i8).unwrap_or(0),
                data.get(5).map(|&w| w as i8).unwrap_or(0),
            )
        } else {
            // Standard boot mouse protocol: [buttons, x, y, wheel]
            (
                data[0],
                data[1] as i8,
                data[2] as i8,
                data.get(3).map(|&w| w as i8).unwrap_or(0),
                data.get(4).map(|&w| w as i8).unwrap_or(0),
            )
        };

        Some(MouseReport {
            buttons,
            dx,
            dy,
            wheel,
            hwheel,
        })
    }
}

/// Parsed keyboard report
#[derive(Debug, Clone, Default)]
pub struct KeyboardReport {
    /// Modifier keys (Ctrl, Shift, Alt, GUI)
    pub modifiers: KeyboardModifiers,
    /// Currently pressed keys (up to 6 keys in boot protocol)
    pub keys: Vec<u8>,
}

/// Keyboard modifier flags
#[derive(Debug, Clone, Copy, Default)]
pub struct KeyboardModifiers {
    pub left_ctrl: bool,
    pub left_shift: bool,
    pub left_alt: bool,
    pub left_gui: bool,
    pub right_ctrl: bool,
    pub right_shift: bool,
    pub right_alt: bool,
    pub right_gui: bool,
}

impl KeyboardModifiers {
    /// Parse modifier byte
    pub fn from_byte(byte: u8) -> Self {
        Self {
            left_ctrl: (byte & 0x01) != 0,
            left_shift: (byte & 0x02) != 0,
            left_alt: (byte & 0x04) != 0,
            left_gui: (byte & 0x08) != 0,
            right_ctrl: (byte & 0x10) != 0,
            right_shift: (byte & 0x20) != 0,
            right_alt: (byte & 0x40) != 0,
            right_gui: (byte & 0x80) != 0,
        }
    }

    /// Convert to byte
    pub fn to_byte(&self) -> u8 {
        let mut byte = 0u8;
        if self.left_ctrl { byte |= 0x01; }
        if self.left_shift { byte |= 0x02; }
        if self.left_alt { byte |= 0x04; }
        if self.left_gui { byte |= 0x08; }
        if self.right_ctrl { byte |= 0x10; }
        if self.right_shift { byte |= 0x20; }
        if self.right_alt { byte |= 0x40; }
        if self.right_gui { byte |= 0x80; }
        byte
    }

    /// Check if any modifier is pressed
    pub fn any_pressed(&self) -> bool {
        self.left_ctrl || self.left_shift || self.left_alt || self.left_gui ||
        self.right_ctrl || self.right_shift || self.right_alt || self.right_gui
    }

    /// Merge Apple keyboard extended modifier byte (byte 9 of 10-byte reports)
    /// Apple Magic Keyboard sends Command key in this byte instead of standard modifier byte
    /// Observed mapping:
    /// - 0x01 = Right Command (or Fn, needs verification)
    /// - 0x02 = Left Command
    /// - 0x04 = possibly other modifier
    pub fn merge_apple_extended(&mut self, extended_byte: u8) {
        // Based on observed behavior: byte 9 value 0x02 = Left Command pressed
        // This appears to be a different bit mapping than standard HID modifiers
        if (extended_byte & 0x02) != 0 {
            self.left_gui = true;
        }
        if (extended_byte & 0x01) != 0 {
            // Treat 0x01 as Right Command for now
            self.right_gui = true;
        }
    }
}

impl KeyboardReport {
    /// Parse a keyboard HID report (boot protocol format)
    /// Format: [modifiers, reserved, key1, key2, key3, key4, key5, key6]
    /// Or with report ID: [report_id, modifiers, reserved, key1, key2, key3, key4, key5, key6]
    /// Apple keyboards use 10-byte format with extended modifier in byte 9
    pub fn parse(data: &[u8]) -> Option<Self> {
        if data.len() < 8 {
            return None;
        }

        // Debug: always print raw keyboard data
        eprintln!("[DEBUG] KeyboardReport::parse raw data (len={}): {:02x?}", data.len(), data);

        // Check if first byte is a report ID (small number, typically 1-3)
        // Standard boot protocol has modifiers in byte 0 which can be 0x00-0xFF
        // But report IDs are typically 1, 2, or 3
        // Heuristic: if data is 9+ bytes and first byte is 1-3, likely has report ID
        let (modifiers_byte, key_start, key_end, extended_byte) = if data.len() >= 9 && data[0] >= 1 && data[0] <= 3 {
            // Has report ID prefix
            // Apple keyboards use 10-byte format: [report_id, modifiers, reserved, key1-key6, extended_modifier]
            let ext = if data.len() >= 10 { data[9] } else { 0 };
            eprintln!("[DEBUG] Detected report ID format: modifiers_byte=0x{:02x}, extended_byte=0x{:02x}", data[1], ext);
            (data[1], 3, 9.min(data.len()), ext)
        } else {
            // Standard boot protocol without report ID
            eprintln!("[DEBUG] Standard boot protocol format: modifiers_byte=0x{:02x}", data[0]);
            (data[0], 2, 8, 0)
        };

        let mut modifiers = KeyboardModifiers::from_byte(modifiers_byte);

        // Apple keyboards send Command key in byte 9 (extended modifier byte)
        // Observed: 0x02 = Left Command, 0x01 = Right Command (or possibly Fn)
        // Merge these into the modifiers
        if extended_byte != 0 {
            eprintln!("[DEBUG] Apple extended modifier byte: 0x{:02x}, merging into modifiers", extended_byte);
            modifiers.merge_apple_extended(extended_byte);
            eprintln!("[DEBUG] After merge: left_gui={}, right_gui={}", modifiers.left_gui, modifiers.right_gui);
        }

        let keys: Vec<u8> = data[key_start..key_end]
            .iter()
            .copied()
            .filter(|&k| k != 0)
            .collect();

        Some(KeyboardReport { modifiers, keys })
    }
}

/// USB HID usage codes to macOS virtual key codes mapping
/// Based on USB HID Usage Tables and macOS virtual key codes
pub fn hid_to_macos_keycode(hid_code: u8) -> Option<u16> {
    // USB HID keyboard usage codes to macOS virtual key codes
    // See: https://developer.apple.com/documentation/coregraphics/cgkeycode
    match hid_code {
        0x04 => Some(0x00), // A
        0x05 => Some(0x0B), // B
        0x06 => Some(0x08), // C
        0x07 => Some(0x02), // D
        0x08 => Some(0x0E), // E
        0x09 => Some(0x03), // F
        0x0A => Some(0x05), // G
        0x0B => Some(0x04), // H
        0x0C => Some(0x22), // I
        0x0D => Some(0x26), // J
        0x0E => Some(0x28), // K
        0x0F => Some(0x25), // L
        0x10 => Some(0x2E), // M
        0x11 => Some(0x2D), // N
        0x12 => Some(0x1F), // O
        0x13 => Some(0x23), // P
        0x14 => Some(0x0C), // Q
        0x15 => Some(0x0F), // R
        0x16 => Some(0x01), // S
        0x17 => Some(0x11), // T
        0x18 => Some(0x20), // U
        0x19 => Some(0x09), // V
        0x1A => Some(0x0D), // W
        0x1B => Some(0x07), // X
        0x1C => Some(0x10), // Y
        0x1D => Some(0x06), // Z
        0x1E => Some(0x12), // 1
        0x1F => Some(0x13), // 2
        0x20 => Some(0x14), // 3
        0x21 => Some(0x15), // 4
        0x22 => Some(0x17), // 5
        0x23 => Some(0x16), // 6
        0x24 => Some(0x1A), // 7
        0x25 => Some(0x1C), // 8
        0x26 => Some(0x19), // 9
        0x27 => Some(0x1D), // 0
        0x28 => Some(0x24), // Return
        0x29 => Some(0x35), // Escape
        0x2A => Some(0x33), // Backspace
        0x2B => Some(0x30), // Tab
        0x2C => Some(0x31), // Space
        0x2D => Some(0x1B), // -
        0x2E => Some(0x18), // =
        0x2F => Some(0x21), // [
        0x30 => Some(0x1E), // ]
        0x31 => Some(0x2A), // \
        0x33 => Some(0x29), // ;
        0x34 => Some(0x27), // '
        0x35 => Some(0x32), // `
        0x36 => Some(0x2B), // ,
        0x37 => Some(0x2F), // .
        0x38 => Some(0x2C), // /
        0x39 => Some(0x39), // Caps Lock
        0x3A => Some(0x7A), // F1
        0x3B => Some(0x78), // F2
        0x3C => Some(0x63), // F3
        0x3D => Some(0x76), // F4
        0x3E => Some(0x60), // F5
        0x3F => Some(0x61), // F6
        0x40 => Some(0x62), // F7
        0x41 => Some(0x64), // F8
        0x42 => Some(0x65), // F9
        0x43 => Some(0x6D), // F10
        0x44 => Some(0x67), // F11
        0x45 => Some(0x6F), // F12
        0x49 => Some(0x72), // Insert (Help on Mac)
        0x4A => Some(0x73), // Home
        0x4B => Some(0x74), // Page Up
        0x4C => Some(0x75), // Delete Forward
        0x4D => Some(0x77), // End
        0x4E => Some(0x79), // Page Down
        0x4F => Some(0x7C), // Right Arrow
        0x50 => Some(0x7B), // Left Arrow
        0x51 => Some(0x7D), // Down Arrow
        0x52 => Some(0x7E), // Up Arrow
        // Keypad
        0x53 => Some(0x47), // Num Lock / Clear
        0x54 => Some(0x4B), // Keypad /
        0x55 => Some(0x43), // Keypad *
        0x56 => Some(0x4E), // Keypad -
        0x57 => Some(0x45), // Keypad +
        0x58 => Some(0x4C), // Keypad Enter
        0x59 => Some(0x53), // Keypad 1
        0x5A => Some(0x54), // Keypad 2
        0x5B => Some(0x55), // Keypad 3
        0x5C => Some(0x56), // Keypad 4
        0x5D => Some(0x57), // Keypad 5
        0x5E => Some(0x58), // Keypad 6
        0x5F => Some(0x59), // Keypad 7
        0x60 => Some(0x5B), // Keypad 8
        0x61 => Some(0x5C), // Keypad 9
        0x62 => Some(0x52), // Keypad 0
        0x63 => Some(0x41), // Keypad .
        _ => None,
    }
}

/// Get the macOS modifier flags for CGEvent
pub fn modifiers_to_macos_flags(modifiers: &KeyboardModifiers) -> u64 {
    let mut flags: u64 = 0;

    // CGEventFlags values
    const ALPHA_SHIFT: u64 = 0x00010000; // Caps Lock
    const SHIFT: u64 = 0x00020000;
    const CONTROL: u64 = 0x00040000;
    const ALTERNATE: u64 = 0x00080000; // Option/Alt
    const COMMAND: u64 = 0x00100000;

    if modifiers.left_shift || modifiers.right_shift {
        flags |= SHIFT;
    }
    if modifiers.left_ctrl || modifiers.right_ctrl {
        flags |= CONTROL;
    }
    if modifiers.left_alt || modifiers.right_alt {
        flags |= ALTERNATE;
    }
    if modifiers.left_gui || modifiers.right_gui {
        flags |= COMMAND;
    }

    flags
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mouse_report_parse() {
        let data = [0x01, 0x05, 0xFB, 0x00]; // left button, dx=5, dy=-5, wheel=0
        let report = MouseReport::parse(&data).unwrap();
        assert_eq!(report.buttons, 0x01);
        assert_eq!(report.dx, 5);
        assert_eq!(report.dy, -5);
        assert_eq!(report.wheel, 0);
    }

    #[test]
    fn test_keyboard_report_parse() {
        let data = [0x02, 0x00, 0x04, 0x05, 0x00, 0x00, 0x00, 0x00]; // Shift + A + B
        let report = KeyboardReport::parse(&data).unwrap();
        assert!(report.modifiers.left_shift);
        assert_eq!(report.keys, vec![0x04, 0x05]); // A, B
    }

    #[test]
    fn test_modifiers() {
        let mods = KeyboardModifiers::from_byte(0x05);
        assert!(mods.left_ctrl);
        assert!(!mods.left_shift);
        assert!(mods.left_alt);
        assert_eq!(mods.to_byte(), 0x05);
    }

    #[test]
    fn test_hid_to_macos() {
        assert_eq!(hid_to_macos_keycode(0x04), Some(0x00)); // A
        assert_eq!(hid_to_macos_keycode(0x28), Some(0x24)); // Return
        assert_eq!(hid_to_macos_keycode(0xFF), None); // Unknown
    }
}
