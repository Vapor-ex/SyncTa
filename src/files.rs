//! Received files and the queue of files waiting for Apple devices.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Serialize;

use crate::config;

#[derive(Debug, Serialize)]
pub struct QueueItem {
    pub name: String,
    pub size: u64,
    /// Present (true) for photos and videos, so the GetTa shortcut can save them to Photos
    /// with a simple "has any value" check instead of a file-type condition.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub media: bool,
}

/// Photos and videos, judged by file extension.
pub fn is_media(name: &str) -> bool {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(ext.as_str(), "heic" | "heif" | "avif")
        || mime_guess::from_ext(&ext)
            .first()
            .is_some_and(|m| matches!(m.type_().as_str(), "image" | "video"))
}

/// Make an untrusted file name safe for Windows: no path parts, no reserved characters or device names.
pub fn sanitize_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let mut name: String = base
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    name = name.trim().trim_end_matches(['.', ' ']).to_string();
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "LPT1", "LPT2", "LPT3",
    ];
    if name.is_empty() || name == "." || name == ".." || reserved.contains(&stem.as_str()) {
        name = format!("file_{name}").trim_end_matches('.').to_string();
    }
    if name.chars().count() > 200 {
        name = name
            .chars()
            .rev()
            .take(200)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
    }
    name
}

/// Recognise common file types from their first bytes (what iPhones send: HEIC/JPEG photos, MOV videos…).
pub fn sniff_extension(head: &[u8]) -> Option<&'static str> {
    let starts = |sig: &[u8]| head.starts_with(sig);
    if starts(&[0xFF, 0xD8, 0xFF]) {
        return Some("jpg");
    }
    if starts(b"\x89PNG") {
        return Some("png");
    }
    if starts(b"GIF8") {
        return Some("gif");
    }
    if starts(b"%PDF") {
        return Some("pdf");
    }
    if starts(b"PK\x03\x04") {
        return Some("zip");
    }
    if head.len() >= 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        return Some("webp");
    }
    if head.len() >= 12 && &head[4..8] == b"ftyp" {
        return match &head[8..12] {
            b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"mif1" | b"msf1" => {
                Some("heic")
            }
            b"avif" | b"avis" => Some("avif"),
            b"qt  " => Some("mov"),
            b"M4A " => Some("m4a"),
            b"isom" | b"iso2" | b"mp41" | b"mp42" | b"avc1" | b"M4V " => Some("mp4"),
            _ => None,
        };
    }
    None
}

/// File extension for a declared MIME type, e.g. `image/heic` → `heic`.
pub fn extension_for_mime(content_type: &str) -> Option<String> {
    let mime = content_type.split(';').next()?.trim().to_ascii_lowercase();
    let known = match mime.as_str() {
        "image/heic" | "image/heif" => Some("heic"),
        "image/jpeg" => Some("jpg"),
        "video/quicktime" => Some("mov"),
        "text/plain" => Some("txt"),
        "application/octet-stream" | "" => return None,
        _ => None,
    };
    known.map(str::to_string).or_else(|| {
        mime_guess::get_mime_extensions_str(&mime)?
            .first()
            .map(|e| e.to_string())
    })
}

fn has_extension(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| (1..=5).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric()))
}

fn looks_like_text(head: &[u8]) -> bool {
    !head.is_empty()
        && !head.contains(&0)
        && match std::str::from_utf8(head) {
            Ok(_) => true,
            Err(e) => e.error_len().is_none(), // only cut off mid-character at the end of the sample
        }
}

/// Give a received file a usable extension: keep the sender's, else recognise the content,
/// else use the declared type, else `.txt` for text.
pub fn with_extension(name: &str, content_type: Option<&str>, head: &[u8]) -> String {
    if has_extension(name) {
        return name.to_string();
    }
    let ext = sniff_extension(head)
        .map(str::to_string)
        .or_else(|| content_type.and_then(extension_for_mime))
        .or_else(|| looks_like_text(head).then(|| "txt".to_string()));
    match ext {
        Some(ext) => format!("{name}.{ext}"),
        None => name.to_string(),
    }
}

/// `dir/name`, or `dir/name (2).ext`, `dir/name (3).ext`… if it already exists.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .expect("unbounded range")
}

/// Resolve a queue item by name, refusing anything outside the queue folder.
pub fn queue_item_path(name: &str) -> Result<PathBuf> {
    if name.is_empty() || name != sanitize_name(name) {
        bail!("invalid name");
    }
    let path = config::queue_dir().join(name);
    if !path.is_file() {
        bail!("not found");
    }
    Ok(path)
}

pub fn list_queue() -> Result<Vec<QueueItem>> {
    let dir = config::queue_dir();
    fs::create_dir_all(&dir)?;
    let mut items: Vec<(std::time::SystemTime, QueueItem)> = fs::read_dir(&dir)?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            meta.is_file().then(|| {
                (meta.modified().unwrap_or(std::time::UNIX_EPOCH), {
                    let name = e.file_name().to_string_lossy().into_owned();
                    QueueItem {
                        media: is_media(&name),
                        name,
                        size: meta.len(),
                    }
                })
            })
        })
        .collect();
    items.sort_by_key(|(t, _)| *t);
    Ok(items.into_iter().map(|(_, i)| i).collect())
}

/// `syncta send <paths>`: copy files into the queue (used by the right-click menu).
pub fn queue_paths(paths: &[PathBuf]) -> Result<()> {
    let dir = config::queue_dir();
    fs::create_dir_all(&dir)?;
    for src in paths {
        if src.is_dir() {
            eprintln!("skipping folder (not supported yet): {}", src.display());
            continue;
        }
        let name = sanitize_name(
            &src.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        );
        let dst = unique_path(&dir, &name);
        fs::copy(src, &dst).with_context(|| format!("copying {}", src.display()))?;
        println!(
            "queued: {}",
            dst.file_name().unwrap_or_default().to_string_lossy()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_paths_and_reserved_characters() {
        assert_eq!(sanitize_name("../../evil.txt"), "evil.txt");
        assert_eq!(sanitize_name(r"C:\Windows\a:b?.png"), "a_b_.png");
        assert_eq!(sanitize_name("photo.jpg. "), "photo.jpg");
        assert_eq!(sanitize_name("CON.txt"), "file_CON.txt");
        assert_eq!(sanitize_name(""), "file_");
        assert_eq!(sanitize_name("照片 1.heic"), "照片 1.heic");
    }

    #[test]
    fn unique_path_adds_counter() {
        let dir = std::env::temp_dir().join(format!("syncta-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.txt"), "x").unwrap();
        fs::write(dir.join("a (2).txt"), "x").unwrap();
        assert_eq!(unique_path(&dir, "a.txt"), dir.join("a (3).txt"));
        assert_eq!(unique_path(&dir, "b.txt"), dir.join("b.txt"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn names_get_extensions_from_content() {
        let heic = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic";
        assert_eq!(with_extension("IMG_1234", None, heic), "IMG_1234.heic");
        assert_eq!(
            with_extension("IMG_1234", Some("image/heic"), b""),
            "IMG_1234.heic"
        );
        assert_eq!(
            with_extension("photo", None, &[0xFF, 0xD8, 0xFF, 0xE0]),
            "photo.jpg"
        );
        assert_eq!(
            with_extension("clip", None, b"\0\0\0\x14ftypqt  "),
            "clip.mov"
        );
        assert_eq!(
            with_extension("note", None, "你好 world".as_bytes()),
            "note.txt"
        );
        assert_eq!(
            with_extension("IMG_1234.HEIC", Some("image/jpeg"), b""),
            "IMG_1234.HEIC"
        );
        assert_eq!(
            with_extension("blob", Some("application/octet-stream"), &[0, 1, 2]),
            "blob"
        );
        assert_eq!(
            extension_for_mime("application/pdf; charset=binary").as_deref(),
            Some("pdf")
        );
    }

    #[test]
    fn media_detection() {
        for m in ["IMG_1.HEIC", "a.jpg", "b.png", "c.mov", "d.mp4", "e.webp"] {
            assert!(is_media(m), "{m} should be media");
        }
        for f in ["report.pdf", "notes.txt", "archive.zip", "noext"] {
            assert!(!is_media(f), "{f} should not be media");
        }
    }

    #[test]
    fn queue_lookup_rejects_traversal() {
        assert!(queue_item_path("..\\secret").is_err());
        assert!(queue_item_path("a/b").is_err());
        assert!(queue_item_path("").is_err());
    }
}
