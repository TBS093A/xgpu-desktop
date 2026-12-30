//! Background `xgpu-agent` child process supervisor with bounded ring-buffer logging, clean
//! shutdown, and automatic restart after verified remote self-upgrades (exit code 42).

use crate::config_store::{
    config_file_path, desktop_update_request_path, load_config_from, managed_agent_binary_path,
};
use crate::domain::{AgentConfig, AgentLifecycleState, AgentStatusSnapshot, LogEntry, RunnerMode};
use chrono::Utc;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::oneshot;

const MAX_LOG_LINES: usize = 2000;
const UPGRADE_RESTART_EXIT_CODE: i32 = 42;
const DESKTOP_UPGRADE_EXIT_CODE: i32 = 43;

/// Callbacks invoked by `AgentProcessManager` for UI updates and remote upgrade handoffs.
pub struct SupervisorCallbacks {
    pub on_log: Arc<dyn Fn(LogEntry) + Send + Sync>,
    pub on_status: Arc<dyn Fn(AgentStatusSnapshot) + Send + Sync>,
    pub on_agent_upgraded: Arc<dyn Fn() + Send + Sync>,
    pub on_desktop_upgrade: Arc<dyn Fn() + Send + Sync>,
}

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct SupervisorInner {
    state: AgentLifecycleState,
    runner_mode: RunnerMode,
    pid: Option<u32>,
    started_at: Option<String>,
    last_error: Option<String>,
    binary_path: PathBuf,
    logs: VecDeque<LogEntry>,
    stop_tx: Option<oneshot::Sender<oneshot::Sender<()>>>,
}

#[derive(Clone)]
pub struct AgentProcessManager {
    inner: Arc<Mutex<SupervisorInner>>,
}

impl Default for AgentProcessManager {
    fn default() -> Self {
        Self::new(managed_agent_binary_path())
    }
}

impl AgentProcessManager {
    pub fn new(binary_path: PathBuf) -> Self {
        Self {
            inner: Arc::new(Mutex::new(SupervisorInner {
                state: AgentLifecycleState::Stopped,
                runner_mode: RunnerMode::Native,
                pid: None,
                started_at: None,
                last_error: None,
                binary_path,
                logs: VecDeque::with_capacity(MAX_LOG_LINES),
                stop_tx: None,
            })),
        }
    }

    pub fn push_log(&self, stream: &str, line: String) {
        if let Ok(mut guard) = self.inner.lock() {
            if guard.logs.len() >= MAX_LOG_LINES {
                guard.logs.pop_front();
            }
            guard.logs.push_back(LogEntry {
                timestamp: Utc::now().to_rfc3339(),
                stream: stream.to_string(),
                line,
            });
        }
    }

    pub fn logs(&self) -> Vec<LogEntry> {
        self.inner
            .lock()
            .map(|g| g.logs.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear_logs(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.logs.clear();
        }
    }

    fn snapshot_locked(guard: &SupervisorInner) -> AgentStatusSnapshot {
        AgentStatusSnapshot {
            state: guard.state,
            pid: guard.pid,
            runner_mode: guard.runner_mode,
            started_at: guard.started_at.clone(),
            last_error: guard.last_error.clone(),
            agent_binary_path: guard.binary_path.to_string_lossy().to_string(),
        }
    }

    pub fn status(&self) -> AgentStatusSnapshot {
        let guard = self.inner.lock().unwrap();
        Self::snapshot_locked(&guard)
    }

    fn spawn_child(bin: &Path, cfg: &AgentConfig) -> Result<Child, String> {
        let mut cmd = Command::new(bin);
        cmd.envs(cfg.to_agent_env())
            .env("XGPU_DESKTOP_SUPERVISED", "1")
            .env("XGPU_DESKTOP_VERSION", env!("CARGO_PKG_VERSION"))
            .env(
                "XGPU_DESKTOP_UPDATE_REQUEST",
                desktop_update_request_path().to_string_lossy().to_string(),
            )
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        #[cfg(target_os = "windows")]
        {
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        cmd.spawn()
            .map_err(|e| format!("Failed to spawn xgpu-agent: {e}"))
    }

    fn attach_pipes(&self, child: &mut Child, on_log: &Arc<dyn Fn(LogEntry) + Send + Sync>) {
        if let Some(out) = child.stdout.take() {
            let mgr = self.clone();
            let cb = Arc::clone(on_log);
            tokio::spawn(async move {
                let mut reader = BufReader::new(out).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let entry = LogEntry {
                        timestamp: Utc::now().to_rfc3339(),
                        stream: "stdout".into(),
                        line: line.clone(),
                    };
                    mgr.push_log("stdout", line);
                    cb(entry);
                }
            });
        }

        if let Some(err) = child.stderr.take() {
            let mgr = self.clone();
            let cb = Arc::clone(on_log);
            tokio::spawn(async move {
                let mut reader = BufReader::new(err).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let entry = LogEntry {
                        timestamp: Utc::now().to_rfc3339(),
                        stream: "stderr".into(),
                        line: line.clone(),
                    };
                    mgr.push_log("stderr", line);
                    cb(entry);
                }
            });
        }
    }

    pub async fn start<F>(
        &self,
        cfg: &AgentConfig,
        on_log: F,
    ) -> Result<AgentStatusSnapshot, String>
    where
        F: Fn(LogEntry) + Send + Sync + 'static,
    {
        self.start_with_callbacks(
            cfg,
            SupervisorCallbacks {
                on_log: Arc::new(on_log),
                on_status: Arc::new(|_| {}),
                on_agent_upgraded: Arc::new(|| {}),
                on_desktop_upgrade: Arc::new(|| {}),
            },
        )
        .await
    }

    pub async fn start_with_callbacks(
        &self,
        cfg: &AgentConfig,
        callbacks: SupervisorCallbacks,
    ) -> Result<AgentStatusSnapshot, String> {
        cfg.validate()?;
        if cfg.server_token.trim().is_empty() {
            return Err("XGPU Server Token is required before starting the agent".to_string());
        }

        let bin = {
            let guard = self.inner.lock().unwrap();
            if guard.state == AgentLifecycleState::Running
                || guard.state == AgentLifecycleState::Starting
            {
                return Ok(Self::snapshot_locked(&guard));
            }
            guard.binary_path.clone()
        };

        if !bin.is_file() {
            return Err(format!(
                "Agent binary not found at {}. Use Sync tab to download verified xgpu-agent.",
                bin.display()
            ));
        }

        // Clean up any leftover .old backup from a previous Windows self-upgrade.
        let _ = std::fs::remove_file(format!("{}.old", bin.display()));

        // One agent per node: an agent left by an earlier desktop (one that was updated or
        // crashed) would keep the old binary running and locked, heartbeating as this node.
        stop_stray_agents(&bin);

        let mut child = Self::spawn_child(&bin, cfg)?;
        let pid = child.id();
        let on_log_arc = callbacks.on_log;
        let on_status_arc = callbacks.on_status;
        let on_upgraded_arc = callbacks.on_agent_upgraded;
        let on_desktop_upgrade_arc = callbacks.on_desktop_upgrade;
        self.attach_pipes(&mut child, &on_log_arc);

        let (stop_tx, mut stop_rx) = oneshot::channel::<oneshot::Sender<()>>();
        {
            let mut guard = self.inner.lock().unwrap();
            guard.state = AgentLifecycleState::Running;
            guard.runner_mode = cfg.runner_mode;
            guard.pid = pid;
            guard.started_at = Some(Utc::now().to_rfc3339());
            guard.last_error = None;
            guard.stop_tx = Some(stop_tx);
        }

        self.push_log(
            "system",
            format!(
                "Started xgpu-agent (pid={:?}, mode={})",
                pid,
                cfg.runner_mode.as_env_value()
            ),
        );

        let mgr = self.clone();
        let cfg_clone = cfg.clone();
        let bin_clone = bin.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    stop_done = &mut stop_rx => {
                        let _ = child.start_kill();
                        let _ = child.wait().await;
                        if let Ok(done_tx) = stop_done {
                            let _ = done_tx.send(());
                        }
                        break;
                    }
                    exit_res = child.wait() => {
                        let code = exit_res.ok().and_then(|s| s.code());
                        if code == Some(UPGRADE_RESTART_EXIT_CODE) {
                            mgr.push_log("system", "xgpu-agent self-upgraded — restarting automatically...".into());
                            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                            let _ = std::fs::remove_file(format!("{}.old", bin_clone.display()));
                            let cfg_path = config_file_path();
                            let latest_cfg = if cfg_path.is_file() {
                                let loaded = load_config_from(&cfg_path);
                                if loaded.server_token.trim().is_empty() {
                                    cfg_clone.clone()
                                } else {
                                    loaded
                                }
                            } else {
                                cfg_clone.clone()
                            };
                            match Self::spawn_child(&bin_clone, &latest_cfg) {
                                Ok(mut next_child) => {
                                    let next_pid = next_child.id();
                                    mgr.attach_pipes(&mut next_child, &on_log_arc);
                                    let snap = {
                                        let mut guard = mgr.inner.lock().unwrap();
                                        guard.state = AgentLifecycleState::Running;
                                        guard.pid = next_pid;
                                        guard.started_at = Some(Utc::now().to_rfc3339());
                                        guard.last_error = None;
                                        Self::snapshot_locked(&guard)
                                    };
                                    mgr.push_log("system", format!("Restarted upgraded xgpu-agent (pid={next_pid:?})"));
                                    on_status_arc(snap);
                                    on_upgraded_arc();
                                    child = next_child;
                                    continue;
                                }
                                Err(err) => {
                                    mgr.push_log("stderr", format!("Failed to restart upgraded xgpu-agent: {err}"));
                                    let snap = {
                                        let mut guard = mgr.inner.lock().unwrap();
                                        guard.state = AgentLifecycleState::Stopped;
                                        guard.pid = None;
                                        guard.last_error = Some(err);
                                        guard.stop_tx = None;
                                        Self::snapshot_locked(&guard)
                                    };
                                    on_status_arc(snap);
                                    break;
                                }
                            }
                        }
                        if code == Some(DESKTOP_UPGRADE_EXIT_CODE) {
                            mgr.push_log("system", "xgpu-agent verified XGPU Desktop update — handing off to silent installer...".into());
                            let snap = {
                                let mut guard = mgr.inner.lock().unwrap();
                                guard.state = AgentLifecycleState::Stopped;
                                guard.pid = None;
                                guard.stop_tx = None;
                                Self::snapshot_locked(&guard)
                            };
                            on_status_arc(snap);
                            on_desktop_upgrade_arc();
                            break;
                        }
                        mgr.push_log("system", format!("xgpu-agent exited (code={code:?})"));
                        let snap = {
                            let mut guard = mgr.inner.lock().unwrap();
                            guard.state = AgentLifecycleState::Stopped;
                            guard.pid = None;
                            guard.stop_tx = None;
                            Self::snapshot_locked(&guard)
                        };
                        on_status_arc(snap);
                        break;
                    }
                }
            }
        });

        Ok(self.status())
    }

    pub async fn stop(&self) -> Result<AgentStatusSnapshot, String> {
        let stop_tx = {
            let mut guard = self.inner.lock().unwrap();
            guard.state = AgentLifecycleState::Draining;
            guard.stop_tx.take()
        };

        if let Some(tx) = stop_tx {
            self.push_log("system", "Stopping xgpu-agent process...".into());
            let (done_tx, done_rx) = oneshot::channel();
            if tx.send(done_tx).is_ok() {
                let _ = tokio::time::timeout(std::time::Duration::from_secs(10), done_rx).await;
            }
        }

        {
            let mut guard = self.inner.lock().unwrap();
            guard.state = AgentLifecycleState::Stopped;
            guard.pid = None;
        }
        self.push_log("system", "xgpu-agent stopped".into());
        Ok(self.status())
    }

    pub fn is_running(&self) -> bool {
        matches!(
            self.inner.lock().unwrap().state,
            AgentLifecycleState::Running | AgentLifecycleState::Starting
        )
    }
}

/// Ends every process of the managed agent binary that this desktop did not start (Windows:
/// by image name; the managed child must be stopped first). Elsewhere a no-op: there the
/// binary can be replaced while it runs and the desktop owns its child.
pub fn stop_stray_agents(binary: &Path) {
    #[cfg(target_os = "windows")]
    if let Some(image) = binary.file_name() {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/F", "/T", "/IM"])
            .arg(image)
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(target_os = "windows"))]
    let _ = binary;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_bounds_log_entries() {
        let mgr = AgentProcessManager::new(PathBuf::from("/nonexistent/xgpu-agent"));
        for i in 0..(MAX_LOG_LINES + 50) {
            mgr.push_log("stdout", format!("line-{i}"));
        }
        let logs = mgr.logs();
        assert_eq!(logs.len(), MAX_LOG_LINES);
        assert_eq!(logs.first().unwrap().line, "line-50");
    }

    #[tokio::test]
    async fn start_while_running_returns_status_without_deadlocking() {
        let mgr = AgentProcessManager::new(PathBuf::from("/nonexistent/xgpu-agent"));
        {
            let mut guard = mgr.inner.lock().unwrap();
            guard.state = AgentLifecycleState::Running;
            guard.pid = Some(4242);
        }
        let cfg = AgentConfig {
            server_token: "tok-test".into(),
            ..AgentConfig::default()
        };

        let snap = tokio::time::timeout(std::time::Duration::from_secs(2), mgr.start(&cfg, |_| {}))
            .await
            .expect("start() must not deadlock when already Running")
            .expect("start() should return existing Running snapshot");

        assert_eq!(snap.state, AgentLifecycleState::Running);
        assert_eq!(snap.pid, Some(4242));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn exit_code_42_automatically_restarts_agent_and_fires_upgraded_callback() {
        use std::os::unix::fs::PermissionsExt;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("runs.txt");
        let script = dir.path().join("fake-agent.sh");
        // First run exits 42 (upgrade restart); second run sleeps until stopped.
        let body = format!(
            "#!/bin/sh\n\
             if [ ! -f \"{m}\" ]; then\n\
               echo \"first:$XGPU_DESKTOP_SUPERVISED:$XGPU_DESKTOP_VERSION\" > \"{m}\"\n\
               exit 42\n\
             fi\n\
             echo \"second\" >> \"{m}\"\n\
             sleep 30\n",
            m = marker.display()
        );
        std::fs::write(&script, body).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let mgr = AgentProcessManager::new(script);
        let cfg = AgentConfig {
            server_token: "tok-test".into(),
            ..AgentConfig::default()
        };
        let upgraded_count = Arc::new(AtomicUsize::new(0));
        let upgraded_clone = Arc::clone(&upgraded_count);

        mgr.start_with_callbacks(
            &cfg,
            SupervisorCallbacks {
                on_log: Arc::new(|_| {}),
                on_status: Arc::new(|_| {}),
                on_agent_upgraded: Arc::new(move || {
                    upgraded_clone.fetch_add(1, Ordering::SeqCst);
                }),
                on_desktop_upgrade: Arc::new(|| {}),
            },
        )
        .await
        .unwrap();

        // Wait up to 3s for exit-42 respawn + callback.
        for _ in 0..60 {
            if upgraded_count.load(Ordering::SeqCst) >= 1 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(upgraded_count.load(Ordering::SeqCst), 1);
        assert!(mgr.is_running());

        let runs = std::fs::read_to_string(&marker).unwrap();
        assert!(
            runs.contains("first:1:"),
            "expected supervised env in {runs}"
        );
        assert!(
            runs.contains("second"),
            "expected respawned second run in {runs}"
        );

        let stopped = mgr.stop().await.unwrap();
        assert_eq!(stopped.state, AgentLifecycleState::Stopped);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn exit_code_43_triggers_desktop_upgrade_callback_and_stops_cleanly() {
        use std::os::unix::fs::PermissionsExt;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake-agent-desktop-upgrade.sh");
        std::fs::write(&script, "#!/bin/sh\nexit 43\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let mgr = AgentProcessManager::new(script);
        let cfg = AgentConfig {
            server_token: "tok-test".into(),
            ..AgentConfig::default()
        };
        let desktop_calls = Arc::new(AtomicUsize::new(0));
        let desktop_clone = Arc::clone(&desktop_calls);

        mgr.start_with_callbacks(
            &cfg,
            SupervisorCallbacks {
                on_log: Arc::new(|_| {}),
                on_status: Arc::new(|_| {}),
                on_agent_upgraded: Arc::new(|| {}),
                on_desktop_upgrade: Arc::new(move || {
                    desktop_clone.fetch_add(1, Ordering::SeqCst);
                }),
            },
        )
        .await
        .unwrap();

        for _ in 0..40 {
            if desktop_calls.load(Ordering::SeqCst) >= 1 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(desktop_calls.load(Ordering::SeqCst), 1);
        assert_eq!(mgr.status().state, AgentLifecycleState::Stopped);
    }
}
