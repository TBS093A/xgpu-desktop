//! Verified GitHub Releases downloader for both `xgpu-agent` (from `TBS093A/xgpu-agent`)
//! and `XGPU Desktop` self-updates (from `TBS093A/xgpu-desktop`).
//!
//! Security invariant (SEC05/SEC08): Every downloaded binary or installer is verified against its
//! published `.sha256` digest AND, whenever a release Ed25519/minisign public key is pinned
//! (compile-time `XGPU_RELEASE_PUBLIC_KEY` or runtime env override), cryptographically verified
//! against `<asset>.minisig` before touching disk or executing. Mismatched digests or forged/missing
//! signatures are rejected immediately.

use crate::config_store::{desktop_updates_dir, managed_agent_binary_path};
use crate::domain::{DesktopUpdateInfo, DesktopUpdateResult, ReleaseInfo, SyncResult};
use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Handoff payload written by `xgpu-agent` to `XGPU_DESKTOP_UPDATE_REQUEST` before exiting with
/// exit code 43 (`DESKTOP_UPGRADE_EXIT_CODE`) so XGPU Desktop can re-verify and run it silently.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DesktopUpdateRequest {
    pub tag: String,
    pub installer_path: String,
    pub sha256: String,
    #[serde(default = "default_true")]
    pub silent: bool,
}

fn default_true() -> bool {
    true
}

const USER_AGENT: &str = concat!("xgpu-desktop/", env!("CARGO_PKG_VERSION"));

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

/// Extract a `(major, minor, patch)` tuple from tags or version strings such as
/// `"0.1.0"`, `"v0.2.0"`, `"agent-v0.1.0"`, or `"xgpu-agent v0.2.1"`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    for token in raw.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')) {
        let stripped = token
            .trim_start_matches("agent-")
            .trim_start_matches('v')
            .trim_start_matches('V');
        let core = stripped.split('-').next().unwrap_or("");
        let mut parts = core.split('.');
        if let (Some(maj), Some(min), Some(pat)) = (parts.next(), parts.next(), parts.next()) {
            if let (Ok(ma), Ok(mi), Ok(pa)) =
                (maj.parse::<u64>(), min.parse::<u64>(), pat.parse::<u64>())
            {
                return Some((ma, mi, pa));
            }
        }
    }
    None
}

/// Return true iff `latest` is strictly newer than `current` according to semver.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => current.trim() != latest.trim(),
    }
}

/// Canonical `xgpu-agent` release asset filename for a target `(os, arch)` pair.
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

/// Detect whether the current Linux host prefers `.rpm` packages over `.deb`.
fn linux_prefers_rpm() -> bool {
    #[cfg(target_os = "linux")]
    {
        if Path::new("/etc/debian_version").is_file() {
            return false;
        }
        Path::new("/etc/redhat-release").is_file()
            || Path::new("/etc/fedora-release").is_file()
            || Path::new("/etc/SuSE-release").is_file()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Match the desktop installer asset for a target `(os, arch)` pair.
fn select_desktop_asset<'a>(assets: &'a [GhAsset], os: &str, arch: &str) -> Option<&'a GhAsset> {
    select_desktop_asset_with_pkg_kind(assets, os, arch, linux_prefers_rpm())
}

fn select_desktop_asset_with_pkg_kind<'a>(
    assets: &'a [GhAsset],
    os: &str,
    arch: &str,
    prefer_rpm: bool,
) -> Option<&'a GhAsset> {
    let is_arm = matches!(arch, "aarch64" | "arm64");
    let is_installer = |name: &str, ext: &str| {
        name.ends_with(ext) && !name.ends_with(".sha256") && !name.ends_with(".minisig")
    };
    match os {
        "windows" => assets
            .iter()
            .find(|a| is_installer(&a.name, "-setup.exe"))
            .or_else(|| assets.iter().find(|a| is_installer(&a.name, ".exe"))),
        "linux" => {
            let preferred_ext = if prefer_rpm { ".rpm" } else { ".deb" };
            let fallback_ext = if prefer_rpm { ".deb" } else { ".rpm" };
            let arch_hints: &[&str] = if is_arm {
                &["arm64", "aarch64"]
            } else {
                &["amd64", "x86_64"]
            };
            let pick = |ext: &str| {
                assets
                    .iter()
                    .find(|a| {
                        is_installer(&a.name, ext) && arch_hints.iter().any(|h| a.name.contains(h))
                    })
                    .or_else(|| assets.iter().find(|a| is_installer(&a.name, ext)))
            };
            pick(preferred_ext).or_else(|| pick(fallback_ext))
        }
        _ => None,
    }
}

/// Return the pinned Ed25519/minisign public key configured via runtime `XGPU_RELEASE_PUBLIC_KEY`
/// or compile-time `option_env!("XGPU_RELEASE_PUBLIC_KEY")`.
pub fn resolved_release_public_key() -> Option<String> {
    if let Ok(val) = std::env::var("XGPU_RELEASE_PUBLIC_KEY") {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    option_env!("XGPU_RELEASE_PUBLIC_KEY")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

/// Return true if cryptographic `.minisig` verification is strictly required.
pub fn require_signed_releases() -> bool {
    if resolved_release_public_key().is_some() {
        return true;
    }
    matches!(
        std::env::var("XGPU_REQUIRE_SIGNED_RELEASES")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "1" | "true" | "yes"
    )
}

/// Verify raw bytes against a standard `minisign` Ed25519 detached signature (`.minisig`) and
/// public key (single-line base64 `RW...` or two-line `.pub` box format).
pub fn verify_minisign_signature(
    bytes: &[u8],
    signature_text: &str,
    public_key_text: &str,
) -> Result<(), String> {
    let trimmed_key = public_key_text.trim();
    let pk = if trimmed_key.contains('\n') {
        PublicKey::decode(trimmed_key)
    } else {
        PublicKey::from_base64(trimmed_key)
    }
    .map_err(|e| format!("Invalid minisign release public key: {e}"))?;

    let sig = Signature::decode(signature_text.trim())
        .map_err(|e| format!("Invalid minisign signature format: {e}"))?;

    pk.verify(bytes, &sig, false)
        .map_err(|e| format!("Minisign cryptographic signature verification failed: {e}"))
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

async fn fetch_public_releases(repo: &str) -> Result<Vec<GhRelease>, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases");
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("HTTP client init failed: {e}"))?;

    let resp = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| format!("Failed to query GitHub releases ({repo}): {e}"))?;

    resp.error_for_status()
        .map_err(|e| format!("GitHub API error ({repo}): {e}"))?
        .json()
        .await
        .map_err(|e| format!("Invalid GitHub releases JSON ({repo}): {e}"))
}

async fn download_verified_bytes(
    download_url: &str,
    sha256_url: Option<&str>,
    signature_url: Option<&str>,
    label: &str,
) -> Result<(Vec<u8>, String, bool), String> {
    let sha_url = sha256_url.ok_or_else(|| {
        format!("Refusing to install {label} release without published .sha256 checksum")
    })?;

    let pubkey = resolved_release_public_key();
    let must_verify_sig = require_signed_releases();
    if must_verify_sig && pubkey.is_none() {
        return Err(format!(
            "Refusing to install {label} release: XGPU_REQUIRE_SIGNED_RELEASES is enabled but no XGPU_RELEASE_PUBLIC_KEY is configured"
        ));
    }
    if pubkey.is_some() && signature_url.is_none() {
        return Err(format!(
            "Refusing to install {label} release without published .minisig signature (pinned key is active)"
        ));
    }

    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(180))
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
        .get(download_url)
        .send()
        .await
        .map_err(|e| format!("Download {label} failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("{label} HTTP error: {e}"))?
        .bytes()
        .await
        .map_err(|e| format!("Read {label} failed: {e}"))?;

    let verified_hex = verify_sha256(&bytes, &expected)?;

    let mut signature_verified = false;
    if let (Some(pk), Some(sig_url)) = (pubkey.as_deref(), signature_url) {
        let sig_text = client
            .get(sig_url)
            .send()
            .await
            .map_err(|e| format!("Download .minisig failed: {e}"))?
            .error_for_status()
            .map_err(|e| format!("Signature HTTP error: {e}"))?
            .text()
            .await
            .map_err(|e| format!("Read .minisig failed: {e}"))?;
        verify_minisign_signature(&bytes, &sig_text, pk)?;
        signature_verified = true;
    }

    Ok((bytes.to_vec(), verified_hex, signature_verified))
}

pub async fn check_latest_release(
    repo: &str,
    include_prerelease: bool,
) -> Result<ReleaseInfo, String> {
    let asset_name = expected_asset_name(std::env::consts::OS, std::env::consts::ARCH)?;
    let sha_name = format!("{asset_name}.sha256");
    let sig_name = format!("{asset_name}.minisig");
    let releases = fetch_public_releases(repo).await?;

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
            let sig_url = rel
                .assets
                .iter()
                .find(|a| a.name == sig_name)
                .map(|a| a.browser_download_url.clone());
            return Ok(ReleaseInfo {
                tag: rel.tag_name,
                asset_name: asset.name.clone(),
                download_url: asset.browser_download_url.clone(),
                sha256_url: sha_url,
                signature_url: sig_url,
                published_at: rel.published_at,
            });
        }
    }
    Err(format!(
        "No published release in {repo} contains asset {asset_name}"
    ))
}

/// Move `tmp` over `dest`. Windows can neither delete nor overwrite an executable that is
/// still running, but it can rename one: so `dest` is first moved aside (`<name>.old-<n>`), the
/// new file takes its place, and the old one is deleted now or, while it still runs, on a later
/// install.
fn replace_file_atomically(tmp: &Path, dest: &Path) -> Result<(), String> {
    remove_set_aside(dest);
    let aside = if dest.exists() {
        let aside = aside_path(dest);
        fs::rename(dest, &aside).map_err(|e| {
            let _ = fs::remove_file(tmp);
            format!("Move existing target aside failed: {e}")
        })?;
        Some(aside)
    } else {
        None
    };
    if let Err(e) = fs::rename(tmp, dest) {
        if let Some(aside) = &aside {
            let _ = fs::rename(aside, dest);
        }
        let _ = fs::remove_file(tmp);
        return Err(format!("Atomic install rename failed: {e}"));
    }
    remove_set_aside(dest);
    Ok(())
}

fn aside_path(dest: &Path) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".old-{nanos}"));
    dest.with_file_name(name)
}

/// Best effort: deletes the copies of `dest` set aside by earlier installs (a still-running one stays).
fn remove_set_aside(dest: &Path) {
    let (Some(dir), Some(name)) = (dest.parent(), dest.file_name()) else {
        return;
    };
    let prefix = format!("{}.old-", name.to_string_lossy());
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// The file beside the agent binary that records the release installed: the binary itself
/// only knows the commit it was built from (`xgpu-agent --version`).
pub fn release_marker_path(binary: &Path) -> PathBuf {
    binary.with_extension("release")
}

/// The release tag the desktop installed at `binary`, if it did.
pub fn installed_release(binary: &Path) -> Option<String> {
    fs::read_to_string(release_marker_path(binary))
        .ok()
        .map(|tag| tag.trim().to_string())
        .filter(|tag| !tag.is_empty())
}

/// Resolve a collision-free per-tag path under `updates_root/<safe_tag>/<safe_asset_name>`.
pub fn resolve_desktop_installer_path(
    updates_root: &Path,
    tag: &str,
    asset_name: &str,
) -> Result<std::path::PathBuf, String> {
    let safe_name = Path::new(asset_name)
        .file_name()
        .ok_or_else(|| "Invalid desktop installer filename".to_string())?;
    let safe_tag: String = tag
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let tag_dir = if safe_tag.trim_matches('_').is_empty() {
        "latest".to_string()
    } else {
        safe_tag
    };
    Ok(updates_root.join(tag_dir).join(safe_name))
}

pub async fn download_and_install_release(
    release: &ReleaseInfo,
    target_path: Option<&Path>,
) -> Result<SyncResult, String> {
    let (bytes, verified_hex, signature_verified) = download_verified_bytes(
        &release.download_url,
        release.sha256_url.as_deref(),
        release.signature_url.as_deref(),
        "agent",
    )
    .await?;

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

    replace_file_atomically(&tmp_path, &dest)?;
    fs::write(release_marker_path(&dest), &release.tag)
        .map_err(|e| format!("Record installed release failed: {e}"))?;

    Ok(SyncResult {
        tag: release.tag.clone(),
        installed_path: dest.to_string_lossy().to_string(),
        sha256: verified_hex,
        verified: true,
        signature_verified,
    })
}

pub async fn check_desktop_update(
    repo: &str,
    current_version: &str,
    include_prerelease: bool,
) -> Result<DesktopUpdateInfo, String> {
    let releases = fetch_public_releases(repo).await?;
    for rel in releases {
        if rel.draft || (!include_prerelease && rel.prerelease) {
            continue;
        }
        if let Some(asset) =
            select_desktop_asset(&rel.assets, std::env::consts::OS, std::env::consts::ARCH)
        {
            let sha_name = format!("{}.sha256", asset.name);
            let sha_url = rel
                .assets
                .iter()
                .find(|a| a.name == sha_name)
                .map(|a| a.browser_download_url.clone());
            let sig_name = format!("{}.minisig", asset.name);
            let sig_url = rel
                .assets
                .iter()
                .find(|a| a.name == sig_name)
                .map(|a| a.browser_download_url.clone());
            let update_available = is_newer_version(current_version, &rel.tag_name);
            return Ok(DesktopUpdateInfo {
                current_version: current_version.to_string(),
                latest_tag: rel.tag_name,
                update_available,
                asset_name: asset.name.clone(),
                download_url: asset.browser_download_url.clone(),
                sha256_url: sha_url,
                signature_url: sig_url,
                published_at: rel.published_at,
            });
        }
    }
    Err(format!(
        "No published desktop installer in {repo} for {}/{}",
        std::env::consts::OS,
        std::env::consts::ARCH
    ))
}

pub async fn download_and_launch_desktop_update(
    info: &DesktopUpdateInfo,
) -> Result<DesktopUpdateResult, String> {
    let (bytes, verified_hex, signature_verified) = download_verified_bytes(
        &info.download_url,
        info.sha256_url.as_deref(),
        info.signature_url.as_deref(),
        "XGPU Desktop",
    )
    .await?;

    let dest =
        resolve_desktop_installer_path(&desktop_updates_dir(), &info.latest_tag, &info.asset_name)?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Create updates dir failed: {e}"))?;
    }
    let tmp = dest.with_extension("download.tmp");

    fs::write(&tmp, &bytes).map_err(|e| format!("Write desktop installer failed: {e}"))?;
    replace_file_atomically(&tmp, &dest)?;

    let dest_str = dest.to_string_lossy().to_string();
    let (launched, message) = launch_desktop_installer(&dest, &info.latest_tag, false)?;

    Ok(DesktopUpdateResult {
        tag: info.latest_tag.clone(),
        installer_path: dest_str,
        sha256: verified_hex,
        verified: true,
        signature_verified,
        launched,
        message,
    })
}

/// Read, consume, and cryptographically re-verify a remote desktop upgrade handoff written by
/// `xgpu-agent`. Refuses any installer outside `updates_root` or whose SHA-256 does not match.
pub fn read_and_verify_desktop_update_request(
    request_path: &Path,
    updates_root: &Path,
) -> Result<DesktopUpdateRequest, String> {
    let raw = fs::read_to_string(request_path)
        .map_err(|e| format!("Read desktop update request failed: {e}"))?;
    let _ = fs::remove_file(request_path);
    let req: DesktopUpdateRequest = serde_json::from_str(&raw)
        .map_err(|e| format!("Invalid desktop update request JSON: {e}"))?;
    let installer = PathBuf::from(&req.installer_path);
    let canon_root = fs::canonicalize(updates_root)
        .map_err(|e| format!("Resolve desktop updates dir failed: {e}"))?;
    let canon_installer = fs::canonicalize(&installer)
        .map_err(|e| format!("Resolve desktop installer failed: {e}"))?;
    if !canon_installer.starts_with(&canon_root) {
        return Err(format!(
            "Refusing desktop installer outside updates dir: {}",
            canon_installer.display()
        ));
    }
    let bytes =
        fs::read(&canon_installer).map_err(|e| format!("Read desktop installer failed: {e}"))?;
    verify_sha256(&bytes, &req.sha256)?;
    Ok(DesktopUpdateRequest {
        installer_path: canon_installer.to_string_lossy().to_string(),
        ..req
    })
}

/// Build a self-contained PowerShell script that runs a SHA-256-verified Windows NSIS installer
/// silently (`/S`) via native `Start-Process` (avoiding `cmd.exe /C` quoting issues) and
/// relaunches `XGPU Desktop` from `relaunch_exe` with `--auto-start-agent`.
pub fn build_windows_silent_upgrade_ps1(
    installer_path: &str,
    relaunch_exe: Option<&str>,
    log_path: &str,
) -> Result<String, String> {
    if installer_path.contains(['\r', '\n']) || log_path.contains(['\r', '\n']) {
        return Err("Refusing silent launch for path containing newline".to_string());
    }
    let ps_quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let exe_lit = relaunch_exe
        .filter(|s| !s.contains(['\r', '\n']))
        .map(ps_quote)
        .unwrap_or_else(|| "$null".to_string());
    Ok(format!(
        "$ErrorActionPreference = 'Continue'\r\n\
         $log = {log}\r\n\
         $installer = {inst}\r\n\
         $exe = {exe}\r\n\
         $fallback = Join-Path $env:LOCALAPPDATA 'XGPU Desktop\\xgpu-desktop.exe'\r\n\
         \"[$(Get-Date -Format o)] Starting silent XGPU Desktop upgrade: $installer\" | Out-File -FilePath $log -Encoding utf8\r\n\
         Start-Sleep -Seconds 2\r\n\
         Stop-Process -Name 'xgpu-desktop','XGPU Desktop' -Force -ErrorAction SilentlyContinue\r\n\
         Start-Sleep -Seconds 2\r\n\
         $p = Start-Process -FilePath $installer -ArgumentList '/S' -Wait -PassThru\r\n\
         \"[$(Get-Date -Format o)] Installer exit code: $($p.ExitCode)\" | Out-File -FilePath $log -Append -Encoding utf8\r\n\
         $launch = $null\r\n\
         if ($exe -and (Test-Path -LiteralPath $exe)) {{ $launch = $exe }}\r\n\
         elseif (Test-Path -LiteralPath $fallback) {{ $launch = $fallback }}\r\n\
         if ($launch) {{\r\n\
           \"[$(Get-Date -Format o)] Relaunching $launch --auto-start-agent\" | Out-File -FilePath $log -Append -Encoding utf8\r\n\
           Start-Process -FilePath $launch -ArgumentList '--auto-start-agent'\r\n\
         }}\r\n",
        log = ps_quote(log_path),
        inst = ps_quote(installer_path),
        exe = exe_lit,
    ))
}

/// Launch a SHA-256-verified desktop installer. When `silent` is true on Windows, runs the NSIS
/// installer unattended (`/S`) via a detached PowerShell helper script and relaunches XGPU Desktop
/// with `--auto-start-agent`.
pub fn launch_desktop_installer(
    dest: &Path,
    tag: &str,
    silent: bool,
) -> Result<(bool, String), String> {
    let dest_str = dest.to_string_lossy().to_string();

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // NEVER combine DETACHED_PROCESS (0x8) with CREATE_NO_WINDOW (0x08000000) — they are
        // mutually exclusive in Win32 CreateProcess and prevent console apps like powershell.exe
        // from starting at all.
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        if silent {
            let dir = dest
                .parent()
                .ok_or_else(|| format!("Invalid desktop installer parent dir: {dest_str}"))?;
            let script_path = dir.join("apply-desktop-upgrade.ps1");
            let log_path = dir.join("apply-desktop-upgrade.log");
            let current_exe = std::env::current_exe()
                .ok()
                .map(|p| p.to_string_lossy().to_string());
            let ps1 = build_windows_silent_upgrade_ps1(
                &dest_str,
                current_exe.as_deref(),
                &log_path.to_string_lossy(),
            )?;
            fs::write(&script_path, ps1)
                .map_err(|e| format!("Nie udało się zapisać skryptu aktualizacji: {e}"))?;
            let ps_exe = std::env::var_os("SystemRoot")
                .map(|r| {
                    PathBuf::from(r)
                        .join("System32")
                        .join("WindowsPowerShell")
                        .join("v1.0")
                        .join("powershell.exe")
                })
                .filter(|p| p.is_file())
                .unwrap_or_else(|| PathBuf::from("powershell.exe"));
            Command::new(&ps_exe)
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-WindowStyle",
                    "Hidden",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                ])
                .arg(&script_path)
                .creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| {
                    format!("Nie udało się uruchomić cichego instalatora {dest_str}: {e}")
                })?;
            return Ok((
                true,
                format!(
                    "Uruchomiono cichą aktualizację XGPU Desktop {tag} (SHA-256 zweryfikowany). Aplikacja zrestartuje się automatycznie."
                ),
            ));
        }
        match Command::new(dest).spawn() {
            Ok(_) => Ok((
                true,
                format!(
                    "Uruchomiono instalator XGPU Desktop {tag} (SHA-256 zweryfikowany). Aplikacja zamknie się, aby dokończyć aktualizację."
                ),
            )),
            Err(e) => Err(format!(
                "Nie udało się uruchomić instalatora {dest_str}: {e}"
            )),
        }
    }

    #[cfg(target_os = "linux")]
    {
        let install_cmd = if dest_str.ends_with(".rpm") {
            format!("sudo dnf install -y \"{dest_str}\"")
        } else {
            format!("sudo apt install -y \"{dest_str}\"")
        };
        if silent {
            return Ok((
                false,
                format!(
                    "Pobrano i zweryfikowano {tag} (SHA-256 OK). Zainstaluj pakiet poleceniem: {install_cmd}"
                ),
            ));
        }
        let opened = Command::new("xdg-open").arg(dest).spawn().is_ok();
        let msg = if opened {
            format!(
                "Pobrano i zweryfikowano {tag} (SHA-256 OK). Otwarto pakiet — lub zainstaluj w terminalu: {install_cmd}"
            )
        } else {
            format!(
                "Pobrano i zweryfikowano {tag} (SHA-256 OK). Zainstaluj pakiet poleceniem: {install_cmd}"
            )
        };
        Ok((opened, msg))
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = silent;
        Ok((
            false,
            format!("Pobrano i zweryfikowano {tag} w: {dest_str}"),
        ))
    }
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
    fn compares_semver_versions_accurately() {
        assert_eq!(parse_semver("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_semver("agent-v0.1.3"), Some((0, 1, 3)));
        assert_eq!(parse_semver("xgpu-agent 0.1.0"), Some((0, 1, 0)));
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(!is_newer_version("0.2.0", "v0.2.0"));
        assert!(!is_newer_version("0.2.1", "v0.2.0"));
    }

    #[test]
    fn selects_desktop_installer_by_platform() {
        let assets = vec![
            GhAsset {
                name: "XGPU.Desktop_0.2.0_amd64.deb".into(),
                browser_download_url: "https://example.invalid/desktop.deb".into(),
            },
            GhAsset {
                name: "XGPU.Desktop_0.2.0_amd64.deb.sha256".into(),
                browser_download_url: "https://example.invalid/desktop.deb.sha256".into(),
            },
            GhAsset {
                name: "XGPU.Desktop_0.2.0_x64-setup.exe".into(),
                browser_download_url: "https://example.invalid/desktop.exe".into(),
            },
            GhAsset {
                name: "XGPU.Desktop_0.2.0_x64-setup.exe.sha256".into(),
                browser_download_url: "https://example.invalid/desktop.exe.sha256".into(),
            },
        ];
        assert_eq!(
            select_desktop_asset(&assets, "windows", "x86_64")
                .unwrap()
                .name,
            "XGPU.Desktop_0.2.0_x64-setup.exe"
        );
        assert_eq!(
            select_desktop_asset(&assets, "linux", "x86_64")
                .unwrap()
                .name,
            "XGPU.Desktop_0.2.0_amd64.deb"
        );
    }

    #[test]
    fn verifies_sha256_and_rejects_tampered_payload() {
        let payload = b"xgpu-agent-binary-bytes";
        let mut h = Sha256::new();
        h.update(payload);
        let good_hex = hex::encode(h.finalize());
        let parsed =
            parse_sha256_file(&format!("{good_hex}  xgpu-agent-windows-amd64.exe\n")).unwrap();
        assert_eq!(verify_sha256(payload, &parsed).unwrap(), good_hex);
        assert!(verify_sha256(b"tampered", &parsed).is_err());
    }

    #[test]
    fn resolves_per_tag_installer_path_and_sanitizes_traversal() {
        let root = Path::new("/tmp/xgpu-updates");
        let path = resolve_desktop_installer_path(
            root,
            "v0.3.2",
            "../evil/XGPU.Desktop_0.3.2_x64-setup.exe",
        )
        .unwrap();
        assert_eq!(
            path,
            root.join("v0.3.2").join("XGPU.Desktop_0.3.2_x64-setup.exe")
        );
        let sanitized = resolve_desktop_installer_path(root, "../bad/tag", "setup.exe").unwrap();
        assert_eq!(sanitized, root.join(".._bad_tag").join("setup.exe"));
    }

    #[test]
    fn replaces_existing_file_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("XGPU.Desktop_0.3.2_x64-setup.exe");
        let tmp = dir.path().join("XGPU.Desktop_0.3.2_x64-setup.download.tmp");
        fs::write(&dest, b"old-bytes").unwrap();
        fs::write(&tmp, b"new-bytes").unwrap();
        replace_file_atomically(&tmp, &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"new-bytes");
        assert!(!tmp.exists());
    }

    #[test]
    fn a_replaced_file_leaves_no_copy_aside_and_old_copies_are_swept() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("xgpu-agent.exe");
        let tmp = dir.path().join("xgpu-agent.download.tmp");
        fs::write(&dest, b"old").unwrap();
        fs::write(dir.path().join("xgpu-agent.exe.old-1"), b"older").unwrap();
        fs::write(&tmp, b"new").unwrap();
        replace_file_atomically(&tmp, &dest).unwrap();
        let mut names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        assert_eq!(names, vec!["xgpu-agent.exe"]);
    }

    #[test]
    fn a_failed_install_puts_the_old_binary_back() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("xgpu-agent");
        fs::write(&dest, b"old").unwrap();
        let missing = dir.path().join("never-written.tmp");
        assert!(replace_file_atomically(&missing, &dest).is_err());
        assert_eq!(fs::read(&dest).unwrap(), b"old");
    }

    #[test]
    fn the_installed_release_is_read_from_the_marker_beside_the_binary() {
        let dir = tempfile::tempdir().unwrap();
        let binary = dir.path().join("xgpu-agent.exe");
        assert_eq!(installed_release(&binary), None);
        fs::write(release_marker_path(&binary), "v0.6.0\n").unwrap();
        assert_eq!(installed_release(&binary).as_deref(), Some("v0.6.0"));
        assert_eq!(
            release_marker_path(&binary),
            dir.path().join("xgpu-agent.release")
        );
    }

    #[test]
    fn verifies_and_consumes_remote_desktop_update_request() {
        let dir = tempfile::tempdir().unwrap();
        let updates_root = dir.path().join("updates");
        let tag_dir = updates_root.join("v0.9.0");
        fs::create_dir_all(&tag_dir).unwrap();
        let installer = tag_dir.join("XGPU.Desktop_0.9.0_x64-setup.exe");
        let payload = b"verified-installer-payload";
        fs::write(&installer, payload).unwrap();

        let mut h = Sha256::new();
        h.update(payload);
        let good_hex = hex::encode(h.finalize());

        let req_path = dir.path().join("desktop-update-request.json");
        let req = DesktopUpdateRequest {
            tag: "v0.9.0".into(),
            installer_path: installer.to_string_lossy().to_string(),
            sha256: good_hex.clone(),
            silent: true,
        };
        fs::write(&req_path, serde_json::to_string(&req).unwrap()).unwrap();

        let verified = read_and_verify_desktop_update_request(&req_path, &updates_root).unwrap();
        assert_eq!(verified.tag, "v0.9.0");
        assert_eq!(verified.sha256, good_hex);
        assert!(verified.silent);
        assert!(
            !req_path.exists(),
            "request file must be consumed after read"
        );
    }

    #[test]
    fn rejects_tampered_or_escaped_desktop_update_request() {
        let dir = tempfile::tempdir().unwrap();
        let updates_root = dir.path().join("updates");
        fs::create_dir_all(&updates_root).unwrap();
        let inside = updates_root.join("good.exe");
        fs::write(&inside, b"real-bytes").unwrap();

        // 1) Tampered SHA-256 must be rejected.
        let req_path = dir.path().join("req-bad-sha.json");
        let bad_sha_req = DesktopUpdateRequest {
            tag: "v0.9.0".into(),
            installer_path: inside.to_string_lossy().to_string(),
            sha256: "0".repeat(64),
            silent: true,
        };
        fs::write(&req_path, serde_json::to_string(&bad_sha_req).unwrap()).unwrap();
        assert!(read_and_verify_desktop_update_request(&req_path, &updates_root).is_err());

        // 2) Installer outside updates_root must be rejected even with a valid SHA-256.
        let outside = dir.path().join("evil.exe");
        fs::write(&outside, b"evil-bytes").unwrap();
        let mut h = Sha256::new();
        h.update(b"evil-bytes");
        let evil_hex = hex::encode(h.finalize());
        let escape_req_path = dir.path().join("req-escape.json");
        let escape_req = DesktopUpdateRequest {
            tag: "v0.9.0".into(),
            installer_path: outside.to_string_lossy().to_string(),
            sha256: evil_hex,
            silent: true,
        };
        fs::write(
            &escape_req_path,
            serde_json::to_string(&escape_req).unwrap(),
        )
        .unwrap();
        let err =
            read_and_verify_desktop_update_request(&escape_req_path, &updates_root).unwrap_err();
        assert!(err.contains("outside updates dir"), "unexpected err: {err}");
    }

    #[test]
    fn builds_windows_silent_upgrade_ps1_with_escaped_paths() {
        let ps1 = build_windows_silent_upgrade_ps1(
            r"C:\Users\zukka\AppData\Roaming\xgpu-desktop\updates\v0.9.1\XGPU.Desktop_0.9.1_x64-setup.exe",
            Some(r"D:\Software\New folder\XGPU Desktop\xgpu-desktop.exe"),
            r"C:\Users\zukka\AppData\Roaming\xgpu-desktop\updates\v0.9.1\upgrade.log",
        )
        .unwrap();
        assert!(ps1.contains("ArgumentList '/S'"));
        assert!(ps1.contains("--auto-start-agent"));
        assert!(ps1.contains(r"D:\Software\New folder\XGPU Desktop\xgpu-desktop.exe"));
        assert!(build_windows_silent_upgrade_ps1("bad\npath.exe", None, "log").is_err());
    }

    #[test]
    fn verifies_minisign_ed25519_signature_and_rejects_forgery_or_tampering() {
        // Test-only Ed25519 minisign public keys and detached signature fixture (no secret key).
        const TEST_PK: &str = "RWQRIjNEVWZ3QiFS+NGbeR0kRTJC4V8uq2y3z/p7al7TAJeWDgaYgdsS";
        const WRONG_PK: &str = "RWQRIjNEVWZ3mTMuvo0ny3Mjs6QBwcE7XdZLzMDhDs2hwrXRGgN3moXl";
        const TEST_SIG: &str = concat!(
            "untrusted comment: signature from xgpu test key\n",
            "RUQRIjNEVWZ3QtBREzrgmnF2n0l7y2oVV5bxVvXw03BcW2nfJplCKrGh+CJWKmwh8POHtaMRtOd4SiK1Bf6Dn8srOXfa+tlMwgg=\n",
            "trusted comment: timestamp:1735560000\tfile:xgpu-agent-linux-amd64\n",
            "2DIm3Yjk6B5x0tPCrLm4dnEarXOIzxf2gKseWlahH0cirNJrsZm1vK9kE0HWFmihpMuuliNkzc0OkaKCnMMwBg==\n"
        );
        let payload = b"xgpu-verified-release-payload";

        assert!(verify_minisign_signature(payload, TEST_SIG, TEST_PK).is_ok());

        // Also supports 2-line minisign .pub box format.
        let pk_box = format!("untrusted comment: xgpu test public key\n{TEST_PK}\n");
        assert!(verify_minisign_signature(payload, TEST_SIG, &pk_box).is_ok());

        // Tampered payload MUST fail.
        assert!(verify_minisign_signature(b"tampered-release-payload", TEST_SIG, TEST_PK).is_err());

        // Wrong public key MUST fail.
        assert!(verify_minisign_signature(payload, TEST_SIG, WRONG_PK).is_err());

        // Malformed signature MUST fail.
        assert!(verify_minisign_signature(payload, "not-a-signature", TEST_PK).is_err());
    }

    #[test]
    fn selects_rpm_on_rpm_linux_and_deb_on_debian_linux() {
        let assets = vec![
            GhAsset {
                name: "XGPU.Desktop_0.9.4_amd64.deb".into(),
                browser_download_url: "https://example.invalid/desktop.deb".into(),
            },
            GhAsset {
                name: "XGPU.Desktop-0.9.4-1.x86_64.rpm".into(),
                browser_download_url: "https://example.invalid/desktop.rpm".into(),
            },
            GhAsset {
                name: "XGPU.Desktop-0.9.4-1.x86_64.rpm.minisig".into(),
                browser_download_url: "https://example.invalid/desktop.rpm.minisig".into(),
            },
        ];
        assert_eq!(
            select_desktop_asset_with_pkg_kind(&assets, "linux", "x86_64", false)
                .unwrap()
                .name,
            "XGPU.Desktop_0.9.4_amd64.deb"
        );
        assert_eq!(
            select_desktop_asset_with_pkg_kind(&assets, "linux", "x86_64", true)
                .unwrap()
                .name,
            "XGPU.Desktop-0.9.4-1.x86_64.rpm"
        );
    }
}
