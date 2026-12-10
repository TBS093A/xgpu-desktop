//! Persistent configuration store and cross-platform binary path resolution.

use crate::domain::AgentConfig;
use std::fs;
use std::path::{Path, PathBuf};

pub fn app_data_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("xgpu-desktop")
}

pub fn config_file_path() -> PathBuf {
    app_data_dir().join("config.json")
}

pub fn managed_agent_binary_path() -> PathBuf {
    let bin_name = if cfg!(target_os = "windows") {
        "xgpu-agent.exe"
    } else {
        "xgpu-agent"
    };
    app_data_dir().join("bin").join(bin_name)
}

pub fn load_config_from(path: &Path) -> AgentConfig {
    match fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
        Err(_) => AgentConfig::default(),
    }
}

pub fn save_config_to(path: &Path, cfg: &AgentConfig) -> Result<(), String> {
    cfg.validate()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create config dir failed: {e}"))?;
    }
    let serialized =
        serde_json::to_string_pretty(cfg).map_err(|e| format!("serialize config failed: {e}"))?;
    fs::write(path, serialized).map_err(|e| format!("write config failed: {e}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o600);
        let _ = fs::set_permissions(path, perms);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::RunnerMode;

    #[test]
    fn roundtrip_config_and_env_generation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut cfg = AgentConfig::default();
        cfg.backend_url = "https://api.xgpu.local".into();
        cfg.server_token = "tok-secret-123".into();
        cfg.runner_mode = RunnerMode::Native;
        cfg.native_tools
            .insert("blender".into(), "/usr/bin/blender".into());

        save_config_to(&path, &cfg).unwrap();
        let loaded = load_config_from(&path);
        assert_eq!(loaded.backend_url, "https://api.xgpu.local");
        assert_eq!(loaded.runner_mode, RunnerMode::Native);

        let env = loaded.to_agent_env();
        assert_eq!(env.get("XGPU_RUNNER").map(String::as_str), Some("native"));
        assert_eq!(
            env.get("XGPU_NATIVE_TOOLS").map(String::as_str),
            Some("blender=/usr/bin/blender")
        );
    }
}
