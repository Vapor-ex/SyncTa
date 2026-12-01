// Release builds run without a console window (portable tray app). Debug builds keep the console.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clipboard;
mod config;
mod events;
mod files;
mod install;
#[cfg(windows)]
mod pair_window;
mod server;
mod setup;
#[cfg(windows)]
mod theme;
mod tls;
#[cfg(windows)]
mod tray;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "SyncTa",
    version,
    about = "Share files and clipboard between Windows and iPhone, iPad and Mac on your local network.\n\
             Run without a command (or double-click) to start the tray app."
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Start the tray app quietly (used at sign-in).
    Run,
    /// Run only the server, without tray or windows (for scripts and CI).
    Serve,
    /// Queue files so your Apple devices can fetch them ("GetTa" shortcut).
    Send {
        /// Files to queue.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    /// Show the pairing window (starts SyncTa if it is not running).
    Pair,
    /// Start at sign-in, add "CopyTa to iPhone / Mac" to the right-click menu and a Start menu shortcut.
    Install,
    /// Undo `install`.
    Uninstall,
    /// Print configuration, addresses and the queue.
    Status,
    /// Turn the Windows 11 right-click menu entry on or off (asks for admin approval once).
    #[command(name = "win11-menu")]
    Win11Menu {
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse_from(attach_console_for_cli());
    match cli.command {
        None => app(true),
        Some(Command::Run) => app(false),
        Some(Command::Pair) => app(true),
        Some(Command::Serve) => server::run_blocking(),
        Some(Command::Send { paths }) => files::queue_paths(&paths),
        Some(Command::Install) => install::install(),
        Some(Command::Uninstall) => install::uninstall(),
        Some(Command::Status) => config::print_status(),
        Some(Command::Win11Menu { state }) => win11_menu(state == "on"),
    }
}

#[cfg(windows)]
fn win11_menu(on: bool) -> Result<()> {
    install::set_win11_menu(on)?;
    println!(
        "Windows 11 right-click entry {}.",
        if on { "enabled" } else { "removed" }
    );
    Ok(())
}

#[cfg(not(windows))]
fn win11_menu(_on: bool) -> Result<()> {
    anyhow::bail!("only available on Windows")
}

/// The portable app. On the first interactive launch it creates the Start menu shortcut, the
/// sign-in entry and the right-click item (each can be turned off in the tray), then shows the
/// pairing window. If SyncTa is already running, the running instance shows the pairing window.
#[cfg(windows)]
fn app(show_pair: bool) -> Result<()> {
    if !config::current().setup_done && show_pair {
        let _ = install::set_start_menu(true);
        let _ = install::set_sign_in(true);
        let _ = install::set_context_menu(true);
        config::update(|c| c.setup_done = true)?;
    } else {
        install::refresh_paths(); // the portable folder may have moved
    }
    tray::run(show_pair)
}

#[cfg(not(windows))]
fn app(_show_pair: bool) -> Result<()> {
    server::run_blocking()
}

/// Release builds have no console of their own. For command-line use, borrow the parent terminal's
/// console so output is visible; the tray app (no command) never touches a console.
fn attach_console_for_cli() -> Vec<std::ffi::OsString> {
    let args: Vec<_> = std::env::args_os().collect();
    let is_app = matches!(
        args.get(1).and_then(|a| a.to_str()),
        None | Some("run") | Some("pair")
    );
    #[cfg(windows)]
    if !is_app {
        unsafe {
            use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    let _ = is_app;
    args
}
