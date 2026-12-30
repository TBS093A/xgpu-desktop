//! Pure domain value objects and configuration contracts for XGPU Desktop.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Execution mode for `xgpu-agent`: Native runs directly on Windows/Linux without Docker;
/// Docker targets VPS / Kubernetes container workflows; Auto picks Docker when present else Native.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunnerMode {
    #[default]
    Native,
    Docker,
    Auto,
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

/// Python AI & distributed training workloads a node with managed Python (uv) can take.
/// The backend places a task only on a node that lists the task's workload name among its capabilities.
pub const PYTHON_AI_CAPABILITIES: &[&str] = &[
    "batch-inference",
    "inference-server",
    "image-generation",
    "lora-finetune",
    "pytorch-ddp",
    "diloco",
];
/// Capability older builds offered by default; no backend workload has this name.
pub const LEGACY_AI_CAPABILITY: &str = "ai-inference";

/// Replaces the legacy `ai-inference` with the Python AI workloads it stood for and drops
/// duplicates, keeping the order.
pub fn normalize_capabilities(capabilities: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for capability in capabilities {
        let expanded: Vec<String> = if capability.trim() == LEGACY_AI_CAPABILITY {
            PYTHON_AI_CAPABILITIES
                .iter()
                .map(|c| c.to_string())
                .collect()
        } else {
            vec![capability.trim().to_string()]
        };
        for name in expanded {
            if !name.is_empty() && !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentConfig {
    pub backend_url: String,
    pub server_token: String,
    pub runner_mode: RunnerMode,
    pub capabilities: Vec<String>,
    pub site: String,
    #[serde(default)]
    pub address: String,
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
                "blender-synthetic".to_string(),
                "video-encode".to_string(),
                "gltf-preview".to_string(),
                "batch-inference".to_string(),
                "inference-server".to_string(),
                "image-generation".to_string(),
                "lora-finetune".to_string(),
                "pytorch-ddp".to_string(),
                "diloco".to_string(),
            ],
            site: "local-desktop".to_string(),
            address: String::new(),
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
        if !self.address.trim().is_empty() {
            env.insert("XGPU_ADDRESS".into(), self.address.trim().into());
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
    /// What `xgpu-agent --version` prints: the commit the binary was built from.
    pub agent_version: Option<String>,
    /// The release tag the desktop installed (None: not installed by this desktop's Sync).
    pub agent_release: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInfo {
    pub tag: String,
    pub asset_name: String,
    pub download_url: String,
    pub sha256_url: Option<String>,
    #[serde(default)]
    pub signature_url: Option<String>,
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncResult {
    pub tag: String,
    pub installed_path: String,
    pub sha256: String,
    pub verified: bool,
    #[serde(default)]
    pub signature_verified: bool,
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
    #[serde(default)]
    pub signature_url: Option<String>,
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopUpdateResult {
    pub tag: String,
    pub installer_path: String,
    pub sha256: String,
    pub verified: bool,
    #[serde(default)]
    pub signature_verified: bool,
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
