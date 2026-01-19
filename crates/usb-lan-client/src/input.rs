//! macOS input injection using CGEvent API
//!
//! This module handles converting HID reports to native macOS input events.

use anyhow::Result;
use tracing::{debug, info, trace, warn};
use usb_lan_core::hid::{hid_to_macos_keycode, KeyboardModifiers, KeyboardReport, MouseReport};

#[cfg(target_os = "macos")]
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTapLocation, CGEventType, CGMouseButton,
};
#[cfg(target_os = "macos")]
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
#[cfg(target_os = "macos")]
use core_graphics::geometry::CGPoint;

// FFI for scroll wheel events
#[cfg(target_os = "macos")]
mod scroll_ffi {
    use std::ffi::c_void;

    /// CGScrollEventUnit - specifies the unit type for scroll events
    #[repr(u32)]
    #[allow(dead_code)]
    pub enum CGScrollEventUnit {
        Pixel = 0,
        Line = 1,
    }

    // Opaque types for FFI
    pub type CGEventRef = *mut c_void;
    pub type CGEventSourceRef = *const c_void;

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        /// Create a scroll wheel event (variadic, but we call with fixed args)
        pub fn CGEventCreateScrollWheelEvent(
            source: CGEventSourceRef,
            units: CGScrollEventUnit,
            wheel_count: u32,
            wheel1: i32,
            ...
        ) -> CGEventRef;

        /// Post an event to the event stream
        pub fn CGEventPost(tap: u32, event: CGEventRef);

        /// Release a CGEvent
        pub fn CFRelease(cf: *const c_void);
    }
}

/// HID device type for input processing
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputDeviceType {
    Mouse,
    Keyboard,
    Unknown,
}

/// Input injector that converts HID reports to native input events
pub struct InputInjector {
    /// Current mouse position
    mouse_x: f64,
    mouse_y: f64,
    /// Current mouse button state (for tracking press/release)
    mouse_buttons: u8,
    /// Current keyboard state (pressed keys)
    pressed_keys: Vec<u8>,
    /// Current keyboard modifiers
    current_modifiers: KeyboardModifiers,
    /// Screen dimensions for bounds checking
    screen_width: f64,
    screen_height: f64,
    /// Mouse sensitivity multiplier
    sensitivity: f64,
    /// Invert Y axis
    invert_y: bool,
    #[cfg(target_os = "macos")]
    event_source: CGEventSource,
}

impl InputInjector {
    /// Create a new input injector
    pub fn new() -> Result<Self> {
        Self::with_options(1.0, false)
    }

    /// Create a new input injector with options
    pub fn with_options(sensitivity: f64, invert_y: bool) -> Result<Self> {
        #[cfg(target_os = "macos")]
        let event_source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
            .map_err(|()| anyhow::anyhow!("Failed to create CGEventSource"))?;

        // Get screen dimensions
        let (width, height) = Self::get_screen_dimensions()?;

        Ok(Self {
            mouse_x: width / 2.0,
            mouse_y: height / 2.0,
            mouse_buttons: 0,
            pressed_keys: Vec::new(),
            current_modifiers: KeyboardModifiers::default(),
            screen_width: width,
            screen_height: height,
            sensitivity,
            invert_y,
            #[cfg(target_os = "macos")]
            event_source,
        })
    }

    /// Set mouse sensitivity multiplier at runtime
    pub fn set_sensitivity(&mut self, sensitivity: f64) {
        self.sensitivity = sensitivity;
    }

    /// Set Y-axis inversion at runtime
    pub fn set_invert_y(&mut self, invert_y: bool) {
        self.invert_y = invert_y;
    }

    /// Get current sensitivity
    pub fn sensitivity(&self) -> f64 {
        self.sensitivity
    }

    /// Get current invert_y setting
    pub fn invert_y(&self) -> bool {
        self.invert_y
    }

    /// Get screen dimensions
    #[cfg(target_os = "macos")]
    fn get_screen_dimensions() -> Result<(f64, f64)> {
        use core_graphics::display::CGDisplay;

        let main_display = CGDisplay::main();
        let bounds = main_display.bounds();
        Ok((bounds.size.width, bounds.size.height))
    }

    #[cfg(not(target_os = "macos"))]
    fn get_screen_dimensions() -> Result<(f64, f64)> {
        // Default screen size for non-macOS
        Ok((1920.0, 1080.0))
    }

    /// Detect device type from HID report data
    pub fn detect_device_type(data: &[u8]) -> InputDeviceType {
        if data.len() >= 8 {
            // Keyboard boot protocol is exactly 8 bytes
            // First byte is modifiers, second is reserved (usually 0)
            if data[1] == 0 {
                // Check if remaining bytes look like key codes (0-255, typically < 0x70)
                let looks_like_keyboard = data[2..8].iter().all(|&k| k < 0xE8);
                if looks_like_keyboard {
                    return InputDeviceType::Keyboard;
                }
            }
        }

        if data.len() >= 3 && data.len() <= 7 {
            // Mouse reports are typically 3-6 bytes
            return InputDeviceType::Mouse;
        }

        InputDeviceType::Unknown
    }

    /// Process a HID report and inject corresponding input events (auto-detect type)
    pub fn process_hid_report(&mut self, data: &[u8]) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }

        // Auto-detect device type
        let device_type = Self::detect_device_type(data);

        match device_type {
            InputDeviceType::Mouse => self.process_mouse_report(data),
            InputDeviceType::Keyboard => self.process_keyboard_report(data),
            InputDeviceType::Unknown => {
                debug!("Unknown HID report format ({} bytes): {:02x?}", data.len(), data);
                Ok(())
            }
        }
    }

    /// Process a mouse HID report
    pub fn process_mouse_report(&mut self, data: &[u8]) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }

        if let Some(report) = MouseReport::parse(data) {
            trace!(
                "Mouse report: buttons={:02x}, dx={}, dy={}, wheel={}",
                report.buttons, report.dx, report.dy, report.wheel
            );
            self.handle_mouse_report(&report)?;
        } else {
            debug!("Failed to parse mouse report: {:02x?}", data);
        }

        Ok(())
    }

    /// Process a keyboard HID report
    pub fn process_keyboard_report(&mut self, data: &[u8]) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }

        if let Some(report) = KeyboardReport::parse(data) {
            // Log extended info including GUI (Command) keys
            if report.modifiers.left_gui || report.modifiers.right_gui {
                debug!(
                    "Keyboard report with COMMAND: modifiers={:02x}, left_gui={}, right_gui={}, keys={:02x?}, raw={:02x?}",
                    report.modifiers.to_byte(), report.modifiers.left_gui, report.modifiers.right_gui, report.keys, data
                );
            } else {
                trace!(
                    "Keyboard report: modifiers={:02x}, keys={:02x?}",
                    report.modifiers.to_byte(), report.keys
                );
            }
            self.handle_keyboard_report(&report)?;
        } else {
            debug!("Failed to parse keyboard report: {:02x?}", data);
        }

        Ok(())
    }

    /// Process a HID report with known device type
    pub fn process_hid_report_typed(&mut self, data: &[u8], device_type: InputDeviceType) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }

        match device_type {
            InputDeviceType::Mouse => {
                if let Some(report) = MouseReport::parse(data) {
                    self.handle_mouse_report(&report)?;
                }
            }
            InputDeviceType::Keyboard => {
                if let Some(report) = KeyboardReport::parse(data) {
                    self.handle_keyboard_report(&report)?;
                }
            }
            InputDeviceType::Unknown => {
                // Try auto-detection
                self.process_hid_report(data)?;
            }
        }

        Ok(())
    }

    /// Handle a mouse HID report
    fn handle_mouse_report(&mut self, report: &MouseReport) -> Result<()> {
        // Apply sensitivity and inversion
        let dx = (report.dx as f64 * self.sensitivity) as i8;
        let dy = if self.invert_y {
            (-(report.dy as f64) * self.sensitivity) as i8
        } else {
            (report.dy as f64 * self.sensitivity) as i8
        };

        // Update mouse position
        self.mouse_x = (self.mouse_x + dx as f64).clamp(0.0, self.screen_width - 1.0);
        self.mouse_y = (self.mouse_y + dy as f64).clamp(0.0, self.screen_height - 1.0);

        // Determine button state changes
        let prev_buttons = self.mouse_buttons;
        self.mouse_buttons = report.buttons;

        let left_pressed = (report.buttons & 0x01) != 0;
        let right_pressed = (report.buttons & 0x02) != 0;
        let middle_pressed = (report.buttons & 0x04) != 0;

        let prev_left = (prev_buttons & 0x01) != 0;
        let prev_right = (prev_buttons & 0x02) != 0;
        let prev_middle = (prev_buttons & 0x04) != 0;

        #[cfg(target_os = "macos")]
        {
            let point = CGPoint::new(self.mouse_x, self.mouse_y);

            // Handle button state changes
            if left_pressed != prev_left {
                self.inject_mouse_button(CGMouseButton::Left, left_pressed, point)?;
            } else if right_pressed != prev_right {
                self.inject_mouse_button(CGMouseButton::Right, right_pressed, point)?;
            } else if middle_pressed != prev_middle {
                self.inject_mouse_button(CGMouseButton::Center, middle_pressed, point)?;
            } else if dx != 0 || dy != 0 {
                // Mouse move
                let event_type = if left_pressed {
                    CGEventType::LeftMouseDragged
                } else if right_pressed {
                    CGEventType::RightMouseDragged
                } else {
                    CGEventType::MouseMoved
                };

                self.inject_mouse_move(event_type, point)?;
            }

            // Handle scroll wheel
            if report.wheel != 0 {
                self.inject_scroll(report.wheel, 0)?;
            }

            // Handle horizontal scroll
            if report.hwheel != 0 {
                self.inject_scroll(0, report.hwheel)?;
            }
        }

        #[cfg(not(target_os = "macos"))]
        {
            debug!(
                "Mouse event (non-macOS): pos=({}, {}), buttons={:02x}, wheel={}",
                self.mouse_x, self.mouse_y, report.buttons, report.wheel
            );
        }

        Ok(())
    }

    /// Handle a keyboard HID report
    fn handle_keyboard_report(&mut self, report: &KeyboardReport) -> Result<()> {
        // Debug: print if Command modifier is detected
        if report.modifiers.left_gui || report.modifiers.right_gui {
            eprintln!("[DEBUG] handle_keyboard_report: Command detected! left_gui={}, right_gui={}, keys={:?}",
                report.modifiers.left_gui, report.modifiers.right_gui, report.keys);
        }

        // Find keys that were released
        let released_keys: Vec<u8> = self.pressed_keys
            .iter()
            .copied()
            .filter(|k| !report.keys.contains(k))
            .collect();

        // Find keys that were pressed
        let pressed_keys: Vec<u8> = report.keys
            .iter()
            .copied()
            .filter(|k| !self.pressed_keys.contains(k))
            .collect();

        // Handle modifier changes FIRST and update state immediately
        // This ensures inject_key sees the correct modifiers
        self.handle_modifier_changes(&report.modifiers)?;
        self.current_modifiers = report.modifiers;

        // Debug: confirm current_modifiers after assignment
        if self.current_modifiers.left_gui || self.current_modifiers.right_gui {
            eprintln!("[DEBUG] current_modifiers now has Command: left_gui={}, right_gui={}",
                self.current_modifiers.left_gui, self.current_modifiers.right_gui);
        }

        // Handle key releases
        for key in released_keys {
            self.inject_key(key, false)?;
        }

        // Handle key presses
        for key in &pressed_keys {
            self.inject_key(*key, true)?;
        }

        // Update key state
        self.pressed_keys = report.keys.clone();

        Ok(())
    }

    /// Handle modifier key changes
    #[cfg(target_os = "macos")]
    fn handle_modifier_changes(&mut self, new_modifiers: &KeyboardModifiers) -> Result<()> {
        use usb_lan_core::hid::modifiers_to_macos_flags;

        // Only send modifier event if modifiers changed
        if self.current_modifiers.to_byte() != new_modifiers.to_byte() {
            let flags = modifiers_to_macos_flags(new_modifiers);
            self.inject_modifier_flags(flags)?;
        }

        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    fn handle_modifier_changes(&mut self, _new_modifiers: &KeyboardModifiers) -> Result<()> {
        Ok(())
    }

    /// Inject a mouse move event
    #[cfg(target_os = "macos")]
    fn inject_mouse_move(&self, event_type: CGEventType, point: CGPoint) -> Result<()> {
        let event = CGEvent::new_mouse_event(
            self.event_source.clone(),
            event_type,
            point,
            CGMouseButton::Left, // Button parameter is ignored for move events
        )
        .map_err(|()| anyhow::anyhow!("Failed to create mouse move event"))?;

        event.post(CGEventTapLocation::HID);
        Ok(())
    }

    /// Inject a mouse button event
    #[cfg(target_os = "macos")]
    fn inject_mouse_button(
        &self,
        button: CGMouseButton,
        pressed: bool,
        point: CGPoint,
    ) -> Result<()> {
        let event_type = match (button, pressed) {
            (CGMouseButton::Left, true) => CGEventType::LeftMouseDown,
            (CGMouseButton::Left, false) => CGEventType::LeftMouseUp,
            (CGMouseButton::Right, true) => CGEventType::RightMouseDown,
            (CGMouseButton::Right, false) => CGEventType::RightMouseUp,
            (CGMouseButton::Center, true) => CGEventType::OtherMouseDown,
            (CGMouseButton::Center, false) => CGEventType::OtherMouseUp,
        };

        let event = CGEvent::new_mouse_event(self.event_source.clone(), event_type, point, button)
            .map_err(|()| anyhow::anyhow!("Failed to create mouse button event"))?;

        event.post(CGEventTapLocation::HID);
        Ok(())
    }

    /// Inject a scroll wheel event using raw FFI
    #[cfg(target_os = "macos")]
    fn inject_scroll(&self, vertical: i8, horizontal: i8) -> Result<()> {
        use scroll_ffi::*;

        // Use null source (uses default event source)
        let source_ptr: CGEventSourceRef = std::ptr::null();

        // CGEventTapLocation::HID = 0
        const HID_TAP: u32 = 0;

        // Multiply scroll values to increase speed (HID reports small deltas)
        const SCROLL_MULTIPLIER: i32 = 5;
        let v = (vertical as i32) * SCROLL_MULTIPLIER;
        let h = (horizontal as i32) * SCROLL_MULTIPLIER;

        unsafe {
            if vertical != 0 && horizontal != 0 {
                // Both vertical and horizontal - need two wheels
                let event = CGEventCreateScrollWheelEvent(
                    source_ptr,
                    CGScrollEventUnit::Line,
                    2,  // wheel count
                    v,
                    h,
                );
                if !event.is_null() {
                    CGEventPost(HID_TAP, event);
                    CFRelease(event);
                    trace!("Scroll: v={}, h={}", v, h);
                }
            } else if vertical != 0 {
                // Just vertical scroll
                let event = CGEventCreateScrollWheelEvent(
                    source_ptr,
                    CGScrollEventUnit::Line,
                    1,  // wheel count
                    v,
                );
                if !event.is_null() {
                    CGEventPost(HID_TAP, event);
                    CFRelease(event);
                    trace!("Scroll: v={}", v);
                }
            } else if horizontal != 0 {
                // Just horizontal scroll
                let event = CGEventCreateScrollWheelEvent(
                    source_ptr,
                    CGScrollEventUnit::Line,
                    2,  // wheel count
                    0,  // no vertical
                    h,
                );
                if !event.is_null() {
                    CGEventPost(HID_TAP, event);
                    CFRelease(event);
                    trace!("Scroll: h={}", h);
                }
            }
        }

        Ok(())
    }

    /// Inject a keyboard event
    #[cfg(target_os = "macos")]
    fn inject_key(&self, hid_code: u8, pressed: bool) -> Result<()> {
        use usb_lan_core::hid::modifiers_to_macos_flags;

        // Special handling for Caps Lock (HID code 0x39)
        // macOS requires using FlagsChanged event with NX_ALPHASHIFTMASK to toggle Caps Lock
        if hid_code == 0x39 {
            return self.inject_caps_lock(pressed);
        }

        let Some(keycode) = hid_to_macos_keycode(hid_code) else {
            warn!("Unknown HID keycode: 0x{:02x}", hid_code);
            return Ok(());
        };

        let event = CGEvent::new_keyboard_event(
            self.event_source.clone(),
            keycode,
            pressed,
        )
        .map_err(|()| anyhow::anyhow!("Failed to create keyboard event"))?;

        // Set modifier flags on the key event so Shift+4 produces $, etc.
        let flags = modifiers_to_macos_flags(&self.current_modifiers);

        // Debug: show what flags are being applied
        if flags != 0 {
            eprintln!("[DEBUG] inject_key: hid=0x{:02x}, applying flags=0x{:x} (Command={}, Shift={}, Ctrl={}, Alt={})",
                hid_code, flags,
                self.current_modifiers.left_gui || self.current_modifiers.right_gui,
                self.current_modifiers.left_shift || self.current_modifiers.right_shift,
                self.current_modifiers.left_ctrl || self.current_modifiers.right_ctrl,
                self.current_modifiers.left_alt || self.current_modifiers.right_alt);
        }

        event.set_flags(CGEventFlags::from_bits_truncate(flags));

        event.post(CGEventTapLocation::HID);
        debug!("Injected key: hid=0x{:02x} mac=0x{:02x} pressed={} flags=0x{:x}", hid_code, keycode, pressed, flags);

        Ok(())
    }

    /// Special handling for Caps Lock on macOS
    /// Caps Lock requires a FlagsChanged event with the alpha shift flag
    #[cfg(target_os = "macos")]
    fn inject_caps_lock(&self, pressed: bool) -> Result<()> {
        const CAPS_LOCK_KEYCODE: u16 = 0x39; // 57 decimal
        const NX_ALPHASHIFTMASK: u64 = 0x00010000;

        let event = CGEvent::new_keyboard_event(
            self.event_source.clone(),
            CAPS_LOCK_KEYCODE,
            pressed,
        )
        .map_err(|()| anyhow::anyhow!("Failed to create caps lock event"))?;

        // Set it as a FlagsChanged event with alpha shift flag
        event.set_type(CGEventType::FlagsChanged);
        if pressed {
            event.set_flags(CGEventFlags::from_bits_truncate(NX_ALPHASHIFTMASK));
        } else {
            event.set_flags(CGEventFlags::empty());
        }

        event.post(CGEventTapLocation::HID);
        debug!("Injected Caps Lock: pressed={}", pressed);

        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    fn inject_key(&self, hid_code: u8, pressed: bool) -> Result<()> {
        debug!("Keyboard event (non-macOS): hid_code=0x{:02x}, pressed={}", hid_code, pressed);
        Ok(())
    }

    /// Inject modifier flags change
    #[cfg(target_os = "macos")]
    fn inject_modifier_flags(&self, flags: u64) -> Result<()> {
        eprintln!("[DEBUG] inject_modifier_flags called with flags=0x{:x}", flags);

        let event = CGEvent::new_keyboard_event(
            self.event_source.clone(),
            0, // No specific key
            true,
        )
        .map_err(|()| anyhow::anyhow!("Failed to create modifier event"))?;

        event.set_flags(CGEventFlags::from_bits_truncate(flags));
        event.set_type(CGEventType::FlagsChanged);
        event.post(CGEventTapLocation::HID);

        eprintln!("[DEBUG] Posted FlagsChanged event with flags=0x{:x}", flags);
        Ok(())
    }

    /// Release all pressed keys (useful for cleanup)
    pub fn release_all(&mut self) -> Result<()> {
        // Release all pressed keys
        for key in self.pressed_keys.clone() {
            self.inject_key(key, false)?;
        }
        self.pressed_keys.clear();

        // Release all modifiers
        if self.current_modifiers.any_pressed() {
            #[cfg(target_os = "macos")]
            self.inject_modifier_flags(0)?;
            self.current_modifiers = KeyboardModifiers::default();
        }

        // Release mouse buttons
        if self.mouse_buttons != 0 {
            #[cfg(target_os = "macos")]
            {
                let point = CGPoint::new(self.mouse_x, self.mouse_y);
                if (self.mouse_buttons & 0x01) != 0 {
                    self.inject_mouse_button(CGMouseButton::Left, false, point)?;
                }
                if (self.mouse_buttons & 0x02) != 0 {
                    self.inject_mouse_button(CGMouseButton::Right, false, point)?;
                }
                if (self.mouse_buttons & 0x04) != 0 {
                    self.inject_mouse_button(CGMouseButton::Center, false, point)?;
                }
            }
            self.mouse_buttons = 0;
        }

        Ok(())
    }
}

impl Drop for InputInjector {
    fn drop(&mut self) {
        // Release all keys when the injector is dropped
        let _ = self.release_all();
    }
}
