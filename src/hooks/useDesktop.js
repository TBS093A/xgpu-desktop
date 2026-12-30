// All state of the tray app and its actions in one place; the tabs only render it.
import { useCallback, useEffect, useMemo, useState } from 'react';
import { desktopApi, subscribeEvent } from '../services/tauriBridge';
import { isNewerSemver } from '../utils/semver';

const LOG_BUFFER = 2000;
const GPU_POLL_MS = 5000;

export function useDesktop() {
  const [config, setConfig] = useState(null);
  const [status, setStatus] = useState({ state: 'STOPPED', runnerMode: 'native', pid: null });
  const [preflight, setPreflight] = useState(null);
  const [gpus, setGpus] = useState([]);
  const [logs, setLogs] = useState([]);
  const [release, setRelease] = useState(null);
  const [desktopUpdate, setDesktopUpdate] = useState(null);
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState(null);
  const [error, setError] = useState(null);

  /**
   * One user action: busy while it runs, messages cleared before it, its error shown after it.
   * `action` returns the success notice (or nothing).
   */
  const run = useCallback(
    (action) =>
      async (...args) => {
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
          const message = await action(...args);
          if (message) setNotice(message);
        } catch (err) {
          setError(String(err));
        } finally {
          setBusy(false);
        }
      },
    [],
  );

  const reloadPreflight = async () => setPreflight(await desktopApi.getPreflight());

  const refreshAll = useCallback(async () => {
    try {
      const [cfg, st, pf, existingLogs] = await Promise.all([
        desktopApi.getConfig(),
        desktopApi.getAgentStatus(),
        desktopApi.getPreflight(),
        desktopApi.getAgentLogs(),
      ]);
      setConfig(cfg);
      setStatus(st);
      setPreflight(pf);
      setGpus(pf.gpus || []);
      setLogs(existingLogs || []);
    } catch (err) {
      setError(String(err));
    }
  }, []);

  const checkAllUpdates = useCallback(async ({ silent = false } = {}) => {
    setCheckingUpdates(true);
    if (!silent) {
      setError(null);
      setNotice(null);
    }
    try {
      const [agentRes, desktopRes] = await Promise.allSettled([
        desktopApi.checkAgentRelease(),
        desktopApi.checkDesktopUpdate(),
      ]);
      if (agentRes.status === 'fulfilled') setRelease(agentRes.value);
      else if (!silent) setError(String(agentRes.reason));
      if (desktopRes.status === 'fulfilled') setDesktopUpdate(desktopRes.value);
      else if (!silent && agentRes.status === 'fulfilled') setError(String(desktopRes.reason));
    } finally {
      setCheckingUpdates(false);
    }
  }, []);

  useEffect(() => {
    refreshAll();
    // Both xgpu-agent and XGPU Desktop updates are checked on every GUI launch.
    if (desktopApi.isNativeShell()) checkAllUpdates({ silent: true });

    let unsubLog = () => {};
    let unsubStatus = () => {};
    let unsubUpgraded = () => {};
    subscribeEvent('agent://log', (entry) => setLogs((prev) => [...prev.slice(-(LOG_BUFFER - 1)), entry])).then((fn) => {
      unsubLog = fn;
    });
    subscribeEvent('agent://status', setStatus).then((fn) => {
      unsubStatus = fn;
    });
    subscribeEvent('agent://upgraded', () => {
      reloadPreflight();
      if (desktopApi.isNativeShell()) checkAllUpdates({ silent: true });
    }).then((fn) => {
      unsubUpgraded = fn;
    });
    const gpuTimer = setInterval(async () => {
      try {
        setGpus((await desktopApi.getGpus()) || []);
      } catch {
        // transient nvidia-smi errors
      }
    }, GPU_POLL_MS);

    return () => {
      clearInterval(gpuTimer);
      unsubLog();
      unsubStatus();
      unsubUpgraded();
    };
  }, [refreshAll, checkAllUpdates]);

  const agentUpdateAvailable = useMemo(() => {
    if (!release) return false;
    if (!preflight?.agentBinaryInstalled) return true;
    // Prefer semver printed directly by `xgpu-agent --version` (e.g. "xgpu-agent v0.20.0");
    // fall back to the sibling `.release` marker for legacy commit-SHA binaries.
    const binarySemver = (preflight.agentVersion || '').match(/v?\d+\.\d+\.\d+/);
    const currentTag = binarySemver ? binarySemver[0] : preflight.agentRelease;
    if (!currentTag) return true;
    return isNewerSemver(currentTag, release.tag);
  }, [preflight, release]);
  const desktopUpdateAvailable = Boolean(desktopUpdate?.updateAvailable);

  const actions = {
    refreshAll,
    checkAllUpdates,
    start: run(async () => {
      setStatus(await desktopApi.startAgent());
      return 'Agent uruchomiony w tle.';
    }),
    stop: run(async () => {
      setStatus(await desktopApi.stopAgent());
      return 'Agent zatrzymany.';
    }),
    saveConfig: run(async () => {
      setConfig(await desktopApi.saveConfig(config));
      await reloadPreflight();
      return 'Konfiguracja zapisana.';
    }),
    checkRelease: run(async () => {
      const rel = await desktopApi.checkAgentRelease();
      setRelease(rel);
      return `Znaleziono wydanie agenta ${rel.tag} (${rel.assetName}).`;
    }),
    syncRelease: run(async () => {
      const res = await desktopApi.syncAgentRelease();
      await reloadPreflight();
      return `Zainstalowano xgpu-agent ${res.tag} (SHA-256 zweryfikowany: ${res.sha256.slice(0, 16)}…).`;
    }),
    bootstrapDeps: run(async () => {
      const msg = await desktopApi.bootstrapAgentDeps();
      await reloadPreflight();
      return msg;
    }),
    applyRecommendedCapabilities: run(async () => {
      const recommended = preflight?.recommendedCapabilities || [];
      if (!config || recommended.length === 0) return null;
      const saved = await desktopApi.saveConfig({ ...config, capabilities: recommended });
      setConfig(saved);
      await reloadPreflight();
      return `Zapisano rekomendowane capabilities (${recommended.length}).`;
    }),
    checkDesktopUpdate: run(async () => {
      const info = await desktopApi.checkDesktopUpdate();
      setDesktopUpdate(info);
      return info.updateAvailable
        ? `Dostępna nowa wersja XGPU Desktop: ${info.latestTag} (obecna: v${info.currentVersion}).`
        : `XGPU Desktop v${info.currentVersion} jest aktualny (najnowsza: ${info.latestTag}).`;
    }),
    installDesktopUpdate: run(async () => (await desktopApi.installDesktopUpdate()).message),
    clearLogs: async () => {
      await desktopApi.clearAgentLogs();
      setLogs([]);
    },
    dismiss: () => {
      setError(null);
      setNotice(null);
    },
  };

  return {
    config,
    setConfig,
    status,
    preflight,
    gpus,
    logs,
    release,
    desktopUpdate,
    checkingUpdates,
    busy,
    notice,
    error,
    agentUpdateAvailable,
    desktopUpdateAvailable,
    pendingUpdatesCount: Number(desktopUpdateAvailable) + Number(agentUpdateAvailable),
    actions,
  };
}

export default useDesktop;
