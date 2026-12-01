//! Per-user Windows integration (no admin rights needed):
//! - start Syncta when you sign in
//! - "Send to iPhone / Mac" in the right-click menu for files

use anyhow::Result;

#[cfg(windows)]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const MENU_KEY: &str = r"Software\Classes\*\shell\Syncta";

#[cfg(windows)]
pub fn install() -> Result<()> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let exe = std::env::current_exe()?;
    let exe = exe.to_string_lossy();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    let (run, _) = hkcu.create_subkey(RUN_KEY)?;
    run.set_value("Syncta", &format!("\"{exe}\" run"))?;

    let (menu, _) = hkcu.create_subkey(MENU_KEY)?;
    menu.set_value("MUIVerb", &"Send to iPhone / Mac")?;
    menu.set_value("Icon", &format!("{exe},0"))?;
    menu.set_value("MultiSelectModel", &"Player")?;
    let (cmd, _) = menu.create_subkey("command")?;
    cmd.set_value("", &format!("\"{exe}\" send \"%1\""))?;

    println!("Installed for this user:");
    println!("  - starts at sign-in ({exe} run)");
    println!("  - right-click a file → \"Send to iPhone / Mac\" (Windows 11: under \"Show more options\")");
    println!("Run `syncta pair` to pair your iPhone, iPad or Mac.");
    Ok(())
}

#[cfg(windows)]
pub fn uninstall() -> Result<()> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(run) = hkcu.open_subkey_with_flags(RUN_KEY, winreg::enums::KEY_SET_VALUE) {
        let _ = run.delete_value("Syncta");
    }
    let _ = hkcu.delete_subkey_all(MENU_KEY);
    println!("Removed the sign-in entry and the right-click menu item.");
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
