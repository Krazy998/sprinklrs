//! GitHub Releases signed auto-updater for `Krazy998/sprinklrs`.
//!
//! Polls GitHub Releases (with optional GitHub token support for private forks or higher API rate limits),
//! verifies SHA-256 and an Ed25519 signature against a baked-in public key, defers restarts
//! while any valve is active, and performs atomic binary swap with rollback support.

pub mod github;
pub mod swap;
pub mod verify;

use serde::{Deserialize, Serialize};

/// Canonical GitHub repository targeted by the auto-updater.
pub const GITHUB_REPO: &str = "Krazy998/sprinklrs";

/// Baked-in 32-byte Ed25519 release-signing public key (hex-encoded).
/// Matching private key is stored in GitHub Secret `RELEASE_SIGNING_KEY_HEX`.
/// See `docs/RELEASE_SIGNING.md`.
pub const RELEASE_PUBLIC_KEY_HEX: &str =
    "43ac4c4a6c21bd8ee3b2b06554600d252efde2343b4e262a2aa5a723b47e4750";

/// Configuration for the GitHub Releases updater.
#[derive(Debug, Clone)]
pub struct UpdaterConfig {
    pub repo: String,
    /// Optional GitHub token for private forks or higher GitHub API rate limits.
    pub github_token: Option<String>,
    pub check_interval_secs: u64,
}

impl Default for UpdaterConfig {
    fn default() -> Self {
        Self {
            repo: GITHUB_REPO.to_string(),
            github_token: None,
            check_interval_secs: 6 * 3600,
        }
    }
}

/// Summary of a release discovered on GitHub.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub name: String,
    pub published_at: Option<String>,
    pub html_url: String,
    pub notes: String,
    pub binary_asset_api_url: String,
    pub sha256_asset_api_url: String,
    pub sig_asset_api_url: String,
}

/// Lifecycle state of the updater (mirrored to UI and Home Assistant `update` entity).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate {
        current: String,
    },
    Available {
        current: String,
        latest: String,
        html_url: String,
    },
    Downloading {
        version: String,
    },
    DeferredValvesActive {
        version: String,
    },
    ReadyToRestart {
        version: String,
    },
    Failed {
        reason: String,
    },
}
