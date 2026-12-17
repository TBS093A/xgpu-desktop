/**
 * Clean Tauri v2 IPC bridge with graceful browser-preview fallback so UI builds and previews
 * cleanly both inside Tauri WebView2/WebKitGTK and in standard Vite dev server.
 */

const isTauri = () => typeof window !== 'undefined' && Boolean(window.__TAURI_INTERNALS__);

async function callCommand(name, args = {}) {
  if (isTauri()) {
    const { invoke } = await import('@tauri-apps/api/core');
    return invoke(name, args);
  }
  return previewFallback(name, args);
}

export async function subscribeEvent(eventName, handler) {
  if (!isTauri()) {
    return () => {};
  }
  const { listen } = await import('@tauri-apps/api/event');
  return listen(eventName, (ev) => handler(ev.payload));
}

export const desktopApi = {
  isNativeShell: isTauri,
  getConfig: () => callCommand('get_config'),
  saveConfig: (config) => callCommand('save_config', { config }),
  getPreflight: () => callCommand('get_preflight'),
  getGpus: () => callCommand('get_gpus'),
  getAgentStatus: () => callCommand('get_agent_status'),
  getAgentLogs: () => callCommand('get_agent_logs'),
  clearAgentLogs: () => callCommand('clear_agent_logs'),
  startAgent: () => callCommand('start_agent'),
  stopAgent: () => callCommand('stop_agent'),
  getNodeWork: () => callCommand('get_node_work'),
  getNodeAttempt: (attemptId) => callCommand('get_node_attempt', { attemptId }),
  checkAgentRelease: () => callCommand('check_agent_release'),
  syncAgentRelease: () => callCommand('sync_agent_release'),
  bootstrapAgentDeps: () => callCommand('bootstrap_agent_deps'),
  checkDesktopUpdate: () => callCommand('check_desktop_update'),
  installDesktopUpdate: () => callCommand('install_desktop_update'),
};

// Lightweight browser preview fallback when running `npm run dev` outside Tauri shell.
let previewConfig = {
  backendUrl: 'http://localhost:8080/api',
  serverToken: '',
  runnerMode: 'native',
  capabilities: [
    'blender-render',
    'blender-synthetic',
    'video-encode',
    'gltf-preview',
    'batch-inference',
    'inference-server',
    'image-generation',
    'lora-finetune',
    'pytorch-ddp',
    'diloco',
  ],
  site: 'local-desktop',
  address: '',
  workDir: '~/xgpu-desktop/work',
  gpus: 'auto',
  releaseRepo: 'TBS093A/xgpu-agent',
  includePrerelease: false,
  minimizeToTray: true,
  autoStartAgent: false,
  nativeTools: {},
};

function previewFallback(name, args) {
  switch (name) {
    case 'get_config':
      return Promise.resolve({ ...previewConfig });
    case 'save_config':
      previewConfig = { ...args.config };
      return Promise.resolve({ ...previewConfig });
    case 'get_preflight':
      return Promise.resolve({
        os: 'preview',
        arch: 'x86_64',
        gpus: [],
        tools: [
          { name: 'blender', found: true, path: 'blender', version: 'Blender 4.2 (preview)', optional: false },
          { name: 'python', found: true, path: 'python', version: 'Python 3.12 (preview)', optional: false },
          { name: 'ffmpeg', found: true, path: 'ffmpeg', version: 'ffmpeg 6.1 (preview)', optional: true },
          { name: 'docker', found: false, path: null, version: null, optional: true },
        ],
        recommendedCapabilities: [
          'blender-render',
          'blender-synthetic',
          'video-encode',
          'batch-inference',
          'inference-server',
          'image-generation',
          'lora-finetune',
          'pytorch-ddp',
          'diloco',
        ],
        backendReachable: false,
        backendDetail: 'Browser preview mode (run inside Tauri desktop shell)',
        agentBinaryInstalled: false,
        agentBinaryPath: 'xgpu-agent',
        agentVersion: null,
        agentRelease: null,
      });
    case 'get_gpus':
      return Promise.resolve([]);
    case 'get_agent_status':
      return Promise.resolve({
        state: 'STOPPED',
        pid: null,
        runnerMode: previewConfig.runnerMode,
        startedAt: null,
        lastError: null,
        agentBinaryPath: 'xgpu-agent',
      });
    case 'get_agent_logs':
      return Promise.resolve([]);
    case 'clear_agent_logs':
      return Promise.resolve();
    case 'get_node_work':
      // the backend's GET /agent/v1/work body, passed through as-is (snake_case)
      return Promise.resolve({ server_id: null, tasks_limit: 1, active: [], queue: [] });
    case 'get_node_attempt':
      return Promise.reject(new Error('Szczegóły próby są dostępne tylko w aplikacji desktopowej.'));
    default:
      return Promise.reject(new Error('Uruchom w powłoce Tauri Desktop, aby wykonać operację systemową.'));
  }
}
