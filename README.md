# XGPU Desktop (Tauri v2 — Windows & Linux)

Cross-platform desktop & System Tray application for running `xgpu-agent` **natively without Docker** on Windows and Linux (while retaining optional Docker mode for VPS/K8s clusters).

## Architecture
- **Frontend (`src/`)**: React 18 + Vite + SCSS styled 1:1 after `TBS093A/render-app-frontend` (`#242b2f`, `#005a19`, rotating 3D XGPU cube).
- **Backend (`src-tauri/src/`)**: Clean Architecture Rust core:
  - `domain.rs` — `RunnerMode` (`native` / `auto` / `docker`), `AgentConfig`, `GpuSample`, `PreflightReport`.
  - `preflight.rs` — detects NVIDIA GPUs (`nvidia-smi`), local `blender`, `ffmpeg`, `python`, optional `docker`, and XGPU API `/health/ready`.
  - `release_sync.rs` — downloads `xgpu-agent-windows-amd64.exe` / `xgpu-agent-linux-*` from `TBS093A/render-app-scripts` GitHub Releases with mandatory **SHA-256 verification** before atomic installation.
  - `process_manager.rs` — supervises the background `xgpu-agent` process (`CREATE_NO_WINDOW` on Windows, bounded 2000-line log ring-buffer, live IPC streaming).
  - `tray.rs` — native Windows & Linux System Tray (minimizes to background instead of killing running GPU jobs).

## Local Development
```bash
npm install
npm run tauri dev
```
