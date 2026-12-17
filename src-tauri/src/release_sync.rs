//! Verified GitHub Releases downloader for both `xgpu-agent` (from `TBS093A/xgpu-agent`)
//! and `XGPU Desktop` self-updates (from `TBS093A/xgpu-desktop`).
//!
//! Security invariant (SEC05/SEC08): Every downloaded binary or installer is verified against its
//! published `.sha256` digest before being atomically moved into place or executed; mismatched
//! digests are rejected immediately.

use crate::config_store::{desktop_updates_dir, managed_agent_binary_path};
use crate::domain::{DesktopUpdateInfo, DesktopUpdateResult, ReleaseInfo, SyncResult};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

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

/// Match the desktop installer asset for a target `(os, arch)` pair.
fn select_desktop_asset<'a>(assets: &'a [GhAsset], os: &str, arch: &str) -> Option<&'a GhAsset> {
    let is_arm = matches!(arch, "aarch64" | "arm64");
    match os {
        "windows" => assets
            .iter()
            .find(|a| a.name.ends_with("-setup.exe") && !a.name.ends_with(".sha256"))
            .or_else(|| {
                assets
                    .iter()
                    .find(|a| a.name.ends_with(".exe") && !a.name.ends_with(".sha256"))
            }),
        "linux" => {
            let arch_hint = if is_arm { "arm64" } else { "amd64" };
            assets
                .iter()
                .find(|a| {
                    a.name.ends_with(".deb")
                        && a.name.contains(arch_hint)
                        && !a.name.ends_with(".sha256")
                })
                .or_else(|| {
                    assets
                        .iter()
                        .find(|a| a.name.ends_with(".deb") && !a.name.ends_with(".sha256"))
                })
        }
        _ => None,
    }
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
    label: &str,
) -> Result<(Vec<u8>, String), String> {
    let sha_url = sha256_url.ok_or_else(|| {
        format!("Refusing to install {label} release without published .sha256 checksum")
    })?;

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
    Ok((bytes.to_vec(), verified_hex))
}

pub async fn check_latest_release(
    repo: &str,
    include_prerelease: bool,
) -> Result<ReleaseInfo, String> {
    let asset_name = expected_asset_name(std::env::consts::OS, std::env::consts::ARCH)?;
    let sha_name = format!("{asset_name}.sha256");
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
    let (bytes, verified_hex) = download_verified_bytes(
        &release.download_url,
        release.sha256_url.as_deref(),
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
            let update_available = is_newer_version(current_version, &rel.tag_name);
            return Ok(DesktopUpdateInfo {
                current_version: current_version.to_string(),
                latest_tag: rel.tag_name,
                update_available,
                asset_name: asset.name.clone(),
                download_url: asset.browser_download_url.clone(),
                sha256_url: sha_url,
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
    let (bytes, verified_hex) = download_verified_bytes(
        &info.download_url,
        info.sha256_url.as_deref(),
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

    #[cfg(target_os = "windows")]
    let (launched, message) = match Command::new(&dest).spawn() {
        Ok(_) => (
            true,
            format!(
                "Uruchomiono instalator XGPU Desktop {} (SHA-256 zweryfikowany). Aplikacja zamknie się, aby dokończyć aktualizację.",
                info.latest_tag
            ),
        ),
        Err(e) => {
            return Err(format!("Nie udało się uruchomić instalatora {dest_str}: {e}"));
        }
    };

    #[cfg(target_os = "linux")]
    let (launched, message) = {
        let opened = Command::new("xdg-open").arg(&dest).spawn().is_ok();
        let msg = if opened {
            format!(
                "Pobrano i zweryfikowano {} (SHA-256 OK). Otwarto pakiet — lub zainstaluj w terminalu: sudo apt install -y \"{}\"",
                info.latest_tag, dest_str
            )
        } else {
            format!(
                "Pobrano i zweryfikowano {} (SHA-256 OK). Zainstaluj pakiet poleceniem: sudo apt install -y \"{}\"",
                info.latest_tag, dest_str
            )
        };
        (opened, msg)
    };

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    let (launched, message) = (
        false,
        format!(
            "Pobrano i zweryfikowano {} w: {}",
            info.latest_tag, dest_str
        ),
    );

    Ok(DesktopUpdateResult {
        tag: info.latest_tag.clone(),
        installer_path: dest_str,
        sha256: verified_hex,
        verified: true,
        launched,
        message,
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
}
