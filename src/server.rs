//! HTTPS API used by the iPhone / iPad / Mac Shortcuts.
//!
//! All routes under `/api/v1` require `Authorization: Bearer <token>`.
//!
//! | Method | Path                       | Purpose                                             |
//! |--------|----------------------------|-----------------------------------------------------|
//! | GET    | /api/v1/ping               | Check connection, returns name and version          |
//! | GET    | /api/v1/clipboard          | PC clipboard text (204 if empty or private)         |
//! | POST   | /api/v1/clipboard          | Set PC clipboard (text body or JSON `{"text":…}`)   |
//! | POST   | /api/v1/files              | Upload files (multipart form, or raw body + ?name=) |
//! | GET    | /api/v1/queue              | Files queued on the PC for Apple devices            |
//! | GET    | /api/v1/queue/{name}       | Download a queued file                              |
//! | DELETE | /api/v1/queue/{name}       | Remove a queued file after downloading it           |

use std::net::{Ipv6Addr, SocketAddr};
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::json;
use tokio::io::AsyncWriteExt;
use tracing::{error, info, warn};

use crate::clipboard::{self, ClipText};
use crate::config::{self, Config};
use crate::files;
use crate::setup;
use crate::tls;

pub struct AppState {
    pub cfg: Config,
}

type Shared = Arc<AppState>;

/// Logging must live as long as the process; the guard is kept here once initialised.
static LOG_GUARD: std::sync::OnceLock<Option<tracing_appender::non_blocking::WorkerGuard>> =
    std::sync::OnceLock::new();

/// Run the server on the current thread until it stops (headless mode: `syncta serve`, used by CI).
pub fn run_blocking() -> Result<()> {
    LOG_GUARD.get_or_init(init_logging);
    let cfg = config::current();
    let ips = config::local_ipv4s();
    let tls = tls::ensure(&config::hostname(), &ips)?;
    info!(version = env!("CARGO_PKG_VERSION"), ?ips, "starting syncta");

    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?
        .block_on(serve(cfg, tls))
}

/// Start the server on a background thread (tray app). Errors are logged.
pub fn start_in_background() {
    std::thread::Builder::new()
        .name("syncta-server".into())
        .spawn(|| {
            if let Err(e) = run_blocking() {
                error!(error = %e, "server stopped");
            }
        })
        .expect("spawning server thread");
}

async fn serve(cfg: Config, tls: tls::TlsMaterial) -> Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    std::fs::create_dir_all(&cfg.receive_dir)?;
    std::fs::create_dir_all(config::queue_dir())?;

    let state: Shared = Arc::new(AppState { cfg: cfg.clone() });
    let tls_config = axum_server::tls_rustls::RustlsConfig::from_pem(
        tls.chain_pem.clone().into_bytes(),
        tls.key_pem.clone().into_bytes(),
    )
    .await
    .context("loading TLS certificate")?;

    let api = api_router(state.clone());
    let setup = setup::router(Arc::new(setup::SetupState {
        cfg: cfg.clone(),
        ca_der: tls.ca_der.clone(),
        ca_fingerprint: tls.ca_fingerprint.clone(),
    }));

    let mut tasks = tokio::task::JoinSet::new();
    for addr in bind_addrs(cfg.https_port) {
        let (app, tls_config) = (api.clone(), tls_config.clone());
        tasks.spawn(async move {
            let r = axum_server::bind_rustls(addr, tls_config)
                .serve(app.into_make_service())
                .await;
            (addr, r.map_err(anyhow::Error::from))
        });
    }
    for addr in bind_addrs(cfg.setup_port) {
        let app = setup.clone();
        tasks.spawn(async move {
            let r = async {
                let listener = tokio::net::TcpListener::bind(addr).await?;
                axum::serve(
                    listener,
                    app.into_make_service_with_connect_info::<SocketAddr>(),
                )
                .await?;
                Ok::<_, anyhow::Error>(())
            }
            .await;
            (addr, r)
        });
    }
    info!(https = cfg.https_port, setup = cfg.setup_port, "listening");

    // IPv6 may be unavailable; only fail if every listener fails (e.g. another instance is already running).
    let mut failures = 0;
    let total = tasks.len();
    while let Some(Ok((addr, result))) = tasks.join_next().await {
        if let Err(e) = result {
            failures += 1;
            warn!(%addr, error = %e, "listener stopped");
            if failures == total {
                error!("no listener could start; is Syncta already running?");
                anyhow::bail!(
                    "could not listen on ports {} / {}: {e}",
                    cfg.https_port,
                    cfg.setup_port
                );
            }
        }
    }
    Ok(())
}

fn bind_addrs(port: u16) -> Vec<SocketAddr> {
    vec![
        SocketAddr::from(([0, 0, 0, 0], port)),
        SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)),
    ]
}

pub fn api_router(state: Shared) -> Router {
    Router::new()
        .route("/api/v1/ping", get(ping))
        .route("/api/v1/clipboard", get(get_clipboard).post(set_clipboard))
        .route("/api/v1/files", axum::routing::post(upload_files))
        .route("/api/v1/queue", get(list_queue))
        .route(
            "/api/v1/queue/{name}",
            get(download_queued).delete(delete_queued),
        )
        .layer(DefaultBodyLimit::max(16 * 1024 * 1024 * 1024))
        .layer(middleware::from_fn_with_state(state.clone(), require_token))
        .with_state(state)
}

async fn require_token(State(state): State<Shared>, req: Request, next: Next) -> Response {
    let presented = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    if constant_time_eq(presented.as_bytes(), state.cfg.token.as_bytes()) {
        next.run(req).await
    } else {
        warn!(path = %req.uri().path(), "rejected request with missing or wrong token");
        (StatusCode::UNAUTHORIZED, "missing or wrong token").into_response()
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn ping(State(state): State<Shared>) -> Json<serde_json::Value> {
    Json(
        json!({ "app": "syncta", "version": env!("CARGO_PKG_VERSION"), "name": state.cfg.device_name }),
    )
}

fn clipboard_disabled() -> Option<Response> {
    (!config::current().share_clipboard)
        .then(|| (StatusCode::NO_CONTENT, [("X-Syncta-Reason", "disabled")]).into_response())
}

async fn get_clipboard() -> Response {
    if let Some(r) = clipboard_disabled() {
        return r;
    }
    match tokio::task::spawn_blocking(clipboard::read_text).await {
        Ok(Ok(ClipText::Text(text))) => {
            ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], text).into_response()
        }
        Ok(Ok(ClipText::Empty)) => {
            (StatusCode::NO_CONTENT, [("X-Syncta-Reason", "empty")]).into_response()
        }
        Ok(Ok(ClipText::Private)) => {
            (StatusCode::NO_CONTENT, [("X-Syncta-Reason", "private")]).into_response()
        }
        Ok(Err(e)) => internal(e),
        Err(e) => internal(e.into()),
    }
}

#[derive(Deserialize)]
struct ClipBody {
    text: String,
}

async fn set_clipboard(headers: HeaderMap, body: Bytes) -> Response {
    if let Some(r) = clipboard_disabled() {
        return r;
    }
    let is_json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    let text = if is_json {
        match serde_json::from_slice::<ClipBody>(&body) {
            Ok(b) => b.text,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    format!("expected {{\"text\": ...}}: {e}"),
                )
                    .into_response()
            }
        }
    } else {
        String::from_utf8_lossy(&body).into_owned()
    };
    let chars = text.chars().count();
    match tokio::task::spawn_blocking(move || clipboard::write_text(&text)).await {
        Ok(Ok(())) => {
            info!(chars, "clipboard set from Apple device");
            crate::events::emit(crate::events::Event::ClipboardReceived { chars });
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(Err(e)) => internal(e),
        Err(e) => internal(e.into()),
    }
}

#[derive(Deserialize)]
struct UploadQuery {
    name: Option<String>,
}

async fn upload_files(
    State(state): State<Shared>,
    Query(q): Query<UploadQuery>,
    req: Request,
) -> Response {
    let _ = &state;
    let dir = config::current().receive_dir; // live: the tray may change it
    if let Err(e) = tokio::fs::create_dir_all(&dir).await {
        return internal(e.into());
    }
    let is_multipart = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("multipart/form-data"));

    let content_type = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);

    let mut saved = Vec::new();
    let mut empty = 0;
    let result: Result<()> = async {
        if is_multipart {
            let mut form = Multipart::from_request(req, &()).await?;
            while let Some(mut field) = form.next_field().await? {
                let Some(raw_name) = field.file_name().map(str::to_owned) else {
                    continue;
                };
                let field_type = field.content_type().map(str::to_owned);
                let part = part_path(&dir);
                let mut out = tokio::fs::File::create(&part).await?;
                while let Some(chunk) = field.chunk().await? {
                    out.write_all(&chunk).await?;
                }
                out.flush().await?;
                drop(out);
                match finish_upload(&dir, &part, &raw_name, field_type.as_deref()).await? {
                    Some(path) => saved.push(path),
                    None => empty += 1,
                }
            }
        } else {
            // Raw body (what the "DropTa" shortcut sends): the file itself, name in ?name=.
            let part = part_path(&dir);
            let mut out = tokio::fs::File::create(&part).await?;
            let mut stream = req.into_body().into_data_stream();
            while let Some(chunk) = stream.next().await {
                out.write_all(&chunk?).await?;
            }
            out.flush().await?;
            drop(out);
            let name = q.name.as_deref().filter(|n| !n.trim().is_empty());
            let fallback = default_upload_name();
            match finish_upload(
                &dir,
                &part,
                name.unwrap_or(&fallback),
                content_type.as_deref(),
            )
            .await?
            {
                Some(path) => saved.push(path),
                None => empty += 1,
            }
        }
        Ok(())
    }
    .await;

    if let Err(e) = result {
        return (StatusCode::BAD_REQUEST, format!("upload failed: {e}")).into_response();
    }
    if saved.is_empty() {
        warn!(empty, ?content_type, "upload contained no file data");
        return (StatusCode::BAD_REQUEST, "upload contained no file data").into_response();
    }
    let names: Vec<String> = saved
        .iter()
        .map(|p| {
            p.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    info!(?names, "received files");
    for path in &saved {
        crate::events::emit(crate::events::Event::FileReceived(path.clone()));
    }
    Json(json!({ "saved": names, "folder": dir })).into_response()
}

/// Temporary file for an upload in progress (hidden from the user's view by the `.part` suffix).
fn part_path(dir: &std::path::Path) -> std::path::PathBuf {
    dir.join(format!(".syncta-{}.part", config::new_token()))
}

/// Name for an upload that arrived without one, e.g. "Syncta 2026-12-01 19-17-23".
fn default_upload_name() -> String {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    format!(
        "Syncta {:04}-{:02}-{:02} {:02}-{:02}-{:02}",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    )
}

/// Turn a finished `.part` file into its final name: sanitized, with a proper extension, never
/// overwriting an existing file. Empty uploads are discarded (returns `None`).
async fn finish_upload(
    dir: &std::path::Path,
    part: &std::path::Path,
    name: &str,
    content_type: Option<&str>,
) -> Result<Option<std::path::PathBuf>> {
    use tokio::io::AsyncReadExt;
    let len = tokio::fs::metadata(part).await?.len();
    if len == 0 {
        tokio::fs::remove_file(part).await.ok();
        return Ok(None);
    }
    let mut head = vec![0u8; 64];
    let n = tokio::fs::File::open(part).await?.read(&mut head).await?;
    head.truncate(n);
    let final_name = files::with_extension(&files::sanitize_name(name), content_type, &head);
    let path = files::unique_path(dir, &final_name);
    tokio::fs::rename(part, &path).await?;
    Ok(Some(path))
}

async fn list_queue() -> Response {
    match tokio::task::spawn_blocking(files::list_queue).await {
        Ok(Ok(items)) => Json(items).into_response(),
        Ok(Err(e)) => internal(e),
        Err(e) => internal(e.into()),
    }
}

async fn download_queued(Path(name): Path<String>) -> Response {
    let path = match files::queue_item_path(&name) {
        Ok(p) => p,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    let file = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(e) => return internal(e.into()),
    };
    let len = file.metadata().await.map(|m| m.len()).unwrap_or(0);
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    let encoded = percent_encoding::utf8_percent_encode(&name, percent_encoding::NON_ALPHANUMERIC);
    let mut resp = Body::from_stream(tokio_util::io::ReaderStream::new(file)).into_response();
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(mime.as_ref()).unwrap(),
    );
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename*=UTF-8''{encoded}")) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    resp
}

async fn delete_queued(Path(name): Path<String>) -> Response {
    match files::queue_item_path(&name) {
        Ok(path) => match tokio::fs::remove_file(path).await {
            Ok(()) => StatusCode::NO_CONTENT.into_response(),
            Err(e) => internal(e.into()),
        },
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

fn internal(e: anyhow::Error) -> Response {
    error!(error = %e, "request failed");
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()
}

fn init_logging() -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let dir = config::log_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let appender = tracing_appender::rolling::daily(&dir, "syncta.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);
    tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("SYNCTA_LOG")
                .unwrap_or_else(|_| "info".into()),
        )
        .init();
    Some(guard)
}

use axum::extract::FromRequest;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_comparison() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(!constant_time_eq(b"", b"abc"));
    }
}
