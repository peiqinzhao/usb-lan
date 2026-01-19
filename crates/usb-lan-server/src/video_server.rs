//! Video streaming server
//!
//! Handles video streaming connections on a dedicated port (7879)
//! to avoid blocking HID traffic.

use anyhow::Result;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tracing::{debug, error, info, warn};

use usb_lan_core::video::{
    VideoDeviceInfo, VideoFormat, VideoFrame, VideoMessage, VideoRequest, VideoResponse,
    VideoStreamConfig, VIDEO_PORT,
};

use crate::video::{list_video_devices, VideoCapturer};

/// Video streaming server state
pub struct VideoServer {
    /// Currently active capturer (if any)
    capturer: Arc<Mutex<Option<VideoCapturer>>>,
    /// Flag to signal streaming should stop
    stop_flag: Arc<AtomicBool>,
}

impl VideoServer {
    pub fn new() -> Self {
        Self {
            capturer: Arc::new(Mutex::new(None)),
            stop_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Run the video server
    pub async fn run(&self, bind_addr: &str) -> Result<()> {
        let addr = format!("{}:{}", bind_addr, VIDEO_PORT);
        let listener = TcpListener::bind(&addr).await?;
        info!("Video server listening on {}", addr);

        loop {
            let (socket, peer_addr) = listener.accept().await?;
            info!("Video client connected: {}", peer_addr);

            let capturer = Arc::clone(&self.capturer);
            let stop_flag = Arc::clone(&self.stop_flag);

            tokio::spawn(async move {
                if let Err(e) = handle_video_client(socket, capturer, stop_flag).await {
                    error!("Video client {} error: {}", peer_addr, e);
                }
                info!("Video client {} disconnected", peer_addr);
            });
        }
    }
}

/// Handle a single video client connection
async fn handle_video_client(
    mut socket: TcpStream,
    capturer: Arc<Mutex<Option<VideoCapturer>>>,
    stop_flag: Arc<AtomicBool>,
) -> Result<()> {
    loop {
        // Read message length
        let mut len_buf = [0u8; 4];
        if socket.read_exact(&mut len_buf).await.is_err() {
            break;
        }
        let len = u32::from_be_bytes(len_buf) as usize;

        if len > 1024 * 1024 {
            error!("Message too large: {}", len);
            break;
        }

        // Read message payload
        let mut data = vec![0u8; len];
        socket.read_exact(&mut data).await?;

        // Decode and handle message
        let message = match VideoMessage::decode(&data) {
            Ok(m) => m,
            Err(e) => {
                warn!("Failed to decode video message: {}", e);
                continue;
            }
        };

        match message {
            VideoMessage::Request(VideoRequest::ListDevices) => {
                let devices = list_video_devices().unwrap_or_default();
                let response = VideoMessage::Response(VideoResponse::DeviceList(devices));
                let encoded = response.encode();
                socket.write_all(&encoded).await?;
            }

            VideoMessage::Request(VideoRequest::StartStream(config)) => {
                info!("Starting video stream: {:?}", config);

                // Stop any existing stream
                stop_flag.store(true, Ordering::SeqCst);
                {
                    let mut cap = capturer.lock().await;
                    *cap = None;
                }
                stop_flag.store(false, Ordering::SeqCst);

                // Create new capturer
                match VideoCapturer::new(config.clone()) {
                    Ok(mut cap) => {
                        if let Err(e) = cap.start() {
                            let response = VideoMessage::Response(VideoResponse::Error(
                                format!("Failed to start capture: {}", e),
                            ));
                            let encoded = response.encode();
                            socket.write_all(&encoded).await?;
                            continue;
                        }

                        let width = cap.width();
                        let height = cap.height();
                        let format = cap.format();

                        // Send stream started response
                        let response = VideoMessage::Response(VideoResponse::StreamStarted {
                            width,
                            height,
                            fps: config.fps,
                            format,
                        });
                        let encoded = response.encode();
                        socket.write_all(&encoded).await?;

                        // Store capturer
                        {
                            let mut cap_lock = capturer.lock().await;
                            *cap_lock = Some(cap);
                        }

                        // Start streaming frames
                        stream_frames(&mut socket, &capturer, &stop_flag).await?;
                    }
                    Err(e) => {
                        let response = VideoMessage::Response(VideoResponse::Error(
                            format!("Failed to open device: {}", e),
                        ));
                        let encoded = response.encode();
                        socket.write_all(&encoded).await?;
                    }
                }
            }

            VideoMessage::Request(VideoRequest::StopStream) => {
                stop_flag.store(true, Ordering::SeqCst);
                {
                    let mut cap = capturer.lock().await;
                    *cap = None;
                }
                stop_flag.store(false, Ordering::SeqCst);

                let response = VideoMessage::Response(VideoResponse::StreamStopped);
                let encoded = response.encode();
                socket.write_all(&encoded).await?;
            }

            _ => {
                warn!("Unexpected video message");
            }
        }
    }

    // Cleanup on disconnect
    stop_flag.store(true, Ordering::SeqCst);
    {
        let mut cap = capturer.lock().await;
        *cap = None;
    }

    Ok(())
}

/// Stream video frames to the client
async fn stream_frames(
    socket: &mut TcpStream,
    capturer: &Arc<Mutex<Option<VideoCapturer>>>,
    stop_flag: &Arc<AtomicBool>,
) -> Result<()> {
    let frame_interval = std::time::Duration::from_millis(33); // ~30fps

    loop {
        if stop_flag.load(Ordering::SeqCst) {
            break;
        }

        // Capture frame (blocking operation, run in spawn_blocking)
        let capturer_clone = Arc::clone(capturer);
        let frame_result = tokio::task::spawn_blocking(move || {
            let mut cap = capturer_clone.blocking_lock();
            if let Some(ref mut capturer) = *cap {
                capturer.capture_frame()
            } else {
                Err(anyhow::anyhow!("No capturer"))
            }
        })
        .await?;

        match frame_result {
            Ok(frame) => {
                let message = VideoMessage::Frame(frame);
                let encoded = message.encode();

                // Try to send, break if client disconnected
                if socket.write_all(&encoded).await.is_err() {
                    break;
                }
            }
            Err(e) => {
                // Transient error, maybe device busy
                debug!("Frame capture error: {}", e);
                tokio::time::sleep(frame_interval).await;
            }
        }

        // Rate limiting
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }

    Ok(())
}

/// Start the video server in the background
pub fn start_video_server(bind_addr: String) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let server = VideoServer::new();
        if let Err(e) = server.run(&bind_addr).await {
            error!("Video server error: {}", e);
        }
    })
}
