//! Plain-HTTP setup server: serves the CA certificate so Apple devices can trust the HTTPS API, plus the pairing page.
//!
//! The pairing page contains the API token, so it is only served to this computer (loopback).
//! Everything sent from a phone goes through the HTTPS API, never through this port.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use axum::extract::{ConnectInfo, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde_json::json;

use crate::config::{self, Config};

pub struct SetupState {
    pub cfg: Config,
    pub ca_der: Vec<u8>,
    pub ca_fingerprint: String,
}

pub fn router(state: Arc<SetupState>) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/ca.cer", get(ca_cert))
        .route("/pair", get(pair_page))
        .route("/favicon.svg", get(favicon))
        .with_state(state)
}

const LOGO_SVG: &str = include_str!("../assets/syncta-tile.svg");

async fn favicon() -> Response {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml"),
            (header::CACHE_CONTROL, "max-age=86400"),
        ],
        LOGO_SVG,
    )
        .into_response()
}

/// JSON encoded in the pairing QR code; the "SyncTa Pair" Shortcut saves it as its config.
pub fn pairing_payload(cfg: &Config, fingerprint: &str) -> serde_json::Value {
    json!({
        "syncta": 1,
        "name": cfg.device_name,
        "host": config::mdns_name(),
        "ips": config::local_ipv4s().iter().map(|ip| ip.to_string()).collect::<Vec<_>>(),
        "port": cfg.https_port,
        "setup": cfg.setup_port,
        "token": cfg.token,
        "fp": fingerprint,
    })
}

async fn index(State(s): State<Arc<SetupState>>) -> Html<String> {
    Html(page(
        "Syncta",
        &format!(
            r#"<p>This is <b>{name}</b>. To finish pairing an iPhone, iPad or Mac, install this computer's certificate:</p>
<p><a class="btn" href="/ca.cer">Download certificate</a></p>
<ol>
<li><b>iPhone / iPad:</b> Settings → General → VPN &amp; Device Management → install “Syncta Local CA”.
 Then Settings → General → About → Certificate Trust Settings → turn it on.</li>
<li><b>Mac:</b> open the downloaded file, then in Keychain Access set “Syncta Local CA” to <i>Always Trust</i>.</li>
</ol>
<p class="small">Certificate fingerprint (SHA-256):<br><code>{fp}</code><br>
It can only vouch for <code>.local</code> names and private network addresses, never public websites.</p>"#,
            name = esc(&s.cfg.device_name),
            fp = esc(&s.ca_fingerprint),
        ),
    ))
}

async fn ca_cert(State(s): State<Arc<SetupState>>) -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/x-x509-ca-cert"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"Syncta-Local-CA.cer\"",
            ),
        ],
        s.ca_der.clone(),
    )
        .into_response()
}

async fn pair_page(
    State(s): State<Arc<SetupState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
) -> Response {
    if !peer.ip().is_loopback() {
        return (
            StatusCode::FORBIDDEN,
            "The pairing page can only be opened on this computer.",
        )
            .into_response();
    }
    let payload = pairing_payload(&s.cfg, &s.ca_fingerprint).to_string();
    let svg = match qrcode::QrCode::new(payload.as_bytes()) {
        Ok(code) => code
            .render::<qrcode::render::svg::Color>()
            .min_dimensions(320, 320)
            .quiet_zone(true)
            .build(),
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    };
    Html(page(
        "Pair a device",
        &format!(
            r#"<p>On your iPhone or iPad, run the <b>SyncTa Pair</b> shortcut and scan this code.
The settings sync through iCloud, so your other Apple devices are paired too.</p>
<div class="qr">{svg}</div>
<p class="small">Address: <code>{host}:{port}</code> · Certificate: <code>{fp}</code></p>
<p class="small">Keep this code private: it contains the key to this computer's clipboard and files.</p>"#,
            host = esc(&config::mdns_name()),
            port = s.cfg.https_port,
            fp = esc(&s.ca_fingerprint),
        ),
    ))
    .into_response()
}

fn page(title: &str, body: &str) -> String {
    format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1"><title>{title}</title>
<link rel="icon" href="/favicon.svg" type="image/svg+xml">
<style>
:root{{--bg:#f6f7f9;--fg:#1b1d21;--muted:#5d6470;--card:#fff;--accent:#2f6fed}}
@media (prefers-color-scheme:dark){{:root{{--bg:#16181c;--fg:#e8eaee;--muted:#9aa1ad;--card:#1f2228;--accent:#6b9bff}}}}
body{{margin:0;background:var(--bg);color:var(--fg);font:16px/1.5 system-ui,-apple-system,"Segoe UI",sans-serif}}
main{{max-width:560px;margin:40px auto;padding:24px;background:var(--card);border-radius:14px}}
h1{{margin-top:0;font-size:22px}} .small{{color:var(--muted);font-size:13px}} code{{word-break:break-all}}
.btn{{display:inline-block;padding:10px 18px;border-radius:10px;background:var(--accent);color:#fff;text-decoration:none}}
.qr svg{{width:100%;max-width:340px;height:auto;background:#fff;border-radius:10px}}
</style></head><body><main><h1>{title}</h1>{body}</main></body></html>"#
    )
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Make sure the server is running, then open the pairing page in the browser.
/// (On Windows the tray app shows a native pairing window instead.)
#[cfg_attr(windows, allow(dead_code))]
pub fn open_pairing_page() -> Result<()> {
    let cfg = Config::load_or_create()?;
    let addr = SocketAddr::from(([127, 0, 0, 1], cfg.setup_port));
    if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_err() {
        std::process::Command::new(std::env::current_exe()?)
            .arg("run")
            .spawn()?;
        let ready = (0..50).any(|_| {
            std::thread::sleep(Duration::from_millis(100));
            std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(100)).is_ok()
        });
        if !ready {
            anyhow::bail!(
                "Syncta did not start; see the log in {}",
                config::log_dir().display()
            );
        }
    }
    let url = format!("http://127.0.0.1:{}/pair", cfg.setup_port);
    println!("Opening {url}");
    #[cfg(windows)]
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_contains_connection_details() {
        let cfg = Config {
            device_name: "PC".into(),
            https_port: 1,
            setup_port: 2,
            token: "t".into(),
            receive_dir: "x".into(),
            share_clipboard: true,
            notifications: true,
            setup_done: true,
        };
        let p = pairing_payload(&cfg, "AA:BB");
        assert_eq!(p["syncta"], 1);
        assert_eq!(p["token"], "t");
        assert_eq!(p["port"], 1);
        assert!(p["host"].as_str().unwrap().ends_with(".local"));
    }

    #[test]
    fn escapes_html() {
        assert_eq!(esc(r#"<a href="x">&"#), "&lt;a href=&quot;x&quot;&gt;&amp;");
    }
}
