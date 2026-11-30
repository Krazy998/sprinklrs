use std::fs;
use std::path::{Path, PathBuf};

use reqwest::header::{ACCEPT, AUTHORIZATION, USER_AGENT};
use semver::Version;
use serde::Deserialize;
use tracing::info;

use crate::verify::{verify_artifact, VerifyError};
use crate::{ReleaseInfo, UpdaterConfig};

#[derive(Debug, thiserror::Error)]
pub enum UpdaterError {
    #[error("HTTP error contacting GitHub Releases: {0}")]
    Http(#[from] reqwest::Error),
    #[error("GitHub API rate limit reached (HTTP {status}); try again later or set optional SPRINKLRS_GITHUB_TOKEN")]
    RateLimited { status: u16 },
    #[error("no release asset found for target `{target}`")]
    AssetNotFound { target: String },
    #[error("artifact verification failed: {0}")]
    Verify(#[from] VerifyError),
    #[error("IO error staging release binary: {0}")]
    Io(#[from] std::io::Error),
}

/// Returns the release artifact target triple matching the compiled architecture.
pub fn current_target_triple() -> &'static str {
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "aarch64-unknown-linux-gnu"
    }
    #[cfg(all(target_os = "linux", target_arch = "arm"))]
    {
        "armv7-unknown-linux-gnueabihf"
    }
    #[cfg(not(any(
        all(target_os = "linux", target_arch = "aarch64"),
        all(target_os = "linux", target_arch = "arm")
    )))]
    {
        "aarch64-unknown-linux-gnu"
    }
}

/// Compares `current_ver` (e.g. `"0.1.0"`) against a GitHub release tag (e.g. `"v0.2.0"`).
pub fn is_newer_version(current_ver: &str, candidate_tag: &str) -> bool {
    let cur = current_ver.trim().trim_start_matches('v');
    let cand = candidate_tag.trim().trim_start_matches('v');
    match (Version::parse(cur), Version::parse(cand)) {
        (Ok(c), Ok(n)) => n > c,
        _ => false,
    }
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    name: Option<String>,
    published_at: Option<String>,
    html_url: String,
    body: Option<String>,
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    url: String,
}

fn build_client() -> Result<reqwest::Client, UpdaterError> {
    Ok(reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()?)
}

/// Queries GitHub Releases `/releases/latest` for `config.repo` and locates the matching
/// binary, `.sha256`, and `.sig` assets.
pub async fn fetch_latest_release(config: &UpdaterConfig) -> Result<ReleaseInfo, UpdaterError> {
    let client = build_client()?;
    let url = format!(
        "https://api.github.com/repos/{}/releases/latest",
        config.repo
    );

    let mut req = client
        .get(&url)
        .header(USER_AGENT, "sprinklrs-updater/0.1")
        .header(ACCEPT, "application/vnd.github+json");
    if let Some(tok) = &config.github_token {
        if !tok.trim().is_empty() {
            req = req.header(AUTHORIZATION, format!("Bearer {}", tok.trim()));
        }
    }

    let resp = req.send().await?;
    let status = resp.status();
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || (status == reqwest::StatusCode::FORBIDDEN
            && resp
                .headers()
                .get("x-ratelimit-remaining")
                .and_then(|v| v.to_str().ok())
                == Some("0"))
    {
        return Err(UpdaterError::RateLimited {
            status: status.as_u16(),
        });
    }
    let release: GhRelease = resp.error_for_status()?.json().await?;
    let target = current_target_triple();
    let bin_name = format!("sprinklrs-{target}");
    let sha_name = format!("{bin_name}.sha256");
    let sig_name = format!("{bin_name}.sig");

    let find = |name: &str| {
        release
            .assets
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.url.clone())
            .ok_or_else(|| UpdaterError::AssetNotFound {
                target: name.to_string(),
            })
    };

    let title = release
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("sprinklrs {}", release.tag_name));

    Ok(ReleaseInfo {
        tag_name: release.tag_name,
        name: title,
        published_at: release.published_at,
        html_url: release.html_url,
        notes: release.body.unwrap_or_default(),
        binary_asset_api_url: find(&bin_name)?,
        sha256_asset_api_url: find(&sha_name)?,
        sig_asset_api_url: find(&sig_name)?,
    })
}

async fn download_asset_bytes(
    client: &reqwest::Client,
    asset_api_url: &str,
    token: Option<&str>,
) -> Result<Vec<u8>, UpdaterError> {
    let mut req = client
        .get(asset_api_url)
        .header(USER_AGENT, "sprinklrs-updater/0.1")
        .header(ACCEPT, "application/octet-stream");
    if let Some(tok) = token {
        if !tok.trim().is_empty() {
            req = req.header(AUTHORIZATION, format!("Bearer {}", tok.trim()));
        }
    }
    let bytes = req.send().await?.error_for_status()?.bytes().await?;
    Ok(bytes.to_vec())
}

/// Downloads the release binary, `.sha256`, and `.sig`, verifies both SHA-256 and Ed25519
/// signature against `public_key_hex`, and writes the verified binary to `staging_dir`.
pub async fn download_and_verify_release(
    config: &UpdaterConfig,
    release: &ReleaseInfo,
    public_key_hex: &str,
    staging_dir: &Path,
) -> Result<PathBuf, UpdaterError> {
    let client = build_client()?;
    let tok = config.github_token.as_deref();

    let payload = download_asset_bytes(&client, &release.binary_asset_api_url, tok).await?;
    let sha_raw = download_asset_bytes(&client, &release.sha256_asset_api_url, tok).await?;
    let sig_raw = download_asset_bytes(&client, &release.sig_asset_api_url, tok).await?;

    let expected_sha = String::from_utf8_lossy(&sha_raw)
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_string();
    let sig_hex = String::from_utf8_lossy(&sig_raw).trim().to_string();

    verify_artifact(&payload, &expected_sha, &sig_hex, public_key_hex)?;

    fs::create_dir_all(staging_dir)?;
    let staged = staging_dir.join(format!("sprinklrs-{}.staged", release.tag_name));
    fs::write(&staged, &payload)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))?;
    }

    info!(
        tag = %release.tag_name,
        bytes = payload.len(),
        path = %staged.display(),
        "verified SHA-256 + Ed25519 signature and staged release binary"
    );
    Ok(staged)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_tags() {
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(!is_newer_version("0.2.0", "v0.2.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
        assert!(!is_newer_version("0.1.0", "not-semver"));
    }
}
