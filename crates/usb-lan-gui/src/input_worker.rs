//! Input worker for thread-safe HID report processing
//!
//! CGEventSource is !Send, so we need a dedicated thread for input injection.

use anyhow::Result;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use tracing::{debug, error, info};
use usb_lan_client::{InputDeviceType, InputInjector};

/// Commands sent to the input worker thread
pub enum InputCommand {
    /// Process a HID report with specified device type
    ProcessReport {
        data: Vec<u8>,
        device_type: InputDeviceType,
    },
    /// Process a HID report with auto-detection
    ProcessReportAuto { data: Vec<u8> },
    /// Update sensitivity
    SetSensitivity(f64),
    /// Update Y-axis inversion
    SetInvertY(bool),
    /// Release all keys/buttons
    ReleaseAll,
    /// Shutdown the worker
    Shutdown,
}

/// Input worker that runs InputInjector on a dedicated thread
pub struct InputWorker {
    sender: mpsc::Sender<InputCommand>,
    handle: Option<JoinHandle<()>>,
}

impl InputWorker {
    /// Spawn a new input worker with the given settings
    pub fn spawn(sensitivity: f64, invert_y: bool) -> Result<Self> {
        let (tx, rx) = mpsc::channel::<InputCommand>();

        let handle = thread::Builder::new()
            .name("input-worker".to_string())
            .spawn(move || {
                info!("Input worker thread started");

                // Create the injector on this thread
                let injector = match InputInjector::with_options(sensitivity, invert_y) {
                    Ok(inj) => inj,
                    Err(e) => {
                        error!("Failed to create InputInjector: {}", e);
                        return;
                    }
                };

                Self::run_loop(rx, injector);

                info!("Input worker thread exiting");
            })?;

        Ok(Self {
            sender: tx,
            handle: Some(handle),
        })
    }

    /// Run the input processing loop
    fn run_loop(rx: mpsc::Receiver<InputCommand>, mut injector: InputInjector) {
        loop {
            match rx.recv() {
                Ok(InputCommand::ProcessReport { data, device_type }) => {
                    if let Err(e) = injector.process_hid_report_typed(&data, device_type) {
                        error!("Failed to process HID report: {}", e);
                    }
                }
                Ok(InputCommand::ProcessReportAuto { data }) => {
                    if let Err(e) = injector.process_hid_report(&data) {
                        error!("Failed to process HID report: {}", e);
                    }
                }
                Ok(InputCommand::SetSensitivity(sens)) => {
                    debug!("Setting sensitivity to {}", sens);
                    injector.set_sensitivity(sens);
                }
                Ok(InputCommand::SetInvertY(invert)) => {
                    debug!("Setting invert_y to {}", invert);
                    injector.set_invert_y(invert);
                }
                Ok(InputCommand::ReleaseAll) => {
                    if let Err(e) = injector.release_all() {
                        error!("Failed to release all: {}", e);
                    }
                }
                Ok(InputCommand::Shutdown) => {
                    debug!("Shutdown command received");
                    // Release all before exiting
                    let _ = injector.release_all();
                    break;
                }
                Err(_) => {
                    // Sender dropped, exit
                    debug!("Input worker channel closed");
                    break;
                }
            }
        }
    }

    /// Process a HID report with specified device type
    pub fn process_report(&self, data: Vec<u8>, device_type: InputDeviceType) {
        let _ = self
            .sender
            .send(InputCommand::ProcessReport { data, device_type });
    }

    /// Process a HID report with auto-detection
    pub fn process_report_auto(&self, data: Vec<u8>) {
        let _ = self.sender.send(InputCommand::ProcessReportAuto { data });
    }

    /// Set mouse sensitivity
    pub fn set_sensitivity(&self, sensitivity: f64) {
        let _ = self.sender.send(InputCommand::SetSensitivity(sensitivity));
    }

    /// Set Y-axis inversion
    pub fn set_invert_y(&self, invert_y: bool) {
        let _ = self.sender.send(InputCommand::SetInvertY(invert_y));
    }

    /// Release all keys and buttons
    pub fn release_all(&self) {
        let _ = self.sender.send(InputCommand::ReleaseAll);
    }

    /// Shutdown the worker (blocks until thread exits)
    pub fn shutdown(mut self) {
        let _ = self.sender.send(InputCommand::Shutdown);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for InputWorker {
    fn drop(&mut self) {
        // Send shutdown and wait for thread
        let _ = self.sender.send(InputCommand::Shutdown);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
