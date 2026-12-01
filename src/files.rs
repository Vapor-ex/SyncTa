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
                (
                    meta.modified().unwrap_or(std::time::UNIX_EPOCH),
                    QueueItem {
                        name: e.file_name().to_string_lossy().into_owned(),
                        size: meta.len(),
                    },
                )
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
    fn queue_lookup_rejects_traversal() {
        assert!(queue_item_path("..\\secret").is_err());
        assert!(queue_item_path("a/b").is_err());
        assert!(queue_item_path("").is_err());
    }
}
