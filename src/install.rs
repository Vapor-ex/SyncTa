//! Per-user Windows integration (no admin rights needed), each part switchable from the tray:
//! - start SyncTa when you sign in
//! - "CopyTa to iPhone / Mac" in the right-click menu for files
//! - a "SyncTa" shortcut at the top level of the Start menu
//!
//! SyncTa is portable: the exe can live in any folder. These entries point at wherever it is now;
//! `remove_all` (tray: "Remove from Windows") deletes them so the folder can simply be deleted.

use anyhow::Result;

#[cfg(windows)]
mod imp {
    use anyhow::Result;
    use std::path::PathBuf;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
    use winreg::RegKey;

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const MENU_KEY: &str = r"Software\Classes\*\shell\SyncTa";

    fn exe() -> Result<String> {
        Ok(std::env::current_exe()?.to_string_lossy().into_owned())
    }

    fn hkcu() -> RegKey {
        RegKey::predef(HKEY_CURRENT_USER)
    }

    pub fn sign_in_enabled() -> bool {
        hkcu()
            .open_subkey_with_flags(RUN_KEY, KEY_READ)
            .and_then(|k| k.get_value::<String, _>("SyncTa"))
            .is_ok()
    }

    pub fn set_sign_in(on: bool) -> Result<()> {
        let (run, _) = hkcu().create_subkey(RUN_KEY)?;
        if on {
            run.set_value("SyncTa", &format!("\"{}\" run", exe()?))?;
        } else {
            let _ = run.delete_value("SyncTa");
        }
        Ok(())
    }

    pub fn context_menu_enabled() -> bool {
        hkcu().open_subkey_with_flags(MENU_KEY, KEY_READ).is_ok()
    }

    pub fn set_context_menu(on: bool) -> Result<()> {
        if on {
            let exe = exe()?;
            let (menu, _) = hkcu().create_subkey(MENU_KEY)?;
            menu.set_value("MUIVerb", &"CopyTa to iPhone / Mac")?;
            menu.set_value("Icon", &format!("{exe},0"))?;
            menu.set_value("MultiSelectModel", &"Player")?;
            let (cmd, _) = menu.create_subkey("command")?;
            cmd.set_value("", &format!("\"{exe}\" send \"%1\""))?;
        } else {
            let _ = hkcu().delete_subkey_all(MENU_KEY);
        }
        Ok(())
    }

    fn start_menu_link() -> PathBuf {
        dirs::data_dir()
            .unwrap_or_default()
            .join(r"Microsoft\Windows\Start Menu\Programs\SyncTa.lnk")
    }

    pub fn start_menu_enabled() -> bool {
        start_menu_link().exists()
    }

    pub fn set_start_menu(on: bool) -> Result<()> {
        let link = start_menu_link();
        if on {
            let exe = std::env::current_exe()?;
            let mut sl = mslnk::ShellLink::new(&exe)?;
            sl.set_working_dir(exe.parent().map(|p| p.to_string_lossy().into_owned()));
            sl.set_icon_location(Some(exe.to_string_lossy().into_owned()));
            sl.set_name(Some(
                "Share files and clipboard with iPhone, iPad and Mac".into(),
            ));
            // Delete first: Windows keeps an existing file's letter case when overwriting it,
            // so an old "Syncta.lnk" would otherwise never become "SyncTa.lnk".
            let _ = std::fs::remove_file(&link);
            sl.create_lnk(&link)?;
        } else {
            let _ = std::fs::remove_file(&link);
        }
        Ok(())
    }

    /// Re-point existing entries at the current exe location (after the folder was moved).
    pub fn refresh_paths() {
        if sign_in_enabled() {
            let _ = set_sign_in(true);
        }
        if context_menu_enabled() {
            let _ = set_context_menu(true);
        }
        if start_menu_enabled() {
            let _ = set_start_menu(true);
        }
    }
}

#[cfg(windows)]
pub use imp::*;

#[cfg(windows)]
pub fn install() -> Result<()> {
    set_sign_in(true)?;
    set_context_menu(true)?;
    set_start_menu(true)?;
    let exe = std::env::current_exe()?;
    println!("Installed for this user ({}):", exe.display());
    println!("  - starts at sign-in");
    println!(
        "  - right-click a file → \"CopyTa to iPhone / Mac\" (Windows 11: Shift + right-click)"
    );
    println!("  - \"SyncTa\" in the Start menu");
    println!("Double-click SyncTa.exe (or the Start menu entry) to pair your iPhone, iPad or Mac.");
    Ok(())
}

#[cfg(windows)]
pub fn remove_all() -> Result<()> {
    set_sign_in(false)?;
    set_context_menu(false)?;
    set_start_menu(false)?;
    Ok(())
}

#[cfg(windows)]
pub fn uninstall() -> Result<()> {
    remove_all()?;
    println!("Removed the sign-in entry, the right-click menu item and the Start menu shortcut.");
    println!(
        "Settings and certificates are kept in {}",
        crate::config::config_dir().display()
    );
    Ok(())
}

#[cfg(not(windows))]
pub fn install() -> Result<()> {
    anyhow::bail!("install is only supported on Windows")
}

#[cfg(not(windows))]
pub fn uninstall() -> Result<()> {
    anyhow::bail!("uninstall is only supported on Windows")
}
