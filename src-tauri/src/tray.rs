//! Cross-platform System Tray integration (Windows & Linux) via Tauri v2 `tray-icon`.

use crate::config_store::{config_file_path, load_config_from};
use crate::process_manager::AgentProcessManager;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Runtime};

pub fn setup_tray<R: Runtime>(
    app: &AppHandle<R>,
    manager: AgentProcessManager,
) -> Result<(), Box<dyn std::error::Error>> {
    let show_item = MenuItem::with_id(app, "show", "Otwórz XGPU Desktop", true, None::<&str>)?;
    let start_item = MenuItem::with_id(app, "start", "Start Agent", true, None::<&str>)?;
    let stop_item = MenuItem::with_id(app, "stop", "Stop Agent", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Zakończ całkowicie", true, None::<&str>)?;

    let menu = Menu::with_items(app, &[&show_item, &start_item, &stop_item, &quit_item])?;

    let mut builder = TrayIconBuilder::new()
        .tooltip("XGPU Desktop — Native GPU Node")
        .menu(&menu)
        .show_menu_on_left_click(false);

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    let mgr_for_menu = manager.clone();
    builder
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "show" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            "start" => {
                let mgr = mgr_for_menu.clone();
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let cfg = load_config_from(&config_file_path());
                    let emit_handle = handle.clone();
                    if let Ok(status) = mgr
                        .start(&cfg, move |entry| {
                            let _ = emit_handle.emit("agent://log", entry);
                        })
                        .await
                    {
                        let _ = handle.emit("agent://status", status);
                    }
                });
            }
            "stop" => {
                let mgr = mgr_for_menu.clone();
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Ok(status) = mgr.stop().await {
                        let _ = handle.emit("agent://status", status);
                    }
                });
            }
            "quit" => {
                let mgr = mgr_for_menu.clone();
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = mgr.stop().await;
                    handle.exit(0);
                });
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
        })
        .build(app)?;

    Ok(())
}
