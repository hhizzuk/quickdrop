// QuickDrop — minimal iPhone -> Windows file transfer over local WiFi.
//
// Flow:
//   1. On launch, spin up an axum HTTP server bound to 0.0.0.0:PORT.
//   2. Generate a QR code encoding http://<local-ip>:PORT/?t=<token>
//   3. iPhone scans QR -> opens the served PWA page -> picks a file -> POSTs to /upload
//   4. Server streams the upload to the user's Downloads folder and emits a
//      Tauri event so the frontend can show "Received: filename.jpg"

use axum::{
    extract::{Multipart, State},
    response::Html,
    routing::{get, post},
    Router,
};
use base64::Engine;
use mdns_sd::{ServiceDaemon, ServiceInfo};
use qrcode::QrCode;
use rand::Rng;
use serde::Serialize;
use std::{net::SocketAddr, sync::Arc};
use tauri::{AppHandle, Emitter, Manager};
use tower_http::cors::CorsLayer;

const PORT: u16 = 53317;
// Fixed, memorable hostname so the iPhone never needs a fresh QR/IP.
// Resolves via Bonjour/mDNS, which iOS supports natively in Safari.
const MDNS_HOSTNAME: &str = "quickdrop.local.";
const FRIENDLY_URL: &str = "http://quickdrop.local:53317";

fn advertise_mdns() {
    let ip = local_ip();
    let ip_addr: std::net::Ipv4Addr = ip.parse().unwrap_or(std::net::Ipv4Addr::new(0, 0, 0, 0));
    let daemon = match ServiceDaemon::new() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("mDNS daemon failed to start: {e} - falling back to IP/QR only");
            return;
        }
    };
    let service = ServiceInfo::new(
        "_http._tcp.local.",
        "quickdrop",
        MDNS_HOSTNAME,
        ip_addr,
        PORT,
        None,
    );
    match service {
        Ok(info) => {
            if let Err(e) = daemon.register(info) {
                eprintln!("mDNS registration failed: {e}");
            }
        }
        Err(e) => eprintln!("mDNS service build failed: {e}"),
    }
    std::mem::forget(daemon);
}

struct AppState {
    token: String,
    app_handle: AppHandle,
}

#[derive(Serialize, Clone)]
struct QrInfo {
    qr_png_base64: String,
    url: String,
}

#[derive(Serialize, Clone)]
struct TransferEvent {
    filename: String,
    status: String, // "started" | "done" | "error"
}

// Embed the iPhone-facing page directly in the binary so we don't need to
// ship/locate a separate static file at runtime.
const IPHONE_PAGE: &str = include_str!("../../iphone-pwa/index.html");

fn local_ip() -> String {
    local_ip_address::local_ip()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_string())
}

fn make_token() -> String {
    let mut rng = rand::thread_rng();
    (0..8)
        .map(|_| rng.sample(rand::distributions::Alphanumeric) as char)
        .collect()
}

fn qr_png_base64_for(url: &str) -> String {
    let code = QrCode::new(url).expect("failed to build QR code");
    let image = code.render::<image::Luma<u8>>().max_dimensions(300, 300).build();
    let mut buf = Vec::new();
    image::DynamicImage::ImageLuma8(image)
        .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
        .expect("failed to encode QR png");
    base64::engine::general_purpose::STANDARD.encode(buf)
}

async fn serve_iphone_page() -> Html<&'static str> {
    Html(IPHONE_PAGE)
}

async fn upload_handler(State(state): State<Arc<AppState>>, mut multipart: Multipart) -> &'static str {
    while let Some(mut field) = multipart.next_field().await.unwrap_or(None) {
        let filename = field
            .file_name()
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("quickdrop-{}.bin", make_token()));

        let _ = state.app_handle.emit(
            "transfer",
            TransferEvent { filename: filename.clone(), status: "started".into() },
        );

        let downloads = dirs::download_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
        let dest_path = downloads.join(&filename);

        match tokio::fs::File::create(&dest_path).await {
            Ok(mut file) => {
                use tokio::io::AsyncWriteExt;
                let mut ok = true;
                while let Ok(Some(chunk)) = field.chunk().await {
                    if file.write_all(&chunk).await.is_err() {
                        ok = false;
                        break;
                    }
                }
                let _ = state.app_handle.emit(
                    "transfer",
                    TransferEvent {
                        filename,
                        status: if ok { "done".into() } else { "error".into() },
                    },
                );
            }
            Err(_) => {
                let _ = state.app_handle.emit(
                    "transfer",
                    TransferEvent { filename, status: "error".into() },
                );
            }
        }
    }
    "ok"
}

#[tauri::command]
fn get_qr_info(state: tauri::State<Arc<AppState>>) -> QrInfo {
    let fallback_url = format!("http://{}:{}/?t={}", local_ip(), PORT, state.token);
    QrInfo { qr_png_base64: qr_png_base64_for(&fallback_url), url: FRIENDLY_URL.to_string() }
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            advertise_mdns();

            let token = make_token();
            let state = Arc::new(AppState { token, app_handle: app.handle().clone() });
            app.manage(state.clone());

            // Spin up the axum server on a background tokio runtime.
            tauri::async_runtime::spawn(async move {
                let router = Router::new()
                    .route("/", get(serve_iphone_page))
                    .route("/upload", post(upload_handler))
                    .layer(CorsLayer::permissive())
                    .with_state(state);

                let addr = SocketAddr::from(([0, 0, 0, 0], PORT));
                let listener = tokio::net::TcpListener::bind(addr)
                    .await
                    .expect("failed to bind QuickDrop server — is the port already in use?");
                axum::serve(listener, router).await.expect("server error");
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_qr_info])
        .run(tauri::generate_context!())
        .expect("error while running QuickDrop");
}
