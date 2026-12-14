//! Content-addressed files (wallpapers, synced attachments) stored under `blobs/`.
use crate::error::{bad, AppResult};
use base64::Engine;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use tauri::AppHandle;

/// Largest file accepted as a blob.
pub const MAX_BLOB: usize = 25 * 1024 * 1024;

pub fn dir(app: &AppHandle) -> AppResult<PathBuf> {
    let d = crate::data_dir(app)?.join("blobs");
    std::fs::create_dir_all(&d)?;
    Ok(d)
}

pub fn valid_hash(h: &str) -> bool {
    h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn hash(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

pub fn path(app: &AppHandle, h: &str) -> AppResult<PathBuf> {
    if !valid_hash(h) {
        return Err(bad("Invalid file id"));
    }
    Ok(dir(app)?.join(h))
}

pub fn exists(app: &AppHandle, h: &str) -> bool {
    path(app, h).map(|p| p.exists()).unwrap_or(false)
}

pub fn save(app: &AppHandle, bytes: &[u8]) -> AppResult<String> {
    if bytes.len() > MAX_BLOB {
        return Err(bad("That file is too large (25 MB max)"));
    }
    let h = hash(bytes);
    let p = dir(app)?.join(&h);
    if !p.exists() {
        let tmp = p.with_extension("part");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, &p)?;
    }
    Ok(h)
}

pub fn read(app: &AppHandle, h: &str) -> AppResult<Vec<u8>> {
    Ok(std::fs::read(path(app, h)?)?)
}

pub fn mime_of(bytes: &[u8]) -> &'static str {
    match bytes {
        [0xFF, 0xD8, ..] => "image/jpeg",
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [b'G', b'I', b'F', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => "application/octet-stream",
    }
}

pub fn data_url(bytes: &[u8]) -> String {
    format!("data:{};base64,{}", mime_of(bytes), base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// Decode a `data:...;base64,` URL.
pub fn from_data_url(url: &str) -> AppResult<Vec<u8>> {
    let b64 = url.split_once(";base64,").map(|(_, b)| b).ok_or_else(|| bad("Expected an image"))?;
    base64::engine::general_purpose::STANDARD.decode(b64.trim()).map_err(|_| bad("The image data is damaged"))
}
