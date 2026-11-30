use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum SwapError {
    #[error("cannot apply update while {active_count} valve(s) are active")]
    ValvesActive { active_count: usize },
    #[error("backup binary not found for rollback: {0}")]
    BackupNotFound(PathBuf),
    #[error("filesystem error during atomic swap: {0}")]
    Io(#[from] std::io::Error),
}

/// Ensures executable permissions (`0o755`) on Unix binaries.
#[cfg(unix)]
fn set_executable(path: &Path) -> Result<(), std::io::Error> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn set_executable(_path: &Path) -> Result<(), std::io::Error> {
    Ok(())
}

fn prev_version_path(current_bin: &Path) -> PathBuf {
    current_bin.with_extension("prev.version")
}

/// Returns `(rollback_available, rollback_version)` for the backup `.prev` binary beside `current_bin`.
pub fn rollback_info(current_bin: &Path) -> (bool, Option<String>) {
    let backup_bin = current_bin.with_extension("prev");
    if !backup_bin.exists() {
        return (false, None);
    }
    let version = fs::read_to_string(prev_version_path(current_bin))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    (true, version)
}

/// Performs an atomic binary replacement with backup preservation for rollback.
///
/// Refuses to swap if any irrigation valve is currently energized.
/// Records `previous_version` beside the `.prev` backup so the UI can display the exact
/// version a rollback will restore.
pub fn atomic_swap_binary(
    current_bin: &Path,
    staged_bin: &Path,
    active_valve_count: usize,
    previous_version: &str,
) -> Result<PathBuf, SwapError> {
    if active_valve_count > 0 {
        return Err(SwapError::ValvesActive {
            active_count: active_valve_count,
        });
    }

    let backup_bin = current_bin.with_extension("prev");
    if current_bin.exists() {
        fs::copy(current_bin, &backup_bin)?;
        let _ = set_executable(&backup_bin);
        let ver_str = if previous_version.starts_with('v') {
            previous_version.to_string()
        } else {
            format!("v{previous_version}")
        };
        let _ = fs::write(prev_version_path(current_bin), ver_str);
    }

    // Try direct atomic rename first; if EXDEV (cross-device / systemd bind-mount boundary),
    // copy into a sibling file in `current_bin`'s directory and atomically rename from there.
    match fs::rename(staged_bin, current_bin) {
        Ok(()) => {
            set_executable(current_bin)?;
            Ok(backup_bin)
        }
        Err(err) if err.raw_os_error() == Some(18) => {
            let sibling_tmp = current_bin.with_extension("new");
            fs::copy(staged_bin, &sibling_tmp)?;
            set_executable(&sibling_tmp)?;
            if let Ok(f) = fs::File::open(&sibling_tmp) {
                let _ = f.sync_all();
            }
            fs::rename(&sibling_tmp, current_bin)?;
            let _ = fs::remove_file(staged_bin);
            Ok(backup_bin)
        }
        Err(err) => Err(SwapError::Io(err)),
    }
}

/// Atomically restores the `.prev` backup binary if valves are idle, returning the restored version if known.
pub fn rollback_binary(
    current_bin: &Path,
    active_valve_count: usize,
) -> Result<Option<String>, SwapError> {
    if active_valve_count > 0 {
        return Err(SwapError::ValvesActive {
            active_count: active_valve_count,
        });
    }
    let backup_bin = current_bin.with_extension("prev");
    if !backup_bin.exists() {
        return Err(SwapError::BackupNotFound(backup_bin));
    }
    let (_, prev_ver) = rollback_info(current_bin);
    fs::rename(&backup_bin, current_bin)?;
    set_executable(current_bin)?;
    let _ = fs::remove_file(prev_version_path(current_bin));
    Ok(prev_ver)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swap_refuses_when_valves_active_and_rolls_back_cleanly() {
        let dir = std::env::temp_dir().join(format!("sprinklrs-swap-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let current = dir.join("sprinklrs");
        let staged = dir.join("sprinklrs.staged");
        fs::write(&current, b"v1-binary").unwrap();
        fs::write(&staged, b"v2-binary").unwrap();

        assert_eq!(rollback_info(&current), (false, None));

        // Must refuse while valves are active
        let err = atomic_swap_binary(&current, &staged, 1, "0.1.4").unwrap_err();
        assert!(matches!(err, SwapError::ValvesActive { active_count: 1 }));
        assert_eq!(fs::read(&current).unwrap(), b"v1-binary");

        // Succeeds when idle and records rollback version
        let backup = atomic_swap_binary(&current, &staged, 0, "0.1.4").unwrap();
        assert_eq!(fs::read(&current).unwrap(), b"v2-binary");
        assert_eq!(fs::read(&backup).unwrap(), b"v1-binary");
        assert_eq!(rollback_info(&current), (true, Some("v0.1.4".to_string())));

        // Rollback restores v1 and returns previous version label
        let restored_ver = rollback_binary(&current, 0).unwrap();
        assert_eq!(restored_ver, Some("v0.1.4".to_string()));
        assert_eq!(fs::read(&current).unwrap(), b"v1-binary");
        assert_eq!(rollback_info(&current), (false, None));

        let _ = fs::remove_dir_all(&dir);
    }
}
