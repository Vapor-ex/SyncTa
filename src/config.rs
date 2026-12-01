use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;

use anyhow::{Context, Result};
use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};

pub const DEFAULT_HTTPS_PORT: u16 = 47230;
pub const DEFAULT_SETUP_PORT: u16 = 47231;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Shown to Apple devices; defaults to the computer name.
    pub device_name: String,
    /// Encrypted API used by the Shortcuts.
    pub https_port: u16,
    /// Plain-HTTP port that only serves the certificate download and setup page.
    pub setup_port: u16,
    /// Shared secret sent by the Shortcuts as `Authorization: Bearer <token>`.
    pub token: String,
    /// Where files received from Apple devices are saved.
    pub receive_dir: PathBuf,
    /// Let paired devices read and set the Windows clipboard (CopyTa / GetTa).
    #[serde(default = "yes")]
    pub share_clipboard: bool,
    /// Show a notification when a file or clipboard arrives.
    #[serde(default = "yes")]
    pub notifications: bool,
    /// First interactive launch done (Start menu shortcut, sign-in, right-click entry created).
    #[serde(default)]
    pub setup_done: bool,
}

fn yes() -> bool {
    true
}

static CURRENT: std::sync::OnceLock<std::sync::RwLock<Config>> = std::sync::OnceLock::new();

/// Live settings shared by the server and the tray (loaded once, updated by the tray).
pub fn current() -> Config {
    CURRENT
        .get_or_init(|| {
            std::sync::RwLock::new(Config::load_or_create().expect("loading SyncTa config"))
        })
        .read()
        .unwrap()
        .clone()
}

/// Change a setting, save it, and make it visible to the server immediately.
pub fn update(change: impl FnOnce(&mut Config)) -> Result<Config> {
    current(); // make sure it is loaded
    let lock = CURRENT.get().unwrap();
    let mut cfg = lock.write().unwrap();
    change(&mut cfg);
    cfg.save()?;
    Ok(cfg.clone())
}

impl Config {
    pub fn load_or_create() -> Result<Self> {
        let path = config_path();
        if let Ok(text) = fs::read_to_string(&path) {
            return serde_json::from_str(&text)
                .with_context(|| format!("invalid config at {}", path.display()));
        }
        let cfg = Config {
            device_name: hostname(),
            https_port: DEFAULT_HTTPS_PORT,
            setup_port: DEFAULT_SETUP_PORT,
            token: new_token(),
            receive_dir: dirs::download_dir()
                .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("Downloads")),
            share_clipboard: true,
            notifications: true,
            setup_done: false,
        };
        cfg.save()?;
        Ok(cfg)
    }

    pub fn save(&self) -> Result<()> {
        fs::create_dir_all(config_dir())?;
        fs::write(config_path(), serde_json::to_string_pretty(self)?)?;
        Ok(())
    }
}

pub fn new_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Roaming settings: %APPDATA%\SyncTa
pub fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join("SyncTa")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

/// Machine-local data: %LOCALAPPDATA%\SyncTa
pub fn data_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_default().join("SyncTa")
}

/// Files waiting to be fetched by Apple devices.
pub fn queue_dir() -> PathBuf {
    data_dir().join("queue")
}

pub fn log_dir() -> PathBuf {
    data_dir().join("logs")
}

pub fn hostname() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "syncta-pc".into())
}

/// `HOSTNAME.local`, resolved by iOS/macOS through multicast DNS on the local network or hotspot.
pub fn mdns_name() -> String {
    format!("{}.local", hostname().to_lowercase())
}

/// Private IPv4 addresses of this machine (Wi-Fi, Ethernet, iPhone hotspot), best first.
pub fn local_ipv4s() -> Vec<Ipv4Addr> {
    let mut ips: Vec<(String, Ipv4Addr)> = local_ip_address::list_afinet_netifas()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(name, ip)| match ip {
            IpAddr::V4(v4) if v4.is_private() && !v4.is_loopback() => Some((name, v4)),
            _ => None,
        })
        .collect();
    // Prefer real adapters over virtual ones (WSL, Docker, VPN, VirtualBox).
    ips.sort_by_key(|(name, _)| {
        let n = name.to_lowercase();
        let virtual_adapter = [
            "vethernet",
            "wsl",
            "docker",
            "virtualbox",
            "vmware",
            "loopback",
            "vpn",
            "tap",
        ]
        .iter()
        .any(|v| n.contains(v));
        virtual_adapter as u8
    });
    ips.into_iter().map(|(_, ip)| ip).collect()
}

pub fn print_status() -> Result<()> {
    let cfg = Config::load_or_create()?;
    println!("SyncTa {}", env!("CARGO_PKG_VERSION"));
    println!("  config:      {}", config_path().display());
    println!("  device name: {}", cfg.device_name);
    println!("  address:     https://{}:{}", mdns_name(), cfg.https_port);
    for ip in local_ipv4s() {
        println!("               https://{}:{}", ip, cfg.https_port);
    }
    println!("  setup page:  http://{}:{}/", mdns_name(), cfg.setup_port);
    println!("  receives to: {}", cfg.receive_dir.display());
    let queued = crate::files::list_queue().unwrap_or_default();
    println!("  queued for Apple devices: {}", queued.len());
    for item in queued {
        println!("    {} ({} bytes)", item.name, item.size);
    }
    Ok(())
}
