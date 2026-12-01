//! Windows clipboard access (text).
//!
//! Respects the private-clipboard conventions used by password managers: content marked with
//! `ExcludeClipboardContentFromMonitorProcessing`, or with `CanIncludeInClipboardHistory` /
//! `CanUploadToCloudClipboard` set to 0, is never shared.

use anyhow::Result;

#[derive(Debug, PartialEq, Eq)]
pub enum ClipText {
    Text(String),
    Empty,
    /// Content was marked private (e.g. copied from a password manager).
    Private,
}

#[cfg(windows)]
mod imp {
    use super::ClipText;
    use anyhow::{anyhow, Result};
    use clipboard_win::{
        formats, is_format_avail, raw, register_format, Clipboard, Getter, Setter,
    };

    fn open() -> Result<Clipboard> {
        Clipboard::new_attempts(20).map_err(|e| anyhow!("could not open the clipboard: {e}"))
    }

    fn is_private() -> bool {
        if let Some(f) = register_format("ExcludeClipboardContentFromMonitorProcessing") {
            if is_format_avail(f.get()) {
                return true;
            }
        }
        for name in ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"] {
            if let Some(f) = register_format(name) {
                if is_format_avail(f.get()) {
                    let mut data = Vec::new();
                    if raw::get_vec(f.get(), &mut data).is_ok()
                        && data.len() >= 4
                        && data[..4] == [0, 0, 0, 0]
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn read_text() -> Result<ClipText> {
        let _clip = open()?;
        if is_private() {
            return Ok(ClipText::Private);
        }
        if !is_format_avail(formats::CF_UNICODETEXT) {
            return Ok(ClipText::Empty);
        }
        let mut text = String::new();
        formats::Unicode
            .read_clipboard(&mut text)
            .map_err(|e| anyhow!("could not read clipboard text: {e}"))?;
        Ok(if text.is_empty() {
            ClipText::Empty
        } else {
            ClipText::Text(text)
        })
    }

    pub fn write_text(text: &str) -> Result<()> {
        let _clip = open()?;
        raw::empty().map_err(|e| anyhow!("could not clear clipboard: {e}"))?;
        formats::Unicode
            .write_clipboard(&text)
            .map_err(|e| anyhow!("could not write clipboard text: {e}"))
    }
}

#[cfg(not(windows))]
mod imp {
    use super::ClipText;
    use anyhow::{bail, Result};
    pub fn read_text() -> Result<ClipText> {
        bail!("clipboard access is only implemented on Windows")
    }
    pub fn write_text(_: &str) -> Result<()> {
        bail!("clipboard access is only implemented on Windows")
    }
}

pub fn read_text() -> Result<ClipText> {
    imp::read_text()
}

pub fn write_text(text: &str) -> Result<()> {
    imp::write_text(text)
}
