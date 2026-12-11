//! Verified GitHub Releases downloader for `xgpu-agent` binaries from `TBS093A/render-app-scripts`.
//!
//! Security invariant (SEC05/SEC08): Every downloaded binary is verified against its published
//! `.sha256` digest before being atomically moved into place; mismatched digests are rejected and
//! never executed. Supports both public repositories and private repositories via GitHub PAT
//! (`Authorization: Bearer <token>` + `Accept: application/octet-stream` on API asset URLs).

use crate::config_store::managed_agent_binary_path;
use crate::domain::{ReleaseInfo, SyncResult};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    url: String,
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

/// Resolve an optional GitHub token from explicit config first, then `GITHUB_TOKEN` / `GH_TOKEN`.
pub fn resolve_github_token(explicit: Option<&str>) -> Option<String> {
    if let Some(tok) = explicit {
        let trimmed = tok.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    for env_key in ["GITHUB_TOKEN", "GH_TOKEN"] {
        if let Ok(val) = std::env::var(env_key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Choose the proper asset download URL: private repos MUST use the GitHub API asset endpoint
/// (`asset.url` with `Accept: application/octet-stream` + Bearer token), while public repos can
/// use `browser_download_url` directly.
pub fn select_asset_download_url(
    api_url: &str,
    browser_url: &str,
    has_token: bool,
) -> String {
    if has_token && !api_url.trim().is_empty() {
        api_url.to_string()
    } else {
        browser_url.to_string()
    }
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
    github_token: Option<&str>,
) -> Result<ReleaseInfo, String> {
    let asset_name = expected_asset_name(std::env::consts::OS, std::env::consts::ARCH)?;
    let sha_name = format!("{asset_name}.sha256");
    let token = resolve_github_token(github_token);

    let url = format!("https://api.github.com/repos/{repo}/releases");
    let client = reqwest::Client::builder()
        .user_agent("xgpu-desktop/0.1.0")
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("HTTP client init failed: {e}"))?;

    let mut req = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(ref tok) = token {
        req = req.bearer_auth(tok);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("Failed to query GitHub releases: {e}"))?;

    if resp.status() == reqwest::StatusCode::NOT_FOUND && token.is_none() {
        return Err(format!(
            "GitHub API 404 dla {repo}: repozytorium jest prywatne lub nie ma wydań. \
             Podaj GitHub Token (PAT z uprawnieniem Contents: Read) w zakładce Konfiguracja \
             albo zmień widoczność repozytorium na Public."
        ));
    }

    let releases: Vec<GhRelease> = resp
        .error_for_status()
        .map_err(|e| format!("GitHub API error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Invalid GitHub releases JSON: {e}"))?;

    let has_token = token.is_some();
    for rel in releases {
        if rel.draft || (!include_prerelease && rel.prerelease) {
            continue;
        }
        if let Some(asset) = rel.assets.iter().find(|a| a.name == asset_name) {
            let sha_url = rel
                .assets
                .iter()
                .find(|a| a.name == sha_name)
                .map(|a| select_asset_download_url(&a.url, &a.browser_download_url, has_token));
            let download_url =
                select_asset_download_url(&asset.url, &asset.browser_download_url, has_token);
            return Ok(ReleaseInfo {
                tag: rel.tag_name,
                asset_name: asset.name.clone(),
                download_url,
                sha256_url: sha_url,
                published_at: rel.published_at,
            });
        }
    }
    Err(format!(
        "No published release in {repo} contains asset {asset_name}"
    ))
}

fn attach_asset_headers(
    mut req: reqwest::RequestBuilder,
    url: &str,
    token: Option<&str>,
) -> reqwest::RequestBuilder {
    if let Some(tok) = token {
        req = req.bearer_auth(tok);
        if url.contains("api.github.com") {
            req = req
                .header("Accept", "application/octet-stream")
                .header("X-GitHub-Api-Version", "2022-11-28");
        }
    }
    req
}

pub async fn download_and_install_release(
    release: &ReleaseInfo,
    target_path: Option<&Path>,
    github_token: Option<&str>,
) -> Result<SyncResult, String> {
    let sha_url = release
        .sha256_url
        .as_deref()
        .ok_or_else(|| {
            "Refusing to install agent release without published .sha256 checksum".to_string()
        })?;
    let token = resolve_github_token(github_token);

    let client = reqwest::Client::builder()
        .user_agent("xgpu-desktop/0.1.0")
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| format!("HTTP client init failed: {e}"))?;

    let sha_text = attach_asset_headers(client.get(sha_url), sha_url, token.as_deref())
        .send()
        .await
        .map_err(|e| format!("Download .sha256 failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Checksum HTTP error: {e}"))?
        .text()
        .await
        .map_err(|e| format!("Read .sha256 failed: {e}"))?;
    let expected = parse_sha256_file(&sha_text)?;

    let bytes = attach_asset_headers(
        client.get(&release.download_url),
        &release.download_url,
        token.as_deref(),
    )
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
    fn prefers_api_asset_url_when_authenticated_for_private_repos() {
        let api = "https://api.github.com/repos/TBS093A/render-app-scripts/releases/assets/123";
        let browser = "https://github.com/TBS093A/render-app-scripts/releases/download/agent-v0.1.0/xgpu-agent-windows-amd64.exe";
        assert_eq!(select_asset_download_url(api, browser, true), api);
        assert_eq!(select_asset_download_url(api, browser, false), browser);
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
