import React, { useEffect, useMemo, useState } from 'react';
import XgpuCube from './components/XgpuCube';
import { desktopApi, subscribeEvent } from './services/tauriBridge';

const TABS = [
  { id: 'dashboard', label: 'Dashboard & GPU' },
  { id: 'preflight', label: 'Środowisko natywne' },
  { id: 'sync', label: 'Sync z repozytorium' },
  { id: 'config', label: 'Konfiguracja' },
  { id: 'logs', label: 'Logi na żywo' },
];

export default function App() {
  const [tab, setTab] = useState('dashboard');
  const [config, setConfig] = useState(null);
  const [status, setStatus] = useState({ state: 'STOPPED', runnerMode: 'native', pid: null });
  const [preflight, setPreflight] = useState(null);
  const [gpus, setGpus] = useState([]);
  const [logs, setLogs] = useState([]);
  const [logFilter, setLogFilter] = useState('');
  const [release, setRelease] = useState(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState(null);
  const [error, setError] = useState(null);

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
      setNotice(`Znaleziono wydanie ${rel.tag} (${rel.assetName}).`);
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
      setNotice(`Zainstalowano ${res.tag} (SHA-256 zweryfikowany: ${res.sha256.slice(0, 16)}…).`);
      const pf = await desktopApi.getPreflight();
      setPreflight(pf);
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
            <p className="brand-sub">Native GPU Node</p>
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
                <h1>Synchronizacja agenta z repozytorium</h1>
                <p>
                  Pobiera natywną binarkę dla bieżącego systemu z GitHub Releases (
                  <code>{config?.releaseRepo}</code>) i weryfikuje podpis <code>SHA-256</code>.
                </p>
              </div>
            </div>

            <section className="card">
              <h2>Zarządzanie wersją xgpu-agent</h2>
              <div className="kv-row">
                <span>Repozytorium</span>
                <code>{config?.releaseRepo}</code>
              </div>
              <div className="kv-row">
                <span>Autoryzacja GitHub (dla prywatnego repo)</span>
                <code>{config?.githubToken ? 'Token PAT skonfigurowany' : 'Brak (tylko publiczne repo lub env GITHUB_TOKEN)'}</code>
              </div>
              <div className="kv-row">
                <span>Zainstalowana wersja</span>
                <code>{preflight?.agentVersion || 'niezainstalowana'}</code>
              </div>
              {release && (
                <>
                  <div className="kv-row">
                    <span>Najnowsze wydanie</span>
                    <code>{release.tag}</code>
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
                <button type="button" className="btn btn-secondary" disabled={busy} onClick={handleCheckRelease}>
                  Sprawdź nowe wydanie
                </button>
                <button type="button" className="btn" disabled={busy} onClick={handleSyncRelease}>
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
                    value={config.releaseRepo || 'TBS093A/render-app-scripts'}
                    onChange={(e) => setConfig({ ...config, releaseRepo: e.target.value })}
                    placeholder="TBS093A/render-app-scripts"
                  />
                </div>
                <div className="field">
                  <label htmlFor="githubToken">GitHub Token (PAT — dla prywatnego repozytorium)</label>
                  <input
                    id="githubToken"
                    type="password"
                    value={config.githubToken || ''}
                    onChange={(e) => setConfig({ ...config, githubToken: e.target.value })}
                    placeholder="github_pat_... (Contents: Read)"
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
