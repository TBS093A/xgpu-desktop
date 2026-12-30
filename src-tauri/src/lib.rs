//! XGPU Desktop Tauri v2 library entrypoint wiring domain services to IPC commands & System Tray.

pub mod config_store;
pub mod domain;
pub mod node_work;
pub mod preflight;
pub mod process_manager;
pub mod release_sync;
pub mod tray;

use config_store::{config_file_path, load_config_from, save_config_to};
use domain::{
    AgentConfig, AgentStatusSnapshot, GpuSample, LogEntry, PreflightReport, ReleaseInfo, SyncResult,
};
use process_manager::{AgentProcessManager, SupervisorCallbacks};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State, WindowEvent};

struct AppState {
    manager: AgentProcessManager,
}

#[tauri::command]
fn get_config() -> AgentConfig {
    load_config_from(&config_file_path())
}

#[tauri::command]
fn save_config(config: AgentConfig) -> Result<AgentConfig, String> {
    save_config_to(&config_file_path(), &config)?;
    Ok(config)
}

#[tauri::command]
async fn get_preflight() -> PreflightReport {
    let cfg = load_config_from(&config_file_path());
    preflight::run_preflight(&cfg).await
}

#[tauri::command]
fn get_gpus() -> Vec<GpuSample> {
    preflight::query_gpus()
}

#[tauri::command]
fn get_agent_status(state: State<'_, AppState>) -> AgentStatusSnapshot {
    state.manager.status()
}

#[tauri::command]
fn get_agent_logs(state: State<'_, AppState>) -> Vec<LogEntry> {
    state.manager.logs()
}

#[tauri::command]
fn clear_agent_logs(state: State<'_, AppState>) {
    state.manager.clear_logs();
}

#[tauri::command]
async fn start_agent(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AgentStatusSnapshot, String> {
    start_managed_agent(&app, &state).await
}

async fn start_managed_agent(
    app: &AppHandle,
    state: &AppState,
) -> Result<AgentStatusSnapshot, String> {
    start_agent_with_manager(app, &state.manager).await
}

async fn start_agent_with_manager(
    app: &AppHandle,
    manager: &AgentProcessManager,
) -> Result<AgentStatusSnapshot, String> {
    let cfg = load_config_from(&config_file_path());
    let log_app = app.clone();
    let status_app = app.clone();
    let upgraded_app = app.clone();
    let desktop_app = app.clone();
    let desktop_mgr = manager.clone();
    let status = manager
        .start_with_callbacks(
            &cfg,
            SupervisorCallbacks {
                on_log: Arc::new(move |entry| {
                    let _ = log_app.emit("agent://log", entry);
                }),
                on_status: Arc::new(move |snap| {
                    let _ = status_app.emit("agent://status", snap);
                }),
                on_agent_upgraded: Arc::new(move || {
                    let _ = upgraded_app.emit("agent://upgraded", ());
                }),
                on_desktop_upgrade: Arc::new(move || {
                    let handle = desktop_app.clone();
                    let mgr = desktop_mgr.clone();
                    tauri::async_runtime::spawn(async move {
                        let req_path = config_store::desktop_update_request_path();
                        let updates_root = config_store::desktop_updates_dir();
                        match release_sync::read_and_verify_desktop_update_request(
                            &req_path,
                            &updates_root,
                        ) {
                            Ok(req) => {
                                match release_sync::launch_desktop_installer(
                                    &PathBuf::from(&req.installer_path),
                                    &req.tag,
                                    req.silent,
                                ) {
                                    Ok((launched, msg)) => {
                                        mgr.push_log("system", msg);
                                        if launched {
                                            tokio::time::sleep(std::time::Duration::from_millis(
                                                500,
                                            ))
                                            .await;
                                            handle.exit(0);
                                        }
                                    }
                                    Err(err) => {
                                        mgr.push_log(
                                            "stderr",
                                            format!("Remote desktop update launch failed: {err}"),
                                        );
                                    }
                                }
                            }
                            Err(err) => {
                                mgr.push_log(
                                    "stderr",
                                    format!("Remote desktop update verification failed: {err}"),
                                );
                            }
                        }
                    });
                }),
            },
        )
        .await?;
    let _ = app.emit("agent://status", &status);
    Ok(status)
}

#[tauri::command]
async fn stop_agent(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AgentStatusSnapshot, String> {
    let status = state.manager.stop().await?;
    let _ = app.emit("agent://status", &status);
    Ok(status)
}

#[tauri::command]
async fn get_node_work() -> Result<serde_json::Value, String> {
    node_work::fetch_node_work(&load_config_from(&config_file_path())).await
}

#[tauri::command]
async fn get_node_attempt(attempt_id: i64) -> Result<serde_json::Value, String> {
    node_work::fetch_node_attempt(&load_config_from(&config_file_path()), attempt_id).await
}

#[tauri::command]
async fn check_agent_release() -> Result<ReleaseInfo, String> {
    let cfg = load_config_from(&config_file_path());
    release_sync::check_latest_release(&cfg.release_repo, cfg.include_prerelease).await
}

#[tauri::command]
async fn sync_agent_release(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SyncResult, String> {
    let cfg = load_config_from(&config_file_path());
    let release =
        release_sync::check_latest_release(&cfg.release_repo, cfg.include_prerelease).await?;
    // Stop the agent (and any left by an earlier desktop) before swapping the binary, then
    // start the new one if an agent was running: a synced but not restarted node keeps the old build.
    let was_running = state.manager.is_running();
    let _ = state.manager.stop().await;
    process_manager::stop_stray_agents(&config_store::managed_agent_binary_path());
    let res = release_sync::download_and_install_release(&release, None).await?;
    if was_running {
        start_managed_agent(&app, &state).await?;
    }
    let _ = app.emit("agent://status", state.manager.status());
    Ok(res)
}

#[tauri::command]
async fn bootstrap_agent_deps(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let cfg = load_config_from(&config_file_path());
    let bin = config_store::managed_agent_binary_path();
    if !bin.is_file() {
        return Err(format!(
            "Agent binary not found at {}. Najpierw pobierz xgpu-agent w zakładce Sync.",
            bin.display()
        ));
    }
    let mode = cfg.runner_mode.as_env_value().to_string();
    let work_dir = cfg.work_dir.trim().to_string();
    state.manager.push_log(
        "system",
        format!("Running xgpu-agent bootstrap (runner={mode})..."),
    );

    let mut cmd = tokio::process::Command::new(&bin);
    cmd.args(["bootstrap", "--runner", &mode]);
    if !work_dir.is_empty() {
        cmd.args(["--work-dir", &work_dir]);
    }
    if !cfg.gpus.trim().is_empty() {
        cmd.args(["--gpus", cfg.gpus.trim()]);
    }
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(0x0800_0000);
    }

    let output = cmd
        .output()
        .await
        .map_err(|e| format!("Nie udało się uruchomić xgpu-agent bootstrap: {e}"))?;

    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let entry = LogEntry {
            timestamp: chrono::Utc::now().to_rfc3339(),
            stream: "stdout".into(),
            line: line.to_string(),
        };
        state.manager.push_log("stdout", line.to_string());
        let _ = app.emit("agent://log", entry);
    }
    for line in String::from_utf8_lossy(&output.stderr).lines() {
        let entry = LogEntry {
            timestamp: chrono::Utc::now().to_rfc3339(),
            stream: "stderr".into(),
            line: line.to_string(),
        };
        state.manager.push_log("stderr", line.to_string());
        let _ = app.emit("agent://log", entry);
    }

    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if detail.is_empty() {
            format!(
                "xgpu-agent bootstrap zakończył się kodem {:?}",
                output.status.code()
            )
        } else {
            detail
        });
    }
    Ok(format!("Zależności procesów gotowe (tryb: {mode})."))
}

#[tauri::command]
async fn check_desktop_update() -> Result<domain::DesktopUpdateInfo, String> {
    let cfg = load_config_from(&config_file_path());
    release_sync::check_desktop_update(
        domain::DESKTOP_RELEASE_REPO,
        env!("CARGO_PKG_VERSION"),
        cfg.include_prerelease,
    )
    .await
}

#[tauri::command]
async fn install_desktop_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<domain::DesktopUpdateResult, String> {
    let cfg = load_config_from(&config_file_path());
    let info = release_sync::check_desktop_update(
        domain::DESKTOP_RELEASE_REPO,
        env!("CARGO_PKG_VERSION"),
        cfg.include_prerelease,
    )
    .await?;
    // Stop the managed agent cleanly before launching the desktop installer.
    let _ = state.manager.stop().await;
    let _ = app.emit("agent://status", state.manager.status());

    let res = release_sync::download_and_launch_desktop_update(&info).await?;

    #[cfg(target_os = "windows")]
    if res.launched {
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(800)).await;
            handle.exit(0);
        });
    }

    Ok(res)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let manager = AgentProcessManager::default();
    let tray_manager = manager.clone();

    tauri::Builder::default()
        .manage(AppState {
            manager: manager.clone(),
        })
        .setup(move |app| {
            tray::setup_tray(app.handle(), tray_manager.clone())?;

            // Optional auto-start of the background agent on app launch (or forced after remote desktop upgrade).
            let cfg = load_config_from(&config_file_path());
            let force_autostart = std::env::args().any(|a| a == "--auto-start-agent");
            if (cfg.auto_start_agent || force_autostart) && !cfg.server_token.trim().is_empty() {
                let mgr = manager.clone();
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = start_agent_with_manager(&handle, &mgr).await;
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Minimize to tray instead of terminating the GPU worker when closing the window.
            if let WindowEvent::CloseRequested { api, .. } = event {
                let cfg = load_config_from(&config_file_path());
                if cfg.minimize_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            get_preflight,
            get_gpus,
            get_agent_status,
            get_agent_logs,
            clear_agent_logs,
            start_agent,
            stop_agent,
            get_node_work,
            get_node_attempt,
            check_agent_release,
            sync_agent_release,
            bootstrap_agent_deps,
            check_desktop_update,
            install_desktop_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running XGPU Desktop");
}
