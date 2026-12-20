pub mod backup;
pub mod logs;
pub mod settings;

pub use backup::*;
pub use logs::*;
pub use settings::*;

use directories::ProjectDirs;
use std::path::PathBuf;

/// Resolve the application data directory.
/// Supports portable mode (`feather-data/`, `fchat-rs-data/`, or legacy `horizon-data/` next to
/// the executable), and preserves any existing `fchat-rs` or `horizon-rs` user data directory
/// automatically so settings, logs, and presets carry over seamlessly.
pub fn default_data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in ["feather-data", "fchat-rs-data", "horizon-data"] {
                let portable = dir.join(name);
                if portable.is_dir() {
                    return portable;
                }
            }
        }
    }
    if let Some(proj) = ProjectDirs::from("net", "feather", "feather") {
        let new_dir = proj.data_dir().to_path_buf();
        if !new_dir.exists() {
            for (org, app) in [("fchat-rs", "fchat-rs"), ("fchat-horizon", "horizon-rs")] {
                if let Some(legacy) = ProjectDirs::from("net", org, app) {
                    if legacy.data_dir().is_dir() {
                        return legacy.data_dir().to_path_buf();
                    }
                }
            }
        }
        return new_dir;
    }
    PathBuf::from("./feather-data")
}

/// Sanitize a character or conversation key for safe filesystem paths.
pub fn safe_path_component(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect()
}
