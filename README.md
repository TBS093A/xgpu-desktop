# XGPU Desktop (Tauri v2 — Windows & Linux)

Cross-platform desktop & System Tray application for running `xgpu-agent` **natively without Docker** on Windows and Linux (while retaining optional Docker mode for VPS/K8s clusters).

## Architecture
- **Frontend (`src/`)**: React 18 + Vite + SCSS styled 1:1 after `TBS093A/xgpu-frontend` (`#242b2f`, `#005a19`, rotating 3D XGPU cube).
- **Backend (`src-tauri/src/`)**: Clean Architecture Rust core:
  - `domain.rs` — `RunnerMode` (`native` / `auto` / `docker`), `AgentConfig`, `GpuSample`, `PreflightReport`, `DesktopUpdateInfo`.
  - `preflight.rs` — detects NVIDIA GPUs (`nvidia-smi`), local `blender`, `ffmpeg`, optional `python` and `docker`, and XGPU API `/health/ready`. AI capabilities are always recommended: the agent installs the Python version each AI job asks for (uv venvs under the work folder), so no host Python is needed.
  - `release_sync.rs` — downloads `xgpu-agent-windows-amd64.exe` / `xgpu-agent-linux-*` from `TBS093A/xgpu-agent` and self-updates `XGPU Desktop` from `TBS093A/xgpu-desktop` GitHub Releases with mandatory **SHA-256 verification** and automatic update check on every GUI startup.
  - `process_manager.rs` — supervises the background `xgpu-agent` process (`CREATE_NO_WINDOW` on Windows, bounded 2000-line log ring-buffer, live IPC streaming).
  - `tray.rs` — native Windows & Linux System Tray (minimizes to background instead of killing running GPU jobs).

## Local Development
```bash
npm install
npm run tauri dev
```
