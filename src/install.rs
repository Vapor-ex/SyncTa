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

    // --- Windows 11 compact context menu (sparse package, see packaging/AppxManifest.xml) ---------

    const PACKAGE_NAME: &str = "VaporEx.SyncTa";

    /// The package files shipped next to SyncTa.exe: (folder, SyncTa.msix, SyncTa.cer).
    fn win11_menu_files() -> Option<(PathBuf, PathBuf, PathBuf)> {
        let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
        let (msix, cer) = (dir.join("SyncTa.msix"), dir.join("SyncTa.cer"));
        (msix.exists() && cer.exists() && dir.join("syncta_shell.dll").exists())
            .then_some((dir, msix, cer))
    }

    /// The release folder contains the menu handler and its package (not the single-file download).
    pub fn win11_menu_available() -> bool {
        win11_menu_files().is_some()
    }

    /// The registered package, if any: (full name, folder it was registered from).
    fn win11_registration() -> Option<(String, PathBuf)> {
        let repo = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
        let packages = hkcu().open_subkey_with_flags(repo, KEY_READ).ok()?;
        let name = packages
            .enum_keys()
            .flatten()
            .find(|name| name.starts_with(&format!("{PACKAGE_NAME}_")))?;
        let root: String = packages
            .open_subkey_with_flags(&name, KEY_READ)
            .and_then(|k| k.get_value("PackageRootFolder"))
            .unwrap_or_default();
        Some((name, PathBuf::from(root)))
    }

    pub fn win11_menu_enabled() -> bool {
        win11_registration().is_some()
    }

    /// Registered from another folder (SyncTa was moved) or by an older SyncTa (updated)?
    fn win11_menu_outdated() -> bool {
        let Some((name, root)) = win11_registration() else {
            return false;
        };
        let Some((dir, ..)) = win11_menu_files() else {
            return false;
        };
        let moved = !root
            .to_string_lossy()
            .trim_end_matches('\\')
            .eq_ignore_ascii_case(dir.to_string_lossy().trim_end_matches('\\'));
        let version = format!("_{}.0_", env!("CARGO_PKG_VERSION"));
        moved || !name.contains(&version)
    }

    fn powershell(script: &str) -> Result<String> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                script,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let first = err
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("unknown error");
            anyhow::bail!("{}", first.trim());
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn ps_quote(p: &std::path::Path) -> String {
        format!("'{}'", p.display().to_string().replace('\'', "''"))
    }

    /// Register (or remove) the sparse package. The first time, Windows asks for administrator
    /// approval once to trust the SyncTa certificate (LocalMachine\TrustedPeople).
    pub fn set_win11_menu(on: bool) -> Result<()> {
        if !on {
            powershell(&format!(
                "Get-AppxPackage -Name {PACKAGE_NAME} | Remove-AppxPackage"
            ))?;
            // Bring back the classic entry so the right-click option doesn't disappear.
            set_context_menu(true)?;
            return Ok(());
        }
        let (dir, msix, cer) = win11_menu_files().ok_or_else(|| {
            anyhow::anyhow!("SyncTa.msix, SyncTa.cer and syncta_shell.dll must be next to SyncTa.exe (use the release zip)")
        })?;
        let script = format!(
            r#"$ErrorActionPreference = 'Stop'
$cer = {cer}
$t = (New-Object System.Security.Cryptography.X509Certificates.X509Certificate2 $cer).Thumbprint
if (-not (Test-Path "Cert:\LocalMachine\TrustedPeople\$t")) {{
  $cmd = "Import-Certificate -FilePath '$($cer.Replace("'", "''"))' -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null"
  try {{ Start-Process powershell.exe -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', $cmd }} catch {{ }}
  if (-not (Test-Path "Cert:\LocalMachine\TrustedPeople\$t")) {{ throw 'The SyncTa certificate was not trusted (administrator approval was cancelled).' }}
}}
Add-AppxPackage -Path {msix} -ExternalLocation {dir} -ForceUpdateFromAnyVersion
"#,
            cer = ps_quote(&cer),
            msix = ps_quote(&msix),
            dir = ps_quote(&dir),
        );
        powershell(&script)?;
        // The packaged entry also shows in the full (classic) menu; avoid listing it twice.
        set_context_menu(false)?;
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
        // Re-registering takes a few seconds (PowerShell); the certificate is already trusted.
        if win11_menu_outdated() {
            std::thread::spawn(|| {
                if let Err(e) = set_win11_menu(true) {
                    tracing::warn!("could not update the Windows 11 menu entry: {e:#}");
                }
            });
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
        "  - right-click a file → \"CopyTa to iPhone / Mac\" (Windows 11: Shift + right-click, or turn on the Windows 11 menu in the tray)"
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
    if win11_menu_enabled() {
        set_win11_menu(false)?;
    }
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
