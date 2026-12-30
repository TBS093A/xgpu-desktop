//! Cross-platform host preflight scanner (Windows & Linux) — zero Docker required for native mode.

use crate::config_store::managed_agent_binary_path;
use crate::domain::{AgentConfig, GpuSample, PreflightReport, ToolCheck};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn hidden_command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Parse CSV lines from:
/// `nvidia-smi --query-gpu=index,uuid,name,memory.total,memory.used,utilization.gpu,temperature.gpu --format=csv,noheader,nounits`
pub fn parse_nvidia_smi_csv(raw: &str) -> Vec<GpuSample> {
    let mut gpus = Vec::new();
    for line in raw.lines() {
        let parts: Vec<&str> = line.split(',').map(|p| p.trim()).collect();
        if parts.len() < 6 {
            continue;
        }
        let Ok(index) = parts[0].parse::<u32>() else {
            continue;
        };
        let uuid = parts[1].to_string();
        let name = parts[2].to_string();
        let memory_total_mb = parts[3].parse::<f64>().unwrap_or(0.0) as u64;
        let memory_used_mb = parts[4].parse::<f64>().unwrap_or(0.0) as u64;
        let utilization_pct = parts[5].parse::<f64>().unwrap_or(0.0) as u32;
        let temperature_c = parts
            .get(6)
            .and_then(|s| s.parse::<f64>().ok())
            .map(|v| v as u32);
        gpus.push(GpuSample {
            index,
            uuid,
            name,
            memory_total_mb,
            memory_used_mb,
            utilization_pct,
            temperature_c,
        });
    }
    gpus
}

pub fn query_gpus() -> Vec<GpuSample> {
    let candidates = if cfg!(target_os = "windows") {
        vec!["nvidia-smi", r"C:\Windows\System32\nvidia-smi.exe"]
    } else {
        vec!["nvidia-smi"]
    };
    for bin in candidates {
        if let Ok(out) = hidden_command(bin)
            .args([
                "--query-gpu=index,uuid,name,memory.total,memory.used,utilization.gpu,temperature.gpu",
                "--format=csv,noheader,nounits",
            ])
            .output()
        {
            if out.status.success() {
                return parse_nvidia_smi_csv(&String::from_utf8_lossy(&out.stdout));
            }
        }
    }
    Vec::new()
}

fn find_in_path(candidates: &[&str]) -> Option<String> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in candidates {
            let full = dir.join(name);
            if full.is_file() {
                return Some(full.to_string_lossy().to_string());
            }
        }
    }
    None
}

fn probe_tool(
    logical_name: &str,
    candidates: &[&str],
    version_arg: &str,
    overrides: &BTreeMap<String, String>,
    optional: bool,
) -> ToolCheck {
    let resolved = overrides
        .get(logical_name)
        .filter(|p| !p.trim().is_empty() && PathBuf::from(p).is_file())
        .cloned()
        .or_else(|| find_in_path(candidates));

    let Some(path) = resolved else {
        return ToolCheck {
            name: logical_name.to_string(),
            found: false,
            path: None,
            version: None,
            optional,
        };
    };

    let version = hidden_command(&path)
        .arg(version_arg)
        .output()
        .ok()
        .and_then(|out| {
            let text = if out.stdout.is_empty() {
                String::from_utf8_lossy(&out.stderr).to_string()
            } else {
                String::from_utf8_lossy(&out.stdout).to_string()
            };
            text.lines().next().map(|l| l.trim().to_string())
        });

    ToolCheck {
        name: logical_name.to_string(),
        found: true,
        path: Some(path),
        version,
        optional,
    }
}

pub fn probe_agent_version(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let out = hidden_command(&path.to_string_lossy())
        .arg("--version")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let line = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if line.is_empty() {
        None
    } else {
        Some(line)
    }
}

pub async fn run_preflight(cfg: &AgentConfig) -> PreflightReport {
    let gpus = query_gpus();
    let tools = vec![
        probe_tool(
            "blender",
            if cfg!(target_os = "windows") {
                &["blender.exe", "blender"]
            } else {
                &["blender"]
            },
            "--version",
            &cfg.native_tools,
            false,
        ),
        probe_tool(
            "ffmpeg",
            if cfg!(target_os = "windows") {
                &["ffmpeg.exe", "ffmpeg"]
            } else {
                &["ffmpeg"]
            },
            "-version",
            &cfg.native_tools,
            true,
        ),
        probe_tool(
            "python",
            if cfg!(target_os = "windows") {
                &["python.exe", "python3.exe", "py.exe"]
            } else {
                &["python3", "python"]
            },
            "--version",
            &cfg.native_tools,
            true, // Optional: the agent builds each AI job's Python itself (uv).
        ),
        probe_tool(
            "docker",
            if cfg!(target_os = "windows") {
                &["docker.exe", "docker"]
            } else {
                &["docker"]
            },
            "--version",
            &cfg.native_tools,
            true, // Optional! Native mode needs zero Docker.
        ),
    ];

    let mut recommended = Vec::new();
    for t in &tools {
        if !t.found {
            continue;
        }
        match t.name.as_str() {
            "blender" => {
                recommended.push("blender-render".to_string());
                recommended.push("blender-synthetic".to_string());
            }
            "ffmpeg" => recommended.push("video-encode".to_string()),
            _ => {}
        }
    }
    // No host Python needed: the agent installs the Python version each AI job asks for (uv).
    recommended.extend(
        crate::domain::PYTHON_AI_CAPABILITIES
            .iter()
            .map(|c| c.to_string()),
    );

    let health_url = format!("{}/health/ready", cfg.backend_url.trim_end_matches('/'));
    let (backend_reachable, backend_detail) = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(4))
        .build()
    {
        Ok(client) => match client.get(&health_url).send().await {
            Ok(resp) if resp.status().is_success() => (
                true,
                format!("HTTP {} ({})", resp.status().as_u16(), health_url),
            ),
            Ok(resp) => (
                false,
                format!("HTTP {} from {}", resp.status().as_u16(), health_url),
            ),
            Err(err) => (false, format!("Unreachable: {err}")),
        },
        Err(err) => (false, format!("HTTP client error: {err}")),
    };

    let agent_path = managed_agent_binary_path();
    let agent_version = probe_agent_version(&agent_path);

    PreflightReport {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        gpus,
        tools,
        recommended_capabilities: recommended,
        backend_reachable,
        backend_detail,
        agent_binary_installed: agent_path.is_file(),
        agent_binary_path: agent_path.to_string_lossy().to_string(),
        agent_version,
        agent_release: crate::release_sync::installed_release(&agent_path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nvidia_smi_csv_with_uuid_and_temp() {
        let sample = "0, GPU-aaaa-1111, NVIDIA GeForce RTX 4090, 24564, 1024, 37, 54\n\
                      1, GPU-bbbb-2222, NVIDIA L4, 23034, 512, 5, [N/A]\n";
        let gpus = parse_nvidia_smi_csv(sample);
        assert_eq!(gpus.len(), 2);
        assert_eq!(gpus[0].uuid, "GPU-aaaa-1111");
        assert_eq!(gpus[0].memory_total_mb, 24564);
        assert_eq!(gpus[0].temperature_c, Some(54));
        assert_eq!(gpus[1].temperature_c, None);
    }

    #[test]
    fn probe_agent_version_returns_none_for_missing_binary() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(probe_agent_version(&dir.path().join("missing-agent")), None);
    }

    #[cfg(unix)]
    #[test]
    fn probe_agent_version_reads_stdout_from_binary() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("xgpu-agent");
        std::fs::write(&bin, "#!/bin/sh\necho 'xgpu-agent v0.20.0'\n").unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            probe_agent_version(&bin).as_deref(),
            Some("xgpu-agent v0.20.0")
        );
    }
}
