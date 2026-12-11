//! Persistent configuration store and cross-platform binary path resolution.

use crate::domain::{AgentConfig, DEFAULT_AGENT_REPO, LEGACY_AGENT_REPO};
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

pub fn desktop_updates_dir() -> PathBuf {
    app_data_dir().join("updates")
}

pub fn load_config_from(path: &Path) -> AgentConfig {
    let mut cfg: AgentConfig = match fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
        Err(_) => AgentConfig::default(),
    };
    if cfg.release_repo.trim().is_empty()
        || cfg.release_repo.trim().eq_ignore_ascii_case(LEGACY_AGENT_REPO)
    {
        cfg.release_repo = DEFAULT_AGENT_REPO.to_string();
    }
    cfg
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
        assert_eq!(loaded.release_repo, DEFAULT_AGENT_REPO);

        let env = loaded.to_agent_env();
        assert_eq!(env.get("XGPU_RUNNER").map(String::as_str), Some("native"));
        assert_eq!(
            env.get("XGPU_NATIVE_TOOLS").map(String::as_str),
            Some("blender=/usr/bin/blender")
        );
    }

    #[test]
    fn migrates_legacy_release_repo_and_ignores_removed_github_token() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let legacy_json = r#"{
            "backendUrl": "https://api.xgpu.local",
            "serverToken": "tok-123",
            "runnerMode": "native",
            "capabilities": ["blender-render"],
            "site": "home",
            "workDir": "/tmp/work",
            "gpus": "auto",
            "releaseRepo": "TBS093A/render-app-scripts",
            "githubToken": "old-unused-token",
            "includePrerelease": false,
            "minimizeToTray": true,
            "autoStartAgent": false,
            "nativeTools": {}
        }"#;
        fs::write(&path, legacy_json).unwrap();
        let loaded = load_config_from(&path);
        assert_eq!(loaded.release_repo, DEFAULT_AGENT_REPO);
        assert_eq!(loaded.backend_url, "https://api.xgpu.local");
    }
}
