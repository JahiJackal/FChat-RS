//! Safe in-app self-update installer for Linux AppImage and Windows `.zip` builds:
//! - Optional pre-update Horizon-compatible backup
//! - Streaming download with live progress callbacks
//! - SHA-256 verification against `SHA256SUMS.txt` when published in the release
//! - Atomic binary replacement and clean relaunch

use super::{ReleaseAsset, ReleaseInfo, UpdateInstallPhase};
use fchat_protocol::CLIENT_VERSION;
use fchat_storage::{
    export_backup, inspect_local_backup_data, BackupExportOptions, LogStore, SettingsStore,
};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallTarget {
    /// Running from a Linux AppImage (`$APPIMAGE` env var points to the `.AppImage` file).
    LinuxAppImage(PathBuf),
    /// Running on Windows (`feather.exe` replaced from the release `.zip`).
    WindowsZipExe(PathBuf),
    /// Running from a macOS `.app` bundle (`Feather.app` replaced from the release `.zip`).
    MacOsAppBundle(PathBuf),
}

impl InstallTarget {
    pub fn relaunch_path(&self) -> PathBuf {
        match self {
            Self::LinuxAppImage(p) | Self::WindowsZipExe(p) | Self::MacOsAppBundle(p) => p.clone(),
        }
    }
}

/// Detect whether the currently running Feather binary supports one-click in-app self-update
/// for the given GitHub release, returning the target path and matching release asset.
pub fn detect_install_target(rel: &ReleaseInfo) -> Option<(InstallTarget, ReleaseAsset)> {
    #[cfg(target_os = "linux")]
    {
        let appimage_path = std::env::var_os("APPIMAGE").map(PathBuf::from)?;
        if !appimage_path.is_file() {
            return None;
        }
        let asset = rel
            .assets
            .iter()
            .find(|a| a.name.to_ascii_lowercase().ends_with(".appimage"))?
            .clone();
        Some((InstallTarget::LinuxAppImage(appimage_path), asset))
    }

    #[cfg(target_os = "windows")]
    {
        let exe_path = std::env::current_exe().ok()?;
        let asset = rel
            .assets
            .iter()
            .find(|a| {
                let low = a.name.to_ascii_lowercase();
                low.contains("windows") && low.ends_with(".zip")
            })?
            .clone();
        Some((InstallTarget::WindowsZipExe(exe_path), asset))
    }

    #[cfg(target_os = "macos")]
    {
        let exe_path = std::env::current_exe().ok()?;
        // Resolve `.../Feather.app/Contents/MacOS/feather` -> `.../Feather.app`
        let app_bundle = exe_path
            .ancestors()
            .find(|p| p.extension().and_then(|e| e.to_str()) == Some("app"))?
            .to_path_buf();
        let asset = rel
            .assets
            .iter()
            .find(|a| {
                let low = a.name.to_ascii_lowercase();
                low.contains("macos") && low.ends_with(".zip")
            })?
            .clone();
        Some((InstallTarget::MacOsAppBundle(app_bundle), asset))
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = rel;
        None
    }
}

/// Clean up any leftover `feather.exe.old` file from a previous Windows self-update.
pub fn cleanup_old_windows_binary() {
    #[cfg(target_os = "windows")]
    {
        if let Ok(exe) = std::env::current_exe() {
            let old = exe.with_extension("exe.old");
            if old.exists() {
                let _ = fs::remove_file(old);
            }
        }
    }
}

/// Parse a standard `sha256sum` file (`<hex>  <filename>`) and return the expected hash for `asset_name`.
pub fn parse_sha256sums(text: &str, asset_name: &str) -> Option<String> {
    let target_low = asset_name.trim().to_ascii_lowercase();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(raw_name) = parts.next() else {
            continue;
        };
        let clean_name = raw_name
            .trim_start_matches('*')
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(raw_name)
            .to_ascii_lowercase();
        if clean_name == target_low && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// Verify SHA-256 digest of `bytes` against an expected lowercase hex string.
pub fn verify_sha256(bytes: &[u8], expected_hex: &str) -> Result<(), String> {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let actual = hex::encode(hasher.finalize());
    if actual.eq_ignore_ascii_case(expected_hex.trim()) {
        Ok(())
    } else {
        Err(format!(
            "SHA-256 mismatch (expected {}…, got {}…)",
            &expected_hex[..expected_hex.len().min(12)],
            &actual[..12]
        ))
    }
}

/// Extract `feather.exe` from a Windows release `.zip` archive in memory.
pub fn extract_windows_exe_from_zip(zip_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(zip_bytes)).map_err(|e| format!("Invalid update ZIP: {e}"))?;
    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading ZIP entry: {e}"))?;
        let name = file.name().to_ascii_lowercase();
        if name == "feather.exe" || name.ends_with("/feather.exe") || name.ends_with("\\feather.exe") {
            let mut out = Vec::with_capacity(file.size() as usize);
            file.read_to_end(&mut out)
                .map_err(|e| format!("Failed extracting feather.exe: {e}"))?;
            if out.is_empty() {
                return Err("Extracted feather.exe is empty.".into());
            }
            return Ok(out);
        }
    }
    Err("Could not find feather.exe inside the downloaded release ZIP.".into())
}

/// Execute the full self-update pipeline:
/// 1. Pre-update backup (best-effort)
/// 2. Stream download with live progress callbacks
/// 3. Verify SHA-256 if `SHA256SUMS.txt` is published on the release
/// 4. Atomically swap the binary on disk
pub async fn run_self_update<F>(
    rel: ReleaseInfo,
    target: InstallTarget,
    asset: ReleaseAsset,
    data_dir: PathBuf,
    backup_dir: Option<PathBuf>,
    mut report: F,
) where
    F: FnMut(UpdateInstallPhase) + Send + 'static,
{
    // 1. Pre-update backup (non-fatal safeguard inspired by Horizon)
    report(UpdateInstallPhase::BackingUp);
    let data_dir_bk = data_dir.clone();
    let backup_dir_bk = backup_dir.clone();
    let tag_bk = rel.tag_name.clone();
    let _ = tokio::task::spawn_blocking(move || {
        let dir = backup_dir_bk.unwrap_or_else(|| data_dir_bk.join("backups"));
        if fs::create_dir_all(&dir).is_ok() {
            let safe_tag: String = tag_bk
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
                .collect();
            let dest = dir.join(format!(
                "pre-update-v{CLIENT_VERSION}-to-{safe_tag}.zip"
            ));
            let store = SettingsStore::new(data_dir_bk.clone());
            let general = store.load_general();
            let log_root = general
                .custom_log_dir
                .clone()
                .unwrap_or_else(|| data_dir_bk.clone());
            let log_store = LogStore::new(log_root);
            let inv = inspect_local_backup_data(&store, &log_store);
            let mut opts = BackupExportOptions::all_from_inventory(&inv);
            opts.include_logs = false;
            let _ = export_backup(&dest, &opts, &log_store, &store, &general);
        }
    })
    .await;

    // 2. Download the release asset with streaming progress
    let client = match reqwest::Client::builder()
        .user_agent(format!("Feather/{CLIENT_VERSION}"))
        .timeout(std::time::Duration::from_secs(180))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            report(UpdateInstallPhase::Failed(format!("HTTP client error: {e}")));
            return;
        }
    };

    let mut resp = match client.get(&asset.browser_download_url).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            report(UpdateInstallPhase::Failed(format!(
                "Download failed with HTTP {}",
                r.status()
            )));
            return;
        }
        Err(e) => {
            report(UpdateInstallPhase::Failed(format!("Download failed: {e}")));
            return;
        }
    };

    let total = resp.content_length().unwrap_or(asset.size);
    let mut downloaded: u64 = 0;
    let mut bytes = Vec::with_capacity(total as usize);
    report(UpdateInstallPhase::Downloading { downloaded: 0, total });

    while let Ok(Some(chunk)) = resp.chunk().await {
        bytes.extend_from_slice(&chunk);
        downloaded += chunk.len() as u64;
        report(UpdateInstallPhase::Downloading { downloaded, total });
    }

    if bytes.is_empty() {
        report(UpdateInstallPhase::Failed(
            "Downloaded update file was empty.".into(),
        ));
        return;
    }

    // 3. Verify SHA-256 checksum if SHA256SUMS.txt is published in the release
    if let Some(sums_url) = &rel.sha256sums_url {
        report(UpdateInstallPhase::Verifying);
        if let Ok(sums_resp) = client.get(sums_url).send().await {
            if sums_resp.status().is_success() {
                if let Ok(sums_text) = sums_resp.text().await {
                    if let Some(expected) = parse_sha256sums(&sums_text, &asset.name) {
                        if let Err(err) = verify_sha256(&bytes, &expected) {
                            report(UpdateInstallPhase::Failed(err));
                            return;
                        }
                    }
                }
            }
        }
    }

    // 4. Atomically install the new binary
    report(UpdateInstallPhase::Installing);
    let relaunch_path = target.relaunch_path();
    let install_res = tokio::task::spawn_blocking(move || apply_binary_swap(&target, &bytes))
        .await
        .map_err(|e| format!("Install task failed: {e}"))
        .and_then(|r| r);

    match install_res {
        Ok(()) => report(UpdateInstallPhase::ReadyToRestart { relaunch_path }),
        Err(err) => report(UpdateInstallPhase::Failed(err)),
    }
}

fn apply_binary_swap(target: &InstallTarget, downloaded: &[u8]) -> Result<(), String> {
    match target {
        InstallTarget::LinuxAppImage(appimage_path) => {
            let parent = appimage_path
                .parent()
                .ok_or_else(|| "Invalid AppImage path.".to_string())?;
            let tmp_path = parent.join(format!(
                ".{}.new",
                appimage_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("feather.AppImage")
            ));
            fs::write(&tmp_path, downloaded)
                .map_err(|e| format!("Failed writing new AppImage: {e}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let perms = fs::Permissions::from_mode(0o755);
                fs::set_permissions(&tmp_path, perms)
                    .map_err(|e| format!("Failed setting executable bit: {e}"))?;
            }
            fs::rename(&tmp_path, appimage_path)
                .map_err(|e| format!("Failed replacing AppImage: {e}"))?;
            Ok(())
        }
        InstallTarget::WindowsZipExe(exe_path) => {
            let exe_bytes = extract_windows_exe_from_zip(downloaded)?;
            let tmp_path = exe_path.with_extension("exe.new");
            let old_path = exe_path.with_extension("exe.old");
            fs::write(&tmp_path, exe_bytes)
                .map_err(|e| format!("Failed writing new feather.exe: {e}"))?;
            if old_path.exists() {
                let _ = fs::remove_file(&old_path);
            }
            fs::rename(exe_path, &old_path)
                .map_err(|e| format!("Failed moving current feather.exe aside: {e}"))?;
            if let Err(e) = fs::rename(&tmp_path, exe_path) {
                // Roll back so the user is never left without a binary
                let _ = fs::rename(&old_path, exe_path);
                return Err(format!("Failed moving new feather.exe into place: {e}"));
            }
            Ok(())
        }
        InstallTarget::MacOsAppBundle(app_path) => {
            let parent = app_path
                .parent()
                .ok_or_else(|| "Invalid macOS .app path.".to_string())?;
            let stage_dir = parent.join(format!(".feather-update-{}", uuid::Uuid::new_v4().simple()));
            fs::create_dir_all(&stage_dir)
                .map_err(|e| format!("Failed creating staging directory: {e}"))?;
            let zip_path = stage_dir.join("update.zip");
            fs::write(&zip_path, downloaded)
                .map_err(|e| format!("Failed writing update ZIP: {e}"))?;

            let unpack = std::process::Command::new("ditto")
                .args(["-x", "-k"])
                .arg(&zip_path)
                .arg(&stage_dir)
                .status()
                .map_err(|e| format!("Failed launching ditto to unpack update: {e}"))?;
            if !unpack.success() {
                let _ = fs::remove_dir_all(&stage_dir);
                return Err("Failed unpacking macOS update archive.".into());
            }

            let new_app = fs::read_dir(&stage_dir)
                .ok()
                .and_then(|rd| {
                    rd.flatten()
                        .map(|e| e.path())
                        .find(|p| p.extension().and_then(|e| e.to_str()) == Some("app"))
                })
                .ok_or_else(|| {
                    let _ = fs::remove_dir_all(&stage_dir);
                    "Could not find Feather.app inside update archive.".to_string()
                })?;

            let old_app = parent.join(format!(
                ".{}.old",
                app_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Feather.app")
            ));
            if old_app.exists() {
                let _ = fs::remove_dir_all(&old_app);
            }
            fs::rename(app_path, &old_app)
                .map_err(|e| format!("Failed moving current Feather.app aside: {e}"))?;
            if let Err(e) = fs::rename(&new_app, app_path) {
                let _ = fs::rename(&old_app, app_path);
                let _ = fs::remove_dir_all(&stage_dir);
                return Err(format!("Failed installing new Feather.app: {e}"));
            }
            let _ = fs::remove_dir_all(&old_app);
            let _ = fs::remove_dir_all(&stage_dir);
            Ok(())
        }
    }
}

/// Spawn the newly installed binary detached so the current process can exit cleanly.
pub fn relaunch_binary(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    if path.extension().and_then(|e| e.to_str()) == Some("app") {
        return std::process::Command::new("open")
            .arg("-n")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Failed to relaunch {}: {e}", path.display()));
    }

    std::process::Command::new(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to relaunch {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_and_verify_sha256sums() {
        let payload = b"hello feather update";
        let mut hasher = Sha256::new();
        hasher.update(payload);
        let expected = hex::encode(hasher.finalize());

        let sums = format!(
            "{expected}  Feather-v0.9.2-x86_64.AppImage\n\
             aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa *Feather-v0.9.2-windows-x86_64.zip\n"
        );
        let found = parse_sha256sums(&sums, "Feather-v0.9.2-x86_64.AppImage").expect("found");
        assert_eq!(found, expected);
        assert!(verify_sha256(payload, &found).is_ok());
        assert!(verify_sha256(b"tampered", &found).is_err());
    }

    #[test]
    fn test_extract_windows_exe_from_zip() {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            zw.start_file("feather.exe", zip::write::SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut zw, b"MZ-FAKE-EXE").unwrap();
            zw.finish().unwrap();
        }
        let extracted = extract_windows_exe_from_zip(&buf.into_inner()).expect("extract exe");
        assert_eq!(extracted, b"MZ-FAKE-EXE");
    }
}
