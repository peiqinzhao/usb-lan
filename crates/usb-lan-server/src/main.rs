//! USB-LAN Server
//!
//! Runs on Raspberry Pi to expose USB devices over the network.

mod hotplug;
mod mdns;
mod server;
mod usb;

use anyhow::Result;
use clap::Parser;
use tracing::info;
use tracing_subscriber::EnvFilter;
use usb_lan_core::protocol::DEFAULT_PORT;

#[derive(Parser, Debug)]
#[command(name = "usb-lan-server")]
#[command(about = "USB-LAN server - expose USB devices over network")]
#[command(version)]
struct Args {
    /// Port to listen on
    #[arg(short, long, default_value_t = DEFAULT_PORT)]
    port: u16,

    /// Bind address
    #[arg(short, long, default_value = "0.0.0.0")]
    bind: String,

    /// Enable verbose logging
    #[arg(short, long)]
    verbose: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    // Initialize logging
    let filter = if args.verbose {
        EnvFilter::new("debug")
    } else {
        EnvFilter::new("info")
    };
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .init();

    info!("USB-LAN Server starting...");

    // List available USB devices
    let devices = usb::list_devices()?;
    info!("Found {} USB devices:", devices.len());
    for device in &devices {
        info!("  {}", device);
    }

    // Start mDNS advertising
    let mdns = match mdns::MdnsAdvertiser::new(args.port) {
        Ok(m) => {
            info!("mDNS discovery enabled");
            Some(m)
        }
        Err(e) => {
            tracing::warn!("Failed to start mDNS advertising: {}. Discovery disabled.", e);
            None
        }
    };

    // Start server
    let addr = format!("{}:{}", args.bind, args.port);
    info!("Starting server on {}", addr);

    server::run_server(&addr).await?;

    // Cleanup mDNS on shutdown
    if let Some(m) = mdns {
        m.shutdown();
    }

    Ok(())
}
