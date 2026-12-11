import React, { useEffect, useMemo, useState } from 'react';
import XgpuCube from './components/XgpuCube';
import { desktopApi, subscribeEvent } from './services/tauriBridge';

const TABS = [
  { id: 'dashboard', label: 'Dashboard & GPU' },
  { id: 'preflight', label: 'Środowisko natywne' },
  { id: 'sync', label: 'Aktualizacje & Sync' },
  { id: 'config', label: 'Konfiguracja' },
  { id: 'logs', label: 'Logi na żywo' },
];

function parseSemver(raw) {
  if (!raw) return null;
  const m = String(raw).match(/(\d+)\.(\d+)\.(\d+)/);
  if (!m) return null;
  return [Number(m[1]), Number(m[2]), Number(m[3])];
}

function isNewerSemver(current, latest) {
  const cur = parseSemver(current);
  const lat = parseSemver(latest);
  if (!cur || !lat) return false;
  for (let i = 0; i < 3; i += 1) {
    if (lat[i] !== cur[i]) return lat[i] > cur[i];
  }
  return false;
}

export default function App() {
  const [tab, setTab] = useState('dashboard');
  const [config, setConfig] = useState(null);
  const [status, setStatus] = useState({ state: 'STOPPED', runnerMode: 'native', pid: null });
  const [preflight, setPreflight] = useState(null);
  const [gpus, setGpus] = useState([]);
  const [logs, setLogs] = useState([]);
  const [logFilter, setLogFilter] = useState('');
  const [release, setRelease] = useState(null);
  const [desktopUpdate, setDesktopUpdate] = useState(null);
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState(null);
  const [error, setError] = useState(null);

  const checkAllUpdates = async ({ silent = false } = {}) => {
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
      if (agentRes.status === 'fulfilled') {
        setRelease(agentRes.value);
      } else if (!silent) {
        setError(String(agentRes.reason));
      }
      if (desktopRes.status === 'fulfilled') {
        setDesktopUpdate(desktopRes.value);
      } else if (!silent && agentRes.status === 'fulfilled') {
        setError(String(desktopRes.reason));
      }
    } finally {
      setCheckingUpdates(false);
    }
  };

  const refreshAll = async () => {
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
  };

  useEffect(() => {
    refreshAll();
    // Automatically check for both xgpu-agent and XGPU Desktop updates on every GUI launch.
    if (desktopApi.isNativeShell()) {
      checkAllUpdates({ silent: true });
    }
    let unsubLog = () => {};
    let unsubStatus = () => {};

    subscribeEvent('agent://log', (entry) => {
      setLogs((prev) => [...prev.slice(-1999), entry]);
    }).then((fn) => {
      unsubLog = fn;
    });

    subscribeEvent('agent://status', (nextStatus) => {
      setStatus(nextStatus);
    }).then((fn) => {
      unsubStatus = fn;
    });

    const gpuTimer = setInterval(async () => {
      try {
        const live = await desktopApi.getGpus();
        setGpus(live || []);
      } catch {
        // ignore transient nvidia-smi errors
      }
    }, 5000);

    return () => {
      clearInterval(gpuTimer);
      unsubLog();
      unsubStatus();
    };
  }, []);

  const filteredLogs = useMemo(() => {
    const q = logFilter.trim().toLowerCase();
    if (!q) return logs;
    return logs.filter((l) => l.line.toLowerCase().includes(q));
  }, [logs, logFilter]);

  const agentUpdateAvailable = useMemo(() => {
    if (!release) return false;
    if (!preflight?.agentBinaryInstalled) return true;
    return isNewerSemver(preflight?.agentVersion, release.tag);
  }, [preflight, release]);

  const desktopUpdateAvailable = Boolean(desktopUpdate?.updateAvailable);
  const pendingUpdatesCount = (desktopUpdateAvailable ? 1 : 0) + (agentUpdateAvailable ? 1 : 0);

  const handleStart = async () => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const st = await desktopApi.startAgent();
      setStatus(st);
      setNotice('Agent uruchomiony w tle.');
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleStop = async () => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const st = await desktopApi.stopAgent();
      setStatus(st);
      setNotice('Agent zatrzymany.');
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSaveConfig = async (e) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const saved = await desktopApi.saveConfig(config);
      setConfig(saved);
      setNotice('Konfiguracja zapisana.');
      const pf = await desktopApi.getPreflight();
      setPreflight(pf);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleCheckRelease = async () => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const rel = await desktopApi.checkAgentRelease();
      setRelease(rel);
      setNotice(`Znaleziono wydanie agenta ${rel.tag} (${rel.assetName}).`);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSyncRelease = async () => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const res = await desktopApi.syncAgentRelease();
      setNotice(`Zainstalowano xgpu-agent ${res.tag} (SHA-256 zweryfikowany: ${res.sha256.slice(0, 16)}…).`);
      const pf = await desktopApi.getPreflight();
      setPreflight(pf);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleCheckDesktopUpdate = async () => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const info = await desktopApi.checkDesktopUpdate();
      setDesktopUpdate(info);
      setNotice(
        info.updateAvailable
          ? `Dostępna nowa wersja XGPU Desktop: ${info.latestTag} (obecna: v${info.currentVersion}).`
          : `XGPU Desktop v${info.currentVersion} jest aktualny (najnowsza: ${info.latestTag}).`
      );
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleInstallDesktopUpdate = async () => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const res = await desktopApi.installDesktopUpdate();
      setNotice(res.message);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const statusClass = (status?.state || 'STOPPED').toLowerCase();

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="brand">
          <XgpuCube />
          <div>
            <p className="brand-title">XGPU Desktop</p>
            <p className="brand-sub">
              {desktopUpdate?.currentVersion ? `v${desktopUpdate.currentVersion} · Native GPU Node` : 'Native GPU Node'}
            </p>
          </div>
        </div>

        <nav className="nav-list">
          {TABS.map((item) => (
            <button
              key={item.id}
              type="button"
              className={`nav-item ${tab === item.id ? 'active' : ''}`}
              onClick={() => setTab(item.id)}
            >
              <span>{item.label}</span>
              {item.id === 'logs' && logs.length > 0 && <small>{logs.length}</small>}
              {item.id === 'sync' && pendingUpdatesCount > 0 && (
                <small className="update-badge">{pendingUpdatesCount}</small>
              )}
            </button>
          ))}
        </nav>

        <div className="sidebar-footer">
          <div className={`status-pill ${statusClass}`}>
            <span className="dot" />
            <span>{status.state}</span>
          </div>
          <span>Tryb: {(config?.runnerMode || 'native').toUpperCase()}</span>
          <span>
            OS: {preflight?.os || '…'} / {preflight?.arch || '…'}
          </span>
        </div>
      </aside>

      <main className="main-content">
        {pendingUpdatesCount > 0 && (
          <div className="alert alert-update">
            <div className="update-banner-text">
              <strong>Dostępne aktualizacje:</strong>{' '}
              {desktopUpdateAvailable && `XGPU Desktop ${desktopUpdate.latestTag}`}
              {desktopUpdateAvailable && agentUpdateAvailable && ' · '}
              {agentUpdateAvailable &&
                (preflight?.agentBinaryInstalled
                  ? `xgpu-agent ${release.tag}`
                  : `xgpu-agent ${release.tag} (do zainstalowania)`)}
            </div>
            <div className="btn-row">
              {desktopUpdateAvailable && (
                <button
                  type="button"
                  className="btn"
                  disabled={busy}
                  onClick={handleInstallDesktopUpdate}
                >
                  Aktualizuj Desktop ({desktopUpdate.latestTag})
                </button>
              )}
              {agentUpdateAvailable && (
                <button
                  type="button"
                  className="btn btn-secondary"
                  disabled={busy}
                  onClick={handleSyncRelease}
                >
                  {preflight?.agentBinaryInstalled ? `Aktualizuj agenta (${release.tag})` : `Zainstaluj agenta (${release.tag})`}
                </button>
              )}
            </div>
          </div>
        )}
        {error && <div className="alert alert-error">{error}</div>}
        {notice && <div className="alert alert-ok">{notice}</div>}

        {tab === 'dashboard' && (
          <>
            <div className="page-header">
              <div>
                <h1>Węzeł XGPU w tle</h1>
                <p>
                  Działa natywnie bez Dockera na Windows i Linux (tryb kontenerowy pozostaje dostępny dla VPS/K8s).
                </p>
              </div>
              <div className="btn-row">
                <button
                  type="button"
                  className="btn"
                  disabled={busy || status.state === 'RUNNING'}
                  onClick={handleStart}
                >
                  Start Agent
                </button>
                <button
                  type="button"
                  className="btn btn-danger"
                  disabled={busy || status.state === 'STOPPED'}
                  onClick={handleStop}
                >
                  Stop Agent
                </button>
                <button type="button" className="btn btn-secondary" disabled={busy} onClick={refreshAll}>
                  Odśwież
                </button>
              </div>
            </div>

            <div className="card-grid">
              <section className="card">
                <h2>Status procesu</h2>
                <div className="kv-row">
                  <span>Stan</span>
                  <strong>{status.state}</strong>
                </div>
                <div className="kv-row">
                  <span>Tryb wykonawczy</span>
                  <code>{config?.runnerMode || 'native'}</code>
                </div>
                <div className="kv-row">
                  <span>PID</span>
                  <code>{status.pid ?? '—'}</code>
                </div>
                <div className="kv-row">
                  <span>Backend API</span>
                  <code>{preflight?.backendReachable ? 'ONLINE' : 'OFFLINE'}</code>
                </div>
              </section>

              <section className="card">
                <h2>Binarka xgpu-agent</h2>
                <div className="kv-row">
                  <span>Zainstalowana</span>
                  <strong>{preflight?.agentBinaryInstalled ? 'TAK' : 'NIE'}</strong>
                </div>
                <div className="kv-row">
                  <span>Wersja</span>
                  <code>{preflight?.agentVersion || 'brak'}</code>
                </div>
                <div className="kv-row">
                  <span>Ścieżka</span>
                  <code>{preflight?.agentBinaryPath || '—'}</code>
                </div>
              </section>
            </div>

            <section className="card">
              <h2>Wykryte karty GPU ({gpus.length})</h2>
              {gpus.length === 0 ? (
                <p style={{ color: '#a6a6a6', margin: 0 }}>
                  Nie wykryto lokalnego GPU przez <code>nvidia-smi</code> — agent może nadal pracować w trybie CPU.
                </p>
              ) : (
                <div className="card-grid">
                  {gpus.map((g) => {
                    const pct = g.memoryTotalMb > 0 ? Math.round((g.memoryUsedMb / g.memoryTotalMb) * 100) : 0;
                    return (
                      <div key={g.uuid || g.index} className="card" style={{ borderTopColor: '#009c2b' }}>
                        <h3>
                          GPU #{g.index}: {g.name}
                        </h3>
                        <div className="kv-row">
                          <span>UUID</span>
                          <code>{g.uuid}</code>
                        </div>
                        <div className="kv-row">
                          <span>VRAM</span>
                          <span>
                            {g.memoryUsedMb} / {g.memoryTotalMb} MiB ({pct}%)
                          </span>
                        </div>
                        <div className="meter">
                          <div className="meter-fill" style={{ width: `${pct}%` }} />
                        </div>
                        <div className="kv-row">
                          <span>Utylizacja / Temp</span>
                          <span>
                            {g.utilizationPct}% / {g.temperatureC != null ? `${g.temperatureC}°C` : 'N/A'}
                          </span>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </section>
          </>
        )}

        {tab === 'preflight' && (
          <>
            <div className="page-header">
              <div>
                <h1>Środowisko natywne (Preflight)</h1>
                <p>Lokalne narzędzia wykryte na hoście — Docker jest w pełni opcjonalny.</p>
              </div>
              <button type="button" className="btn btn-secondary" onClick={refreshAll}>
                Skanuj ponownie
              </button>
            </div>

            <div className="card-grid">
              {(preflight?.tools || []).map((t) => (
                <section key={t.name} className="card">
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                    <h3>{t.name}</h3>
                    <span className={`status-pill ${t.found ? 'running' : t.optional ? 'stopped' : 'error'}`}>
                      <span className="dot" />
                      {t.found ? 'OK' : t.optional ? 'Opcjonalne' : 'Brak'}
                    </span>
                  </div>
                  <div className="kv-row">
                    <span>Ścieżka</span>
                    <code>{t.path || 'nie znaleziono w PATH'}</code>
                  </div>
                  <div className="kv-row">
                    <span>Wersja</span>
                    <code>{t.version || '—'}</code>
                  </div>
                </section>
              ))}
            </div>

            <section className="card">
              <h2>Rekomendowane capabilities z tego hosta</h2>
              <code>{(preflight?.recommendedCapabilities || []).join(', ') || 'brak wykrytych narzędzi'}</code>
              <div className="kv-row">
                <span>Połączenie z Backendem</span>
                <code>{preflight?.backendDetail || '—'}</code>
              </div>
            </section>
          </>
        )}

        {tab === 'sync' && (
          <>
            <div className="page-header">
              <div>
                <h1>Aktualizacje &amp; Sync z GitHub Releases</h1>
                <p>
                  Przy każdym uruchomieniu GUI sprawdzane są aktualizacje zarówno dla{' '}
                  <code>XGPU Desktop</code>, jak i natywnej binarki <code>xgpu-agent</code> (obowiązkowa weryfikacja{' '}
                  <code>SHA-256</code>).
                </p>
              </div>
              <button
                type="button"
                className="btn btn-secondary"
                disabled={busy || checkingUpdates}
                onClick={() => checkAllUpdates({ silent: false })}
              >
                {checkingUpdates ? 'Sprawdzanie…' : 'Sprawdź wszystko'}
              </button>
            </div>

            <section className="card">
              <h2>XGPU Desktop (aplikacja GUI)</h2>
              <div className="kv-row">
                <span>Repozytorium</span>
                <code>TBS093A/xgpu-desktop</code>
              </div>
              <div className="kv-row">
                <span>Zainstalowana wersja</span>
                <code>{desktopUpdate?.currentVersion ? `v${desktopUpdate.currentVersion}` : '—'}</code>
              </div>
              {desktopUpdate && (
                <>
                  <div className="kv-row">
                    <span>Najnowsze wydanie</span>
                    <code>
                      {desktopUpdate.latestTag}
                      {desktopUpdate.updateAvailable ? ' (dostępna aktualizacja)' : ' (aktualna)'}
                    </code>
                  </div>
                  <div className="kv-row">
                    <span>Instalator</span>
                    <code>{desktopUpdate.assetName}</code>
                  </div>
                  <div className="kv-row">
                    <span>Plik SHA-256</span>
                    <code>{desktopUpdate.sha256Url ? 'Dostępny (wymagany)' : 'BRAK — blokada instalacji'}</code>
                  </div>
                </>
              )}
              <div className="btn-row" style={{ marginTop: 8 }}>
                <button
                  type="button"
                  className="btn btn-secondary"
                  disabled={busy || checkingUpdates}
                  onClick={handleCheckDesktopUpdate}
                >
                  Sprawdź aktualizację Desktop
                </button>
                <button
                  type="button"
                  className="btn"
                  disabled={busy || checkingUpdates}
                  onClick={handleInstallDesktopUpdate}
                >
                  Pobierz, zweryfikuj SHA-256 i aktualizuj Desktop
                </button>
              </div>
            </section>

            <section className="card">
              <h2>xgpu-agent (binarka workera)</h2>
              <div className="kv-row">
                <span>Repozytorium</span>
                <code>{config?.releaseRepo || 'TBS093A/xgpu-agent'}</code>
              </div>
              <div className="kv-row">
                <span>Zainstalowana wersja</span>
                <code>{preflight?.agentVersion || 'niezainstalowana'}</code>
              </div>
              {release && (
                <>
                  <div className="kv-row">
                    <span>Najnowsze wydanie</span>
                    <code>
                      {release.tag}
                      {agentUpdateAvailable ? ' (dostępna aktualizacja)' : ' (aktualna)'}
                    </code>
                  </div>
                  <div className="kv-row">
                    <span>Artefakt</span>
                    <code>{release.assetName}</code>
                  </div>
                  <div className="kv-row">
                    <span>Plik SHA-256</span>
                    <code>{release.sha256Url ? 'Dostępny (wymagany)' : 'BRAK — blokada instalacji'}</code>
                  </div>
                </>
              )}
              <div className="btn-row" style={{ marginTop: 8 }}>
                <button
                  type="button"
                  className="btn btn-secondary"
                  disabled={busy || checkingUpdates}
                  onClick={handleCheckRelease}
                >
                  Sprawdź nowe wydanie agenta
                </button>
                <button
                  type="button"
                  className="btn"
                  disabled={busy || checkingUpdates}
                  onClick={handleSyncRelease}
                >
                  Pobierz i zweryfikuj SHA-256
                </button>
              </div>
            </section>
          </>
        )}

        {tab === 'config' && config && (
          <form onSubmit={handleSaveConfig} style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
            <div className="page-header">
              <div>
                <h1>Konfiguracja węzła</h1>
                <p>Zapisywana lokalnie (0600 na Unix); zmienne XGPU_* przekazywane bezpośrednio do agenta.</p>
              </div>
              <button type="submit" className="btn" disabled={busy}>
                Zapisz konfigurację
              </button>
            </div>

            <section className="card">
              <h2>Połączenie i tryb uruchomienia</h2>
              <div className="form-grid">
                <div className="field">
                  <label htmlFor="backendUrl">Backend URL</label>
                  <input
                    id="backendUrl"
                    value={config.backendUrl}
                    onChange={(e) => setConfig({ ...config, backendUrl: e.target.value })}
                    placeholder="http://localhost:8080/api"
                  />
                </div>
                <div className="field">
                  <label htmlFor="serverToken">Server Token (z panelu Serwery w XGPU)</label>
                  <input
                    id="serverToken"
                    type="password"
                    value={config.serverToken}
                    onChange={(e) => setConfig({ ...config, serverToken: e.target.value })}
                    placeholder="xgpu_srv_..."
                  />
                </div>
                <div className="field">
                  <label htmlFor="releaseRepo">Repozytorium wydań agenta (owner/repo)</label>
                  <input
                    id="releaseRepo"
                    value={config.releaseRepo || 'TBS093A/xgpu-agent'}
                    onChange={(e) => setConfig({ ...config, releaseRepo: e.target.value })}
                    placeholder="TBS093A/xgpu-agent"
                  />
                </div>
                <div className="field">
                  <label htmlFor="runnerMode">Tryb wykonawczy (XGPU_RUNNER)</label>
                  <select
                    id="runnerMode"
                    value={config.runnerMode}
                    onChange={(e) => setConfig({ ...config, runnerMode: e.target.value })}
                  >
                    <option value="native">Native (bez Dockera — Windows & Linux)</option>
                    <option value="auto">Auto (Docker jeśli dostępny, inaczej Native)</option>
                    <option value="docker">Docker (kontenery — VPS / K8s)</option>
                  </select>
                </div>
                <div className="field">
                  <label htmlFor="capabilities">Capabilities (po przecinku)</label>
                  <input
                    id="capabilities"
                    value={(config.capabilities || []).join(',')}
                    onChange={(e) =>
                      setConfig({
                        ...config,
                        capabilities: e.target.value
                          .split(',')
                          .map((s) => s.trim())
                          .filter(Boolean),
                      })
                    }
                  />
                </div>
                <div className="field">
                  <label htmlFor="site">Site / Lokalizacja</label>
                  <input
                    id="site"
                    value={config.site}
                    onChange={(e) => setConfig({ ...config, site: e.target.value })}
                  />
                </div>
                <div className="field">
                  <label htmlFor="workDir">Katalog roboczy (XGPU_WORK_DIR)</label>
                  <input
                    id="workDir"
                    value={config.workDir}
                    onChange={(e) => setConfig({ ...config, workDir: e.target.value })}
                  />
                </div>
              </div>
            </section>

            <section className="card">
              <h2>Własne ścieżki narzędzi natywnych (opcjonalne)</h2>
              <div className="form-grid">
                {['blender', 'python', 'ffmpeg'].map((tool) => (
                  <div key={tool} className="field">
                    <label htmlFor={`tool-${tool}`}>Ścieżka do {tool}</label>
                    <input
                      id={`tool-${tool}`}
                      value={config.nativeTools?.[tool] || ''}
                      placeholder={`auto z PATH (np. C:\\Program Files\\...\\${tool}.exe)`}
                      onChange={(e) =>
                        setConfig({
                          ...config,
                          nativeTools: { ...(config.nativeTools || {}), [tool]: e.target.value },
                        })
                      }
                    />
                  </div>
                ))}
              </div>
            </section>

            <section className="card">
              <h2>Zachowanie aplikacji w tle</h2>
              <label className="checkbox-row">
                <input
                  type="checkbox"
                  checked={Boolean(config.minimizeToTray)}
                  onChange={(e) => setConfig({ ...config, minimizeToTray: e.target.checked })}
                />
                Minimalizuj do zasobnika systemowego (System Tray) przy kliknięciu Zamknij
              </label>
              <label className="checkbox-row">
                <input
                  type="checkbox"
                  checked={Boolean(config.autoStartAgent)}
                  onChange={(e) => setConfig({ ...config, autoStartAgent: e.target.checked })}
                />
                Automatycznie uruchamiaj agenta po starcie XGPU Desktop
              </label>
            </section>
          </form>
        )}

        {tab === 'logs' && (
          <>
            <div className="page-header">
              <div>
                <h1>Logi agenta na żywo</h1>
                <p>Strumień stdout/stderr procesu xgpu-agent (bufor pierścieniowy 2000 linii).</p>
              </div>
              <div className="btn-row">
                <input
                  style={{
                    background: '#222',
                    color: '#fff',
                    border: '1px solid rgba(0, 90, 25, 0.85)',
                    borderRadius: 4,
                    padding: '6px 10px',
                  }}
                  placeholder="Filtruj logi…"
                  value={logFilter}
                  onChange={(e) => setLogFilter(e.target.value)}
                />
                <button
                  type="button"
                  className="btn btn-secondary"
                  onClick={async () => {
                    await desktopApi.clearAgentLogs();
                    setLogs([]);
                  }}
                >
                  Wyczyść
                </button>
              </div>
            </div>

            <div className="log-terminal">
              {filteredLogs.length === 0 ? (
                <span style={{ color: '#6b7680' }}>Brak logów. Uruchom agenta w zakładce Dashboard.</span>
              ) : (
                filteredLogs.map((l, idx) => (
                  <div key={`${l.timestamp}-${idx}`} className="log-line">
                    <span className="log-ts">{l.timestamp.slice(11, 19)}</span>
                    <span className={`log-${l.stream}`}>{l.line}</span>
                  </div>
                ))
              )}
            </div>
          </>
        )}
      </main>
    </div>
  );
}
