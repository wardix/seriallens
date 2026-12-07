mod anthropic;

use std::{env, path::{Path, PathBuf}, sync::Arc};

use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Multipart, State},
    http::{Request, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::{SecondsFormat, Utc};
use serde_json::json;
use tokio::{
    fs::{self, OpenOptions},
    io::AsyncWriteExt,
    net::TcpListener,
};
use tower_http::trace::TraceLayer;
use tracing::{error, info, warn};

use crate::anthropic::AnthropicClient;

const ALLOWED_IMAGE_TYPES: &[&str] = &["image/jpeg", "image/png", "image/webp"];
const DEFAULT_MODEL: &str = "claude-haiku-5-5";
const MAX_UPLOAD_BYTES: usize = 20 * 1024 * 1024; // 20 MB

const SERIAL_PROMPT: &str = "Act as an OCR specialist. Find and return ONLY the serial number from this image. \
Look for labels like S/N, Serial No, or sequences of characters that look like a serial number. \
IMPORTANT: If no serial number is found, return exactly 'NOT_FOUND'. \
Return ONLY the serial number or 'NOT_FOUND', no explanations, no labels, no extra text.";

const MAC_PROMPT: &str = "Act as an OCR specialist. Find and return ONLY the MAC Address from this image. \
MAC addresses are typically 12-digit hexadecimal characters, often separated by colons (:) or hyphens (-). \
IMPORTANT: If no MAC Address is found, return exactly 'NOT_FOUND'. \
Return ONLY the MAC Address or 'NOT_FOUND', no explanations, no labels, no extra text.";

#[derive(Clone)]
struct AppState {
    anthropic: AnthropicClient,
    api_key: Option<String>,
    log_file: PathBuf,
}

struct UploadedImage {
    filename: String,
    content_type: String,
    bytes: Vec<u8>,
}

#[tokio::main]
async fn main() {
    // Load .env jika tersedia
    let _ = dotenvy::dotenv();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "seriallens=info,tower_http=info".into()),
        )
        .init();

    let api_key = env::var("API_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if api_key.is_some() {
        info!("API Key security is ENABLED");
    } else {
        warn!("WARNING: API Key security is DISABLED. Set API_KEY in .env to enable.");
    }

    let anthropic_api_key = env::var("ANTHROPIC_API_KEY").unwrap_or_default();
    if anthropic_api_key.is_empty() {
        error!("CRITICAL: ANTHROPIC_API_KEY is not set in environment variables");
    }

    let model_name = env::var("CLAUDE_MODEL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_MODEL.to_string());

    info!("Using model: {model_name}");

    let port: u16 = env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(3000);

    let base_dir = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let log_file = resolve_log_file(env::var("LOG_FILE").ok().as_deref(), &base_dir);
    info!("Log file: {}", log_file.display());

    let state = Arc::new(AppState {
        anthropic: AnthropicClient::new(anthropic_api_key, model_name.clone()),
        api_key,
        log_file: log_file.clone(),
    });

    let app = build_router(state);

    let addr = format!("0.0.0.0:{port}");
    println!("\n🚀 SerialLens is starting...");
    println!("📍 Port: {port}");
    println!("🧠 Model: {model_name}");
    println!("📝 Log file: {}", log_file.display());

    let listener = TcpListener::bind(&addr)
        .await
        .expect("Failed to bind TCP listener");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("Server error");

    info!("SerialLens server stopped cleanly.");
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("Failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("Failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            info!("Received SIGINT (Ctrl+C), initiating graceful shutdown...");
        }
        _ = terminate => {
            info!("Received SIGTERM, initiating graceful shutdown...");
        }
    }
}

fn build_router(state: Arc<AppState>) -> Router {
    let protected_routes = Router::new()
        .route("/extract-serial", post(extract_serial))
        .route("/extract-mac", post(extract_mac))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            api_key_auth,
        ));

    Router::new()
        .route("/", get(health_check))
        .merge(protected_routes)
        .layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn api_key_auth(
    State(state): State<Arc<AppState>>,
    req: Request<Body>,
    next: Next,
) -> Response {
    if let Some(expected_key) = &state.api_key {
        let provided = req
            .headers()
            .get("x-api-key")
            .and_then(|v| v.to_str().ok());

        if provided != Some(expected_key.as_str()) {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({
                    "success": false,
                    "error": "Unauthorized: Invalid or missing API Key"
                })),
            )
                .into_response();
        }
    }

    next.run(req).await
}

async fn health_check() -> &'static str {
    "SerialLens API is running! 🔍"
}

async fn parse_uploaded_image(mut multipart: Multipart) -> Result<UploadedImage, Response> {
    while let Some(field) = multipart.next_field().await.map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "success": false,
                "error": format!("Invalid multipart request: {e}")
            })),
        )
            .into_response()
    })? {
        if field.name() == Some("image") {
            let filename = field
                .file_name()
                .map(|s| s.to_string())
                .unwrap_or_else(|| "unknown".to_string());
            let content_type = field
                .content_type()
                .map(|s| s.to_string())
                .unwrap_or_default();

            if !ALLOWED_IMAGE_TYPES.contains(&content_type.as_str()) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "success": false,
                        "error": format!(
                            "Invalid file type: {content_type}. Only JPEG, PNG, and WebP are allowed."
                        )
                    })),
                )
                    .into_response());
            }

            let bytes = field
                .bytes()
                .await
                .map_err(|e| {
                    (
                        StatusCode::BAD_REQUEST,
                        Json(json!({
                            "success": false,
                            "error": format!("Failed to read uploaded image: {e}")
                        })),
                    )
                        .into_response()
                })?
                .to_vec();

            return Ok(UploadedImage {
                filename,
                content_type,
                bytes,
            });
        }
    }

    Err((
        StatusCode::BAD_REQUEST,
        Json(json!({
            "error": "Please upload an image file under the field \"image\""
        })),
    )
        .into_response())
}

async fn extract_serial(State(state): State<Arc<AppState>>, multipart: Multipart) -> Response {
    let image = match parse_uploaded_image(multipart).await {
        Ok(img) => img,
        Err(resp) => return resp,
    };

    match state
        .anthropic
        .read_text_from_image(SERIAL_PROMPT, &image.content_type, &image.bytes)
        .await
    {
        Ok(raw_result) => {
            let serial_number = parse_ocr_value(&raw_result);
            let is_found = serial_number.is_some();

            spawn_log_request(
                state.log_file.clone(),
                "SERIAL",
                image.filename,
                state.anthropic.model().to_string(),
                is_found,
                serial_number.clone(),
            );

            Json(json!({
                "success": true,
                "found": is_found,
                "serial_number": serial_number
            }))
            .into_response()
        }
        Err(err) => {
            error!("Error extracting serial: {err}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({
                    "success": false,
                    "error": err
                })),
            )
                .into_response()
        }
    }
}

async fn extract_mac(State(state): State<Arc<AppState>>, multipart: Multipart) -> Response {
    let image = match parse_uploaded_image(multipart).await {
        Ok(img) => img,
        Err(resp) => return resp,
    };

    match state
        .anthropic
        .read_text_from_image(MAC_PROMPT, &image.content_type, &image.bytes)
        .await
    {
        Ok(raw_result) => {
            let mac_address = parse_ocr_value(&raw_result);
            let is_found = mac_address.is_some();

            spawn_log_request(
                state.log_file.clone(),
                "MAC",
                image.filename,
                state.anthropic.model().to_string(),
                is_found,
                mac_address.clone(),
            );

            Json(json!({
                "success": true,
                "found": is_found,
                "mac_address": mac_address
            }))
            .into_response()
        }
        Err(err) => {
            error!("Error extracting MAC: {err}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({
                    "success": false,
                    "error": err
                })),
            )
                .into_response()
        }
    }
}

fn parse_ocr_value(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "NOT_FOUND" {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn resolve_log_file(env_value: Option<&str>, base_dir: &Path) -> PathBuf {
    match env_value.map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom_path) => PathBuf::from(custom_path),
        None => base_dir.join("logs").join("requests.log"),
    }
}

fn spawn_log_request(
    log_file: PathBuf,
    req_type: &'static str,
    filename: String,
    model: String,
    found: bool,
    result: Option<String>,
) {
    tokio::spawn(async move {
        if let Err(err) =
            write_log_entry(&log_file, req_type, &filename, &model, found, result.as_deref()).await
        {
            error!("Failed to write log: {err}");
        }
    });
}

async fn write_log_entry(
    log_file: &Path,
    req_type: &str,
    filename: &str,
    model: &str,
    found: bool,
    result: Option<&str>,
) -> std::io::Result<()> {
    if let Some(parent) = log_file.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).await?;
        }
    }
    let timestamp = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let log_entry = format!(
        "[{timestamp}] Type: {req_type} | Model: {model} | File: {filename} | Found: {found} | Result: {}\n",
        result.unwrap_or("N/A")
    );

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file)
        .await?;
    file.write_all(log_entry.as_bytes()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn test_state(api_key: Option<&str>) -> Arc<AppState> {
        Arc::new(AppState {
            anthropic: AnthropicClient::new("test-key".to_string(), DEFAULT_MODEL.to_string()),
            api_key: api_key.map(ToString::to_string),
            log_file: PathBuf::from("/tmp/seriallens-test-logs/requests.log"),
        })
    }

    #[tokio::test]
    async fn root_returns_running_message() {
        let app = build_router(test_state(Some("secret")));
        let resp = app
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(&bytes[..], "SerialLens API is running! 🔍".as_bytes());
    }

    #[tokio::test]
    async fn extract_requires_valid_api_key_when_enabled() {
        let app = build_router(test_state(Some("secret")));
        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/extract-serial")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn extract_rejects_disallowed_content_type() {
        let app = build_router(test_state(Some("secret")));
        let boundary = "BOUNDARY123";
        let body = format!(
            "--{boundary}\r\n\
            Content-Disposition: form-data; name=\"image\"; filename=\"test.gif\"\r\n\
            Content-Type: image/gif\r\n\r\n\
            GIF89a\r\n\
            --{boundary}--\r\n"
        );

        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/extract-mac")
                    .header("x-api-key", "secret")
                    .header(
                        "content-type",
                        format!("multipart/form-data; boundary={boundary}"),
                    )
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["success"], false);
    }

    #[test]
    fn parse_ocr_value_handles_not_found() {
        assert_eq!(parse_ocr_value("NOT_FOUND"), None);
        assert_eq!(parse_ocr_value("  NOT_FOUND \n"), None);
        assert_eq!(parse_ocr_value(""), None);
        assert_eq!(parse_ocr_value(" SN-998877 "), Some("SN-998877".to_string()));
    }

    #[test]
    fn resolve_log_file_uses_custom_or_default_path() {
        let base = Path::new("/var/lib/seriallens");
        assert_eq!(
            resolve_log_file(None, base),
            PathBuf::from("/var/lib/seriallens/logs/requests.log")
        );
        assert_eq!(
            resolve_log_file(Some("   "), base),
            PathBuf::from("/var/lib/seriallens/logs/requests.log")
        );
        assert_eq!(
            resolve_log_file(Some(" /var/log/seriallens/ocr.log "), base),
            PathBuf::from("/var/log/seriallens/ocr.log")
        );
    }

    #[tokio::test]
    async fn write_log_entry_creates_parent_dirs_and_appends() {
        let unique_dir = env::temp_dir().join(format!(
            "seriallens-log-test-{}",
            Utc::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        let log_path = unique_dir.join("nested").join("ocr.log");

        write_log_entry(
            &log_path,
            "SERIAL",
            "label.jpg",
            "claude-haiku-5-5",
            true,
            Some("SN-12345"),
        )
        .await
        .expect("should create nested dir and write log entry");

        let content = fs::read_to_string(&log_path)
            .await
            .expect("should read written log file");
        assert!(content.contains("Type: SERIAL | Model: claude-haiku-5-5 | File: label.jpg | Found: true | Result: SN-12345"));

        let _ = fs::remove_dir_all(&unique_dir).await;
    }
}
