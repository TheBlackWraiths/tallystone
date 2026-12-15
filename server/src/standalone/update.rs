//! Automatic updates for the standalone server.
//!
//! Checks the project's GitHub releases, downloads the server for this
//! platform and installs it only if it carries a valid signature from the
//! project's release key (the same key the desktop app's updates use).

use base64::Engine;
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tallystone_server::VERSION;

const LATEST: &str = "https://api.github.com/repos/TheBlackWraiths/tallystone/releases/latest";
/// Public half of the release signing key (from the app's updater config).
const PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDQxRkExNENGQzkzNkIyRkIKUldUN3NqYkp6eFQ2UWR4eEJiSTJNMVJFNUJGOERGOXJHVFczdmtHM2RUVk13N1FNQ09FUjdsN24K";
const MAX_DOWNLOAD: u64 = 200 * 1024 * 1024;

fn asset_name() -> Option<&'static str> {
    if cfg!(all(windows, target_arch = "x86_64")) {
        Some("tallystone-server-windows-x64.exe")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("tallystone-server-linux-x64")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("tallystone-server-macos-arm64")
    } else {
        None
    }
}

fn parse_version(v: &str) -> Vec<u64> {
    v.trim_start_matches('v').split(['.', '-']).take(3).map(|p| p.parse().unwrap_or(0)).collect()
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    parse_version(latest) > parse_version(current)
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(60)).user_agent(&format!("tallystone-server/{VERSION}")).build()
}

fn download(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, String> {
    let resp = agent.get(url).call().map_err(|e| format!("Download failed: {e}"))?;
    let mut bytes = Vec::new();
    resp.into_reader().take(MAX_DOWNLOAD).read_to_end(&mut bytes).map_err(|e| format!("Download failed: {e}"))?;
    Ok(bytes)
}

/// Check the signature the release workflow made with `tauri signer sign`.
pub fn verify(bytes: &[u8], sig_file: &str) -> Result<(), String> {
    let b64 = base64::engine::general_purpose::STANDARD;
    let pk_text = String::from_utf8(b64.decode(PUBKEY).map_err(|_| "bad key")?).map_err(|_| "bad key")?;
    let pk = minisign_verify::PublicKey::decode(&pk_text).map_err(|e| format!("bad key: {e}"))?;
    let sig_text = String::from_utf8(b64.decode(sig_file.trim()).map_err(|_| "The update's signature is unreadable")?).map_err(|_| "The update's signature is unreadable")?;
    let sig = minisign_verify::Signature::decode(&sig_text).map_err(|_| "The update's signature is unreadable")?;
    pk.verify(bytes, &sig, true).map_err(|_| "The update's signature doesn't match the release key; not installing it".to_string())
}

/// Leftover from the last update (Windows can't delete a running program).
pub fn cleanup() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_path(&exe));
    }
}

fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("old")
}

/// Swap the running program for `bytes`. The new version runs after a restart.
fn replace_self(mut bytes: Vec<u8>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    if super::windows::is_tray_copy() {
        // Keep the tray copy windowed, and refresh the command-line copy next to it.
        let cli = exe.with_file_name(super::windows::CLI_EXE);
        let _ = std::fs::write(&cli, &bytes);
        super::windows::make_windowed(&mut bytes)?;
    }
    let new = exe.with_extension("new");
    std::fs::write(&new, &bytes).map_err(|e| format!("Couldn't save the update: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    #[cfg(windows)]
    {
        // A running program can be renamed but not overwritten.
        let old = old_path(&exe);
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&exe, &old).map_err(|e| format!("Couldn't replace the server: {e}"))?;
    }
    std::fs::rename(&new, &exe).map_err(|e| format!("Couldn't replace the server: {e}"))?;
    Ok(())
}

/// Check once. Ok(Some(version)) when a newer version was installed.
pub fn check_and_install() -> Result<Option<String>, String> {
    let asset = asset_name().ok_or("Automatic updates aren't available for this platform")?;
    let agent = agent();
    let rel: Value = agent
        .get(LATEST)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Couldn't check for updates: {e}"))?
        .into_json()
        .map_err(|e| format!("Couldn't check for updates: {e}"))?;
    let tag = rel["tag_name"].as_str().unwrap_or("");
    if tag.is_empty() || !is_newer(tag, VERSION) {
        return Ok(None);
    }
    let url_of = |name: &str| -> Option<String> {
        rel["assets"].as_array()?.iter().find(|a| a["name"].as_str() == Some(name))?["browser_download_url"].as_str().map(String::from)
    };
    let bin_url = url_of(asset).ok_or_else(|| format!("Release {tag} has no server for this platform"))?;
    let sig_url = url_of(&format!("{asset}.sig")).ok_or_else(|| format!("Release {tag} isn't signed; not installing it"))?;
    let sig = String::from_utf8(download(&agent, &sig_url)?).map_err(|_| "The update's signature is unreadable")?;
    let bytes = download(&agent, &bin_url)?;
    verify(&bytes, &sig)?;
    replace_self(bytes)?;
    Ok(Some(tag.trim_start_matches('v').to_string()))
}

/// Status shown in the owner's panel.
pub fn status(state: &str, latest: Option<&str>, error: Option<&str>) -> Value {
    json!({ "state": state, "current": VERSION, "latest": latest, "error": error, "checkedAt": tallystone_server::store::now() })
}

/// Background checker: soon after start, then every 6 hours, or when the owner
/// asks. Returns through `on_installed` when a new version is in place.
pub fn spawn(auto: bool, on_installed: impl Fn(String) + Send + 'static) {
    std::thread::spawn(move || {
        let mut next = std::time::Instant::now() + Duration::from_secs(90);
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let asked = tallystone_server::take_update_check();
            if !asked && (!auto || std::time::Instant::now() < next) {
                continue;
            }
            next = std::time::Instant::now() + Duration::from_secs(6 * 3600);
            tallystone_server::set_update_status(status("checking", None, None));
            match check_and_install() {
                Ok(None) => tallystone_server::set_update_status(status("current", Some(VERSION), None)),
                Ok(Some(v)) => {
                    tallystone_server::set_update_status(status("installed", Some(&v), None));
                    on_installed(v);
                    return;
                }
                Err(e) => tallystone_server::set_update_status(status("error", None, Some(&e))),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.3.0", "0.2.0"));
        assert!(is_newer("0.2.10", "0.2.9"));
        assert!(!is_newer("v0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
    }

    /// Run with TS_VERIFY_FILE=<file> (and <file>.sig next to it, made with
    /// `tauri signer sign`) to check a real signature: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn accepts_release_signature() {
        let file = std::env::var("TS_VERIFY_FILE").expect("TS_VERIFY_FILE");
        let bytes = std::fs::read(&file).unwrap();
        let sig = std::fs::read_to_string(format!("{file}.sig")).unwrap();
        verify(&bytes, &sig).expect("signature should verify");
        let mut tampered = bytes.clone();
        tampered[0] ^= 1;
        assert!(verify(&tampered, &sig).is_err());
    }

    #[test]
    fn rejects_bad_signatures() {
        assert!(verify(b"hello", "not base64!").is_err());
        let fake = base64::engine::general_purpose::STANDARD.encode("untrusted comment: x\nRUQ=\ntrusted comment: y\nAA==\n");
        assert!(verify(b"hello", &fake).is_err());
    }
}
