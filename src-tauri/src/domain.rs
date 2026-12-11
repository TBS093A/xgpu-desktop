//! Pure domain value objects and configuration contracts for XGPU Desktop.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Execution mode for `xgpu-agent`: Native runs directly on Windows/Linux without Docker;
/// Docker targets VPS / Kubernetes container workflows; Auto picks Docker when present else Native.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunnerMode {
    Native,
    Docker,
    Auto,
}

impl Default for RunnerMode {
    fn default() -> Self {
        Self::Native
    }
}

impl RunnerMode {
    pub fn as_env_value(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Docker => "docker",
            Self::Auto => "auto",
        }
    }
}

/// Lifecycle state of the managed background `xgpu-agent` process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AgentLifecycleState {
    Stopped,
    Starting,
    Running,
    Draining,
    Error,
}

pub const DEFAULT_AGENT_REPO: &str = "TBS093A/xgpu-agent";
pub const LEGACY_AGENT_REPO: &str = "TBS093A/render-app-scripts";
pub const DESKTOP_RELEASE_REPO: &str = "TBS093A/xgpu-desktop";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentConfig {
    pub backend_url: String,
    pub server_token: String,
    pub runner_mode: RunnerMode,
    pub capabilities: Vec<String>,
    pub site: String,
    pub work_dir: String,
    pub gpus: String,
    pub release_repo: String,
    pub include_prerelease: bool,
    pub minimize_to_tray: bool,
    pub auto_start_agent: bool,
    pub native_tools: BTreeMap<String, String>,
}

impl Default for AgentConfig {
    fn default() -> Self {
        let default_work = dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("xgpu-desktop")
            .join("work")
            .to_string_lossy()
            .to_string();

        Self {
            backend_url: "http://localhost:8080/api".to_string(),
            server_token: String::new(),
            runner_mode: RunnerMode::Native,
            capabilities: vec![
                "blender-render".to_string(),
                "video-encode".to_string(),
                "ai-inference".to_string(),
            ],
            site: "local-desktop".to_string(),
            work_dir: default_work,
            gpus: "auto".to_string(),
            release_repo: DEFAULT_AGENT_REPO.to_string(),
            include_prerelease: false,
            minimize_to_tray: true,
            auto_start_agent: false,
            native_tools: BTreeMap::new(),
        }
    }
}

impl AgentConfig {
    pub fn validate(&self) -> Result<(), String> {
        let url = self.backend_url.trim();
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err("Backend URL must start with http:// or https://".to_string());
        }
        if self.release_repo.trim().split('/').count() != 2 {
            return Err("release_repo must be in owner/repo format".to_string());
        }
        Ok(())
    }

    /// Build `XGPU_*` environment variables passed to the managed `xgpu-agent` binary.
    pub fn to_agent_env(&self) -> BTreeMap<String, String> {
        let mut env = BTreeMap::new();
        env.insert("XGPU_BACKEND_URL".into(), self.backend_url.trim().into());
        env.insert("XGPU_SERVER_TOKEN".into(), self.server_token.trim().into());
        env.insert("XGPU_RUNNER".into(), self.runner_mode.as_env_value().into());
        env.insert("XGPU_CAPABILITIES".into(), self.capabilities.join(","));
        if !self.site.trim().is_empty() {
            env.insert("XGPU_SITE".into(), self.site.trim().into());
        }
        if !self.work_dir.trim().is_empty() {
            env.insert("XGPU_WORK_DIR".into(), self.work_dir.trim().into());
        }
        env.insert("XGPU_GPUS".into(), self.gpus.trim().into());

        if !self.native_tools.is_empty() {
            let pairs: Vec<String> = self
                .native_tools
                .iter()
                .filter(|(_, v)| !v.trim().is_empty())
                .map(|(k, v)| format!("{}={}", k.trim(), v.trim()))
                .collect();
            if !pairs.is_empty() {
                env.insert("XGPU_NATIVE_TOOLS".into(), pairs.join(","));
            }
        }
        env
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuSample {
    pub index: u32,
    pub uuid: String,
    pub name: String,
    pub memory_total_mb: u64,
    pub memory_used_mb: u64,
    pub utilization_pct: u32,
    pub temperature_c: Option<u32>,
    pub power_draw_w: Option<f64>,
    pub power_limit_w: Option<f64>,
    pub sm_clock_mhz: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveWorkload {
    #[serde(alias = "attempt_id")]
    pub attempt_id: i64,
    #[serde(alias = "job_id")]
    pub job_id: String,
    #[serde(alias = "task_id")]
    pub task_id: i64,
    #[serde(alias = "task_index")]
    pub task_index: i64,
    #[serde(alias = "workload_type")]
    pub workload_type: String,
    pub status: String,
    #[serde(default)]
    pub progress: f64,
    #[serde(default, alias = "assigned_at")]
    pub assigned_at: Option<String>,
    #[serde(default, alias = "started_at")]
    pub started_at: Option<String>,
    #[serde(default, alias = "allocated_gpu_uuids")]
    pub allocated_gpu_uuids: Vec<String>,
    #[serde(default, alias = "allocated_cpu_cores")]
    pub allocated_cpu_cores: f64,
    #[serde(default, alias = "allocated_ram_mb")]
    pub allocated_ram_mb: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeLiveStatus {
    #[serde(alias = "server_id")]
    pub server_id: i64,
    pub name: String,
    pub status: String,
    #[serde(alias = "lifecycle_state")]
    pub lifecycle_state: String,
    pub site: String,
    #[serde(alias = "tasks_limit")]
    pub tasks_limit: i64,
    #[serde(default, alias = "last_heartbeat_at")]
    pub last_heartbeat_at: Option<String>,
    #[serde(default, alias = "active_workloads")]
    pub active_workloads: Vec<ActiveWorkload>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCheck {
    pub name: String,
    pub found: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub optional: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreflightReport {
    pub os: String,
    pub arch: String,
    pub gpus: Vec<GpuSample>,
    pub tools: Vec<ToolCheck>,
    pub recommended_capabilities: Vec<String>,
    pub backend_reachable: bool,
    pub backend_detail: String,
    pub agent_binary_installed: bool,
    pub agent_binary_path: String,
    pub agent_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInfo {
    pub tag: String,
    pub asset_name: String,
    pub download_url: String,
    pub sha256_url: Option<String>,
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncResult {
    pub tag: String,
    pub installed_path: String,
    pub sha256: String,
    pub verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopUpdateInfo {
    pub current_version: String,
    pub latest_tag: String,
    pub update_available: bool,
    pub asset_name: String,
    pub download_url: String,
    pub sha256_url: Option<String>,
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopUpdateResult {
    pub tag: String,
    pub installer_path: String,
    pub sha256: String,
    pub verified: bool,
    pub launched: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatusSnapshot {
    pub state: AgentLifecycleState,
    pub pid: Option<u32>,
    pub runner_mode: RunnerMode,
    pub started_at: Option<String>,
    pub last_error: Option<String>,
    pub agent_binary_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub timestamp: String,
    pub stream: String,
    pub line: String,
}
