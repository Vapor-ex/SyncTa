// Release builds run without a console window (background app). Debug builds keep the console.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clipboard;
mod config;
mod files;
mod install;
mod server;
mod setup;
mod tls;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "syncta",
    version,
    about = "Share files and clipboard between Windows and iPhone, iPad and Mac on your local network."
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the background server (default when no command is given).
    Run,
    /// Queue files so your Apple devices can fetch them ("Get from PC" shortcut).
    Send {
        /// Files to queue.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    /// Show the pairing QR code (starts the server if it is not running).
    Pair,
    /// Start at sign-in and add "Send to iPhone / Mac" to the right-click menu.
    Install,
    /// Undo `install`.
    Uninstall,
    /// Print configuration, addresses and the queue.
    Status,
}

fn main() -> Result<()> {
    attach_parent_console();
    let cli = Cli::parse();
    match cli.command.unwrap_or(Command::Run) {
        Command::Run => server::run(),
        Command::Send { paths } => files::queue_paths(&paths),
        Command::Pair => setup::open_pairing_page(),
        Command::Install => install::install(),
        Command::Uninstall => install::uninstall(),
        Command::Status => config::print_status(),
    }
}

/// Release builds have no console of their own; borrow the parent's so CLI output is visible in a terminal.
fn attach_parent_console() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
