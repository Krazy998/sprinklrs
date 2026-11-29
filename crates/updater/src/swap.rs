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

/// Performs an atomic binary replacement with backup preservation for rollback.
///
/// Refuses to swap if any irrigation valve is currently energized.
pub fn atomic_swap_binary(
    current_bin: &Path,
    staged_bin: &Path,
    active_valve_count: usize,
) -> Result<PathBuf, SwapError> {
    if active_valve_count > 0 {
        return Err(SwapError::ValvesActive {
            active_count: active_valve_count,
        });
    }

    let backup_bin = current_bin.with_extension("prev");
    if current_bin.exists() {
        fs::copy(current_bin, &backup_bin)?;
    }

    // Rename within the same filesystem is atomic on POSIX/Linux.
    fs::rename(staged_bin, current_bin)?;
    Ok(backup_bin)
}

/// Atomically restores the `.prev` backup binary if valves are idle.
pub fn rollback_binary(current_bin: &Path, active_valve_count: usize) -> Result<(), SwapError> {
    if active_valve_count > 0 {
        return Err(SwapError::ValvesActive {
            active_count: active_valve_count,
        });
    }
    let backup_bin = current_bin.with_extension("prev");
    if !backup_bin.exists() {
        return Err(SwapError::BackupNotFound(backup_bin));
    }
    fs::rename(&backup_bin, current_bin)?;
    Ok(())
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

        // Must refuse while valves are active
        let err = atomic_swap_binary(&current, &staged, 1).unwrap_err();
        assert!(matches!(err, SwapError::ValvesActive { active_count: 1 }));
        assert_eq!(fs::read(&current).unwrap(), b"v1-binary");

        // Succeeds when idle
        let backup = atomic_swap_binary(&current, &staged, 0).unwrap();
        assert_eq!(fs::read(&current).unwrap(), b"v2-binary");
        assert_eq!(fs::read(&backup).unwrap(), b"v1-binary");

        // Rollback restores v1
        rollback_binary(&current, 0).unwrap();
        assert_eq!(fs::read(&current).unwrap(), b"v1-binary");

        let _ = fs::remove_dir_all(&dir);
    }
}
