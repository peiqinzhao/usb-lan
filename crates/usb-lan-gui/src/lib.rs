//! USB-LAN GUI Library
//!
//! Tauri application for the USB-LAN client.

pub mod commands;
pub mod discovery;
pub mod events;
pub mod input_worker;
pub mod state;
pub mod tray;

use std::sync::Arc;
use tauri::{Manager, RunEvent, WindowEvent};

use crate::state::{get_hide_on_close, AppState};

/// Run the Tauri application
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive("usb_lan_gui=debug".parse().unwrap())
                .add_directive("usb_lan_client=debug".parse().unwrap()),
        )
        .init();

    tracing::info!("Starting USB-LAN GUI");

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // This callback is called when a second instance is launched
            // Bring the existing window to the foreground
            tracing::info!("Second instance detected, focusing existing window");
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .setup(|app| {
            // Initialize app state
            let state = Arc::new(AppState::new());
            app.manage(state);

            // Set up system tray
            if let Err(e) = tray::setup_tray(app.handle()) {
                tracing::error!("Failed to setup tray: {}", e);
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_devices,
            commands::test_connection,
            commands::get_connection_status,
            commands::get_settings,
            commands::get_discovered_servers,
            commands::update_settings,
            commands::update_mouse_settings,
            commands::connect_device,
            commands::connect_device_by_id,
            commands::disconnect_device,
            commands::start_auto_connect,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        match event {
            RunEvent::WindowEvent { label, event, .. } => {
                if label == "main" {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        // Check hide_on_close setting (sync access via atomic)
                        if get_hide_on_close() {
                            // Prevent the window from closing, hide it instead
                            api.prevent_close();
                            if let Some(window) = app_handle.get_webview_window("main") {
                                let _ = window.hide();
                                tracing::debug!("Window hidden to tray");
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    });
}
