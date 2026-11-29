use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum SwapError {
    #[error("cannot apply update while {active_count} valve(s) are active")]
    ValvesActive { active_count: usize },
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
