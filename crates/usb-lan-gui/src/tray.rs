//! System tray integration

use std::sync::Arc;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager,
};
use tracing::{debug, info};

use crate::state::{AppState, ConnectionStatus};

/// Menu item IDs
mod menu_id {
    pub const SHOW: &str = "show";
    pub const CONNECT: &str = "connect";
    pub const DISCONNECT: &str = "disconnect";
    pub const AUTO_CONNECT: &str = "auto_connect";
    pub const QUIT: &str = "quit";
}

/// Build and set up the system tray
pub fn setup_tray(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let show = MenuItem::with_id(app, menu_id::SHOW, "Show Window", true, None::<&str>)?;
    let connect = MenuItem::with_id(app, menu_id::CONNECT, "Connect", true, None::<&str>)?;
    let disconnect = MenuItem::with_id(app, menu_id::DISCONNECT, "Disconnect", false, None::<&str>)?;
    let auto_connect =
        MenuItem::with_id(app, menu_id::AUTO_CONNECT, "Auto-Connect All", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, menu_id::QUIT, "Quit", true, None::<&str>)?;

    let menu = Menu::with_items(app, &[&show, &connect, &disconnect, &auto_connect, &quit])?;

    let _tray = TrayIconBuilder::new()
        .icon(app.default_window_icon().cloned().unwrap())
        .icon_as_template(true)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip("USB-LAN")
        .on_menu_event(move |app, event| {
            handle_menu_event(app, event.id.as_ref());
        })
        .on_tray_icon_event(|tray, event| {
            debug!("Tray icon event: {:?}", event);
            match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } => {
                    debug!("Tray icon left-clicked");
                    let app = tray.app_handle();
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }
                TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => {
                    debug!("Tray icon double-clicked");
                    let app = tray.app_handle();
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }
                _ => {}
            }
        })
        .build(app)?;

    info!("System tray initialized");
    Ok(())
}

/// Handle tray menu events
fn handle_menu_event(app: &AppHandle, id: &str) {
    debug!("Tray menu event: {}", id);

    match id {
        menu_id::SHOW => {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
            }
        }
        menu_id::CONNECT => {
            // Trigger connect via frontend
            let _ = app.emit("tray-connect", ());
        }
        menu_id::DISCONNECT => {
            // Trigger disconnect via frontend
            let _ = app.emit("tray-disconnect", ());
        }
        menu_id::AUTO_CONNECT => {
            // Trigger auto-connect via frontend
            let _ = app.emit("tray-auto-connect", ());
        }
        menu_id::QUIT => {
            info!("Quit requested from tray");
            app.exit(0);
        }
        _ => {}
    }
}

/// Update tray menu items based on connection status
pub async fn update_tray_status(_app: &AppHandle, state: &Arc<AppState>) {
    let status = state.get_status().await;
    let _is_connected = matches!(status, ConnectionStatus::Connected { .. });

    // Update menu item enabled states
    // Note: Tauri 2 doesn't have direct menu item access, so we'd need to rebuild
    // For now, just update the tooltip
    let tooltip = match &status {
        ConnectionStatus::Disconnected => "USB-LAN - Disconnected".to_string(),
        ConnectionStatus::Connecting { device } => format!("USB-LAN - Connecting to {}", device),
        ConnectionStatus::Connected { device, device_type } => {
            format!("USB-LAN - Connected: {} ({})", device, device_type)
        }
        ConnectionStatus::Reconnecting { device, attempt } => {
            format!("USB-LAN - Reconnecting to {} (attempt {})", device, attempt)
        }
        ConnectionStatus::Error { message } => format!("USB-LAN - Error: {}", message),
    };

    debug!("Updating tray tooltip: {}", tooltip);
    // Note: Updating tooltip at runtime requires storing TrayIcon handle
}
