//! Cross-platform host preflight scanner (Windows & Linux) — zero Docker required for native mode.

use crate::config_store::managed_agent_binary_path;
use crate::domain::{AgentConfig, GpuSample, NodeLiveStatus, PreflightReport, ToolCheck};
use std::collections::BTreeMap;
use std::path::PathBuf;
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

fn parse_opt_f64(part: Option<&&str>) -> Option<f64> {
    let val = part?.parse::<f64>().ok()?;
    if val.is_finite() {
        Some((val * 10.0).round() / 10.0)
    } else {
        None
    }
}

fn parse_opt_u32(part: Option<&&str>) -> Option<u32> {
    let val = part?.parse::<f64>().ok()?;
    if val.is_finite() && val >= 0.0 {
        Some(val.round() as u32)
    } else {
        None
    }
}

/// Parse CSV lines from:
/// `nvidia-smi --query-gpu=index,uuid,name,memory.total,memory.used,utilization.gpu,temperature.gpu,power.draw,power.limit,clocks.current.sm --format=csv,noheader,nounits`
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
        let temperature_c = parse_opt_u32(parts.get(6));
        let power_draw_w = parse_opt_f64(parts.get(7));
        let power_limit_w = parse_opt_f64(parts.get(8));
        let sm_clock_mhz = parse_opt_u32(parts.get(9));
        gpus.push(GpuSample {
            index,
            uuid,
            name,
            memory_total_mb,
            memory_used_mb,
            utilization_pct,
            temperature_c,
            power_draw_w,
            power_limit_w,
            sm_clock_mhz,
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
                "--query-gpu=index,uuid,name,memory.total,memory.used,utilization.gpu,temperature.gpu,power.draw,power.limit,clocks.current.sm",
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

pub async fn fetch_node_live_status(cfg: &AgentConfig) -> Option<NodeLiveStatus> {
    let token = cfg.server_token.trim();
    let base = cfg.backend_url.trim().trim_end_matches('/');
    if token.is_empty() || base.is_empty() {
        return None;
    }
    let url = format!("{base}/agent/v1/status");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .ok()?;
    let resp = client.get(&url).bearer_auth(token).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json::<NodeLiveStatus>().await.ok()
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

pub fn probe_agent_version(path: &PathBuf) -> Option<String> {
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
            false,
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
            "blender" => recommended.push("blender-render".to_string()),
            "ffmpeg" => recommended.push("video-encode".to_string()),
            "python" => {
                recommended.push("ai-inference".to_string());
                recommended.push("lora-finetune".to_string());
                recommended.push("inference-server".to_string());
            }
            _ => {}
        }
    }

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
        assert_eq!(gpus[0].power_draw_w, None);
        assert_eq!(gpus[1].temperature_c, None);
    }

    #[test]
    fn parses_nvidia_smi_csv_with_power_and_clock() {
        let sample = "0, GPU-aaaa-1111, NVIDIA GeForce RTX 4090, 24564, 12288, 92, 71, 345.67, 450.00, 2520\n\
                      1, GPU-bbbb-2222, NVIDIA L4, 23034, 512, 0, 38, [N/A], [Not Supported], [N/A]\n";
        let gpus = parse_nvidia_smi_csv(sample);
        assert_eq!(gpus.len(), 2);
        assert_eq!(gpus[0].power_draw_w, Some(345.7));
        assert_eq!(gpus[0].power_limit_w, Some(450.0));
        assert_eq!(gpus[0].sm_clock_mhz, Some(2520));
        assert_eq!(gpus[1].power_draw_w, None);
        assert_eq!(gpus[1].power_limit_w, None);
        assert_eq!(gpus[1].sm_clock_mhz, None);
    }

    #[test]
    fn deserializes_node_live_status_from_backend_snake_case() {
        let raw = r#"{
            "server_id": 7,
            "name": "home-4090",
            "status": "ONLINE",
            "lifecycle_state": "SCHEDULABLE",
            "site": "home-lab",
            "tasks_limit": 2,
            "last_heartbeat_at": "2026-12-11T12:00:00",
            "active_workloads": [
                {
                    "attempt_id": 42,
                    "job_id": "abc12345-6789",
                    "task_id": 10,
                    "task_index": 0,
                    "workload_type": "lora-finetune",
                    "status": "RUNNING",
                    "progress": 0.65,
                    "allocated_gpu_uuids": ["GPU-aaaa-1111"],
                    "allocated_cpu_cores": 4.0,
                    "allocated_ram_mb": 16384
                }
            ]
        }"#;
        let parsed: NodeLiveStatus = serde_json::from_str(raw).expect("valid NodeLiveStatus");
        assert_eq!(parsed.server_id, 7);
        assert_eq!(parsed.name, "home-4090");
        assert_eq!(parsed.tasks_limit, 2);
        assert_eq!(parsed.active_workloads.len(), 1);
        assert_eq!(parsed.active_workloads[0].workload_type, "lora-finetune");
        assert_eq!(
            parsed.active_workloads[0].allocated_gpu_uuids,
            vec!["GPU-aaaa-1111"]
        );
    }
}
