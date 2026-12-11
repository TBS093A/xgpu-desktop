// All state of the tray app and its actions in one place; the tabs only render it.
import { useCallback, useEffect, useMemo, useState } from 'react';
import { desktopApi, subscribeEvent } from '../services/tauriBridge';
import { isNewerSemver } from '../utils/semver';

const LOG_BUFFER = 2000;
const LIVE_POLL_MS = 3000;

export function useDesktop() {
  const [config, setConfig] = useState(null);
  const [status, setStatus] = useState({ state: 'STOPPED', runnerMode: 'native', pid: null });
  const [preflight, setPreflight] = useState(null);
  const [gpus, setGpus] = useState([]);
  const [nodeLiveStatus, setNodeLiveStatus] = useState(null);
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
      const [cfg, st, pf, existingLogs, live] = await Promise.all([
        desktopApi.getConfig(),
        desktopApi.getAgentStatus(),
        desktopApi.getPreflight(),
        desktopApi.getAgentLogs(),
        desktopApi.getNodeLiveStatus().catch(() => null),
      ]);
      setConfig(cfg);
      setStatus(st);
      setPreflight(pf);
      setGpus(pf.gpus || []);
      setLogs(existingLogs || []);
      setNodeLiveStatus(live || null);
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
    subscribeEvent('agent://log', (entry) => setLogs((prev) => [...prev.slice(-(LOG_BUFFER - 1)), entry])).then((fn) => {
      unsubLog = fn;
    });
    subscribeEvent('agent://status', setStatus).then((fn) => {
      unsubStatus = fn;
    });
    const liveTimer = setInterval(async () => {
      const [gpuRes, liveRes] = await Promise.allSettled([
        desktopApi.getGpus(),
        desktopApi.getNodeLiveStatus(),
      ]);
      if (gpuRes.status === 'fulfilled') {
        setGpus(gpuRes.value || []);
      }
      if (liveRes.status === 'fulfilled') {
        setNodeLiveStatus(liveRes.value || null);
      }
    }, LIVE_POLL_MS);

    return () => {
      clearInterval(liveTimer);
      unsubLog();
      unsubStatus();
    };
  }, [refreshAll, checkAllUpdates]);

  const agentUpdateAvailable = useMemo(() => {
    if (!release) return false;
    if (!preflight?.agentBinaryInstalled) return true;
    return isNewerSemver(preflight?.agentVersion, release.tag);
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
      setNodeLiveStatus(await desktopApi.getNodeLiveStatus().catch(() => null));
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
    nodeLiveStatus,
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
