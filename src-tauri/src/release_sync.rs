//! Verified GitHub Releases downloader for `xgpu-agent` binaries from `TBS093A/render-app-scripts`.
//!
//! Security invariant (SEC05/SEC08): Every downloaded binary is verified against its published
//! `.sha256` digest before being atomically moved into place; mismatched digests are rejected and
//! never executed.

use crate::config_store::managed_agent_binary_path;
use crate::domain::{ReleaseInfo, SyncResult};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    prerelease: bool,
    draft: bool,
    published_at: Option<String>,
    assets: Vec<GhAsset>,
}

/// Canonical release asset filename for a target `(os, arch)` pair.
pub fn expected_asset_name(os: &str, arch: &str) -> Result<String, String> {
    let go_os = match os {
        "windows" => "windows",
        "linux" => "linux",
        other => return Err(format!("Unsupported OS for xgpu-agent release: {other}")),
    };
    let go_arch = match arch {
        "x86_64" | "amd64" => "amd64",
        "aarch64" | "arm64" => "arm64",
        other => return Err(format!("Unsupported architecture: {other}")),
    };
    let ext = if go_os == "windows" { ".exe" } else { "" };
    Ok(format!("xgpu-agent-{go_os}-{go_arch}{ext}"))
}

/// Extract the 64-character hex SHA-256 hash from a standard `sha256sum` file.
pub fn parse_sha256_file(contents: &str) -> Result<String, String> {
    let token = contents
        .split_whitespace()
        .next()
        .ok_or_else(|| "Empty .sha256 file".to_string())?
        .to_lowercase();
    if token.len() != 64 || !token.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("Invalid SHA-256 digest format: {token}"));
    }
    Ok(token)
}

/// Verify raw bytes against an expected lowercase hex SHA-256 digest.
pub fn verify_sha256(bytes: &[u8], expected_hex: &str) -> Result<String, String> {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let actual = hex::encode(hasher.finalize());
    let expected = expected_hex.trim().to_lowercase();
    if actual != expected {
        return Err(format!(
            "SHA-256 verification failed: expected {expected}, got {actual}"
        ));
    }
    Ok(actual)
}

pub async fn check_latest_release(
    repo: &str,
    include_prerelease: bool,
) -> Result<ReleaseInfo, String> {
    let asset_name = expected_asset_name(std::env::consts::OS, std::env::consts::ARCH)?;
    let sha_name = format!("{asset_name}.sha256");

    let url = format!("https://api.github.com/repos/{repo}/releases");
    let client = reqwest::Client::builder()
        .user_agent("xgpu-desktop/0.1.0")
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("HTTP client init failed: {e}"))?;

    let releases: Vec<GhRelease> = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Failed to query GitHub releases: {e}"))?
        .error_for_status()
        .map_err(|e| format!("GitHub API error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Invalid GitHub releases JSON: {e}"))?;

    for rel in releases {
        if rel.draft || (!include_prerelease && rel.prerelease) {
            continue;
        }
        if let Some(asset) = rel.assets.iter().find(|a| a.name == asset_name) {
            let sha_url = rel
                .assets
                .iter()
                .find(|a| a.name == sha_name)
                .map(|a| a.browser_download_url.clone());
            return Ok(ReleaseInfo {
                tag: rel.tag_name,
                asset_name: asset.name.clone(),
                download_url: asset.browser_download_url.clone(),
                sha256_url: sha_url,
                published_at: rel.published_at,
            });
        }
    }
    Err(format!(
        "No published release in {repo} contains asset {asset_name}"
    ))
}

pub async fn download_and_install_release(
    release: &ReleaseInfo,
    target_path: Option<&Path>,
) -> Result<SyncResult, String> {
    let sha_url = release
        .sha256_url
        .as_deref()
        .ok_or_else(|| "Refusing to install agent release without published .sha256 checksum".to_string())?;

    let client = reqwest::Client::builder()
        .user_agent("xgpu-desktop/0.1.0")
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| format!("HTTP client init failed: {e}"))?;

    let sha_text = client
        .get(sha_url)
        .send()
        .await
        .map_err(|e| format!("Download .sha256 failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Checksum HTTP error: {e}"))?
        .text()
        .await
        .map_err(|e| format!("Read .sha256 failed: {e}"))?;
    let expected = parse_sha256_file(&sha_text)?;

    let bytes = client
        .get(&release.download_url)
        .send()
        .await
        .map_err(|e| format!("Download binary failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Binary HTTP error: {e}"))?
        .bytes()
        .await
        .map_err(|e| format!("Read binary failed: {e}"))?;

    let verified_hex = verify_sha256(&bytes, &expected)?;

    let dest = target_path
        .map(Path::to_path_buf)
        .unwrap_or_else(managed_agent_binary_path);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Create bin dir failed: {e}"))?;
    }
    let tmp_path = dest.with_extension("download.tmp");
    fs::write(&tmp_path, &bytes).map_err(|e| format!("Write temp binary failed: {e}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("chmod +x failed: {e}"))?;
    }

    fs::rename(&tmp_path, &dest).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Atomic install rename failed: {e}")
    })?;

    Ok(SyncResult {
        tag: release.tag.clone(),
        installed_path: dest.to_string_lossy().to_string(),
        sha256: verified_hex,
        verified: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_windows_and_linux_asset_names() {
        assert_eq!(
            expected_asset_name("windows", "x86_64").unwrap(),
            "xgpu-agent-windows-amd64.exe"
        );
        assert_eq!(
            expected_asset_name("linux", "x86_64").unwrap(),
            "xgpu-agent-linux-amd64"
        );
        assert_eq!(
            expected_asset_name("linux", "aarch64").unwrap(),
            "xgpu-agent-linux-arm64"
        );
    }

    #[test]
    fn verifies_sha256_and_rejects_tampered_payload() {
        let payload = b"xgpu-agent-binary-bytes";
        let mut h = Sha256::new();
        h.update(payload);
        let good_hex = hex::encode(h.finalize());
        let parsed = parse_sha256_file(&format!("{good_hex}  xgpu-agent-windows-amd64.exe\n"))
            .unwrap();
        assert_eq!(verify_sha256(payload, &parsed).unwrap(), good_hex);
        assert!(verify_sha256(b"tampered", &parsed).is_err());
    }
}
