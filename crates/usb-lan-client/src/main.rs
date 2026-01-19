//! USB-LAN Client
//!
//! Runs on macOS to connect to remote USB devices.

mod client;
mod input;

use anyhow::Result;
use clap::{Parser, Subcommand};
use tracing::info;
use tracing_subscriber::EnvFilter;
use usb_lan_core::config::Config;

#[derive(Parser, Debug)]
#[command(name = "usb-lan-client")]
#[command(about = "USB-LAN client - connect to remote USB devices")]
#[command(version)]
struct Args {
    #[command(subcommand)]
    command: Commands,

    /// Enable verbose logging
    #[arg(short, long, global = true)]
    verbose: bool,

    /// Path to config file
    #[arg(short, long, global = true)]
    config: Option<String>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// List available USB devices on the remote server
    List {
        /// Server hostname or IP address
        #[arg(short = 'H', long)]
        host: Option<String>,

        /// Server port
        #[arg(short, long)]
        port: Option<u16>,
    },

    /// Connect to a HID device and forward events to local system
    Hid {
        /// Server hostname or IP address
        #[arg(short = 'H', long)]
        host: Option<String>,

        /// Server port
        #[arg(short, long)]
        port: Option<u16>,

        /// Device to connect (format: bus:address, e.g., "1:3")
        #[arg(short, long)]
        device: Option<String>,

        /// Device vendor:product ID (e.g., "054c:036b"). Survives hotplug.
        #[arg(short = 'V', long)]
        vendor_product: Option<String>,

        /// Auto-connect to ALL HID devices on the server
        #[arg(short, long)]
        auto: bool,

        /// Disable auto-reconnection
        #[arg(long)]
        no_reconnect: bool,

        /// Reconnect delay in milliseconds
        #[arg(long)]
        reconnect_delay: Option<u64>,

        /// Maximum reconnect attempts (0 = infinite)
        #[arg(long)]
        max_reconnect: Option<u32>,

        /// Mouse sensitivity multiplier (default: 1.0)
        #[arg(long)]
        sensitivity: Option<f64>,

        /// Invert mouse Y axis
        #[arg(long)]
        invert_y: bool,
    },

    /// Create a default configuration file
    InitConfig,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    // Initialize logging
    let filter = if args.verbose {
        EnvFilter::new("debug")
    } else {
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"))
    };
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .init();

    // Load configuration
    let config = if let Some(path) = &args.config {
        Config::load_from(&std::path::PathBuf::from(path))?
    } else {
        Config::load().unwrap_or_default()
    };

    match args.command {
        Commands::List { host, port } => {
            let host = host
                .or(config.client.default_host.clone())
                .ok_or_else(|| anyhow::anyhow!("No host specified. Use --host or set default_host in config"))?;
            let port = port.unwrap_or(config.client.port);
            let addr = format!("{}:{}", host, port);

            info!("Connecting to {}...", addr);

            let devices = client::list_devices(&addr).await?;

            if devices.is_empty() {
                println!("No USB devices found on server.");
            } else {
                println!("USB devices on {}:", addr);
                println!();
                for device in devices {
                    let hid_marker = if device.is_hid() { " [HID]" } else { "" };
                    println!(
                        "  {}:{} - {:04x}:{:04x} - {} ({}){}",
                        device.bus,
                        device.address,
                        device.vendor_id,
                        device.product_id,
                        device.name,
                        device.device_class.name(),
                        hid_marker
                    );
                    if let Some(ref mfr) = device.manufacturer {
                        println!("          Manufacturer: {}", mfr);
                    }
                    if let Some(ref serial) = device.serial {
                        println!("          Serial: {}", serial);
                    }
                }
            }
        }

        Commands::Hid {
            host,
            port,
            device,
            vendor_product,
            auto,
            no_reconnect,
            reconnect_delay,
            max_reconnect,
            sensitivity,
            invert_y,
        } => {
            let host = host
                .or(config.client.default_host.clone())
                .ok_or_else(|| anyhow::anyhow!("No host specified. Use --host or set default_host in config"))?;
            let port = port.unwrap_or(config.client.port);
            let addr = format!("{}:{}", host, port);

            // Auto mode: connect to all HID devices
            if auto {
                info!("Auto mode: discovering all HID devices on {}...", addr);
                let devices = client::list_devices(&addr).await?;
                let hid_devices: Vec<_> = devices.into_iter().filter(|d| d.is_hid()).collect();

                if hid_devices.is_empty() {
                    anyhow::bail!("No HID devices found on server");
                }

                info!("Found {} HID device(s):", hid_devices.len());
                for dev in &hid_devices {
                    info!("  {:04x}:{:04x} - {} ({}:{})",
                        dev.vendor_id, dev.product_id, dev.name, dev.bus, dev.address);
                }

                // Connect to all HID devices using a single multiplexed connection
                // Build list of device selectors
                let selectors: Vec<_> = hid_devices.iter().map(|dev| {
                    client::DeviceSelector::VendorProduct {
                        vendor: dev.vendor_id,
                        product: dev.product_id,
                    }
                }).collect();

                let options = client::ConnectionOptions {
                    addr: addr.clone(),
                    device_selector: selectors.first().unwrap().clone(),
                    auto_reconnect: !no_reconnect && config.client.auto_reconnect,
                    reconnect_delay_ms: reconnect_delay.unwrap_or(config.client.reconnect_delay_ms),
                    max_reconnect_attempts: max_reconnect.unwrap_or(config.client.max_reconnect_attempts),
                    sensitivity: sensitivity.unwrap_or(config.client.mouse_sensitivity),
                    invert_y: invert_y || config.client.invert_mouse_y,
                };

                // For now, connect to all devices using multi-device mode
                client::connect_hid_multi(&addr, selectors, options).await?;
                return Ok(());
            }

            // Single device mode
            let device_selector = if let Some(vp) = vendor_product {
                let parts: Vec<&str> = vp.split(':').collect();
                if parts.len() != 2 {
                    anyhow::bail!("Invalid vendor:product format. Use hex IDs (e.g., 054c:036b)");
                }
                let vendor = u16::from_str_radix(parts[0], 16)
                    .map_err(|_| anyhow::anyhow!("Invalid vendor ID (use hex)"))?;
                let product = u16::from_str_radix(parts[1], 16)
                    .map_err(|_| anyhow::anyhow!("Invalid product ID (use hex)"))?;
                info!("Using vendor:product {:04x}:{:04x} (hotplug-safe)", vendor, product);
                client::DeviceSelector::VendorProduct { vendor, product }
            } else if let Some(device_str) = device.or(config.client.default_device.clone()) {
                let parts: Vec<&str> = device_str.split(':').collect();
                if parts.len() != 2 {
                    anyhow::bail!("Invalid device format. Use bus:address (e.g., 1:3)");
                }
                let bus: u8 = parts[0].parse().map_err(|_| anyhow::anyhow!("Invalid bus number"))?;
                let address: u8 = parts[1].parse().map_err(|_| anyhow::anyhow!("Invalid address"))?;
                client::DeviceSelector::BusAddress { bus, address }
            } else {
                anyhow::bail!("No device specified. Use --device, --vendor-product, or --auto");
            };

            info!("Connecting to {}...", addr);

            // Build connection options
            let options = client::ConnectionOptions {
                addr,
                device_selector,
                auto_reconnect: !no_reconnect && config.client.auto_reconnect,
                reconnect_delay_ms: reconnect_delay.unwrap_or(config.client.reconnect_delay_ms),
                max_reconnect_attempts: max_reconnect.unwrap_or(config.client.max_reconnect_attempts),
                sensitivity: sensitivity.unwrap_or(config.client.mouse_sensitivity),
                invert_y: invert_y || config.client.invert_mouse_y,
            };

            client::connect_hid_with_options(options).await?;
        }

        Commands::InitConfig => {
            let path = Config::create_default_config()?;
            println!("Created default config at: {}", path.display());
            println!("\nEdit this file to set your default server and device.");
        }
    }

    Ok(())
}
