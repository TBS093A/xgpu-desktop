import React from 'react';
import Icon from '../components/icons';
import { AgentStateBadge, Badge, Card, Kv, Meter, PageHeader } from '../components/ui';

function GpuCard({ gpu }) {
  const pct = gpu.memoryTotalMb > 0 ? Math.round((gpu.memoryUsedMb / gpu.memoryTotalMb) * 100) : 0;
  return (
    <Card accent title={`GPU #${gpu.index}: ${gpu.name}`}>
      <div>
        <Kv label="UUID" code>
          {gpu.uuid}
        </Kv>
        <Kv label="VRAM">
          {gpu.memoryUsedMb} / {gpu.memoryTotalMb} MiB ({pct}%)
        </Kv>
      </div>
      <Meter pct={pct} />
      <Kv label="Utylizacja / Temp">
        {gpu.utilizationPct}% / {gpu.temperatureC != null ? `${gpu.temperatureC}°C` : 'N/A'}
      </Kv>
    </Card>
  );
}

export default function DashboardTab({ desktop }) {
  const { status, config, preflight, gpus, busy, actions } = desktop;
  const backendOnline = Boolean(preflight?.backendReachable);

  return (
    <>
      <PageHeader
        eyebrow="Dashboard"
        title="Węzeł XGPU w tle"
        lead="Działa natywnie bez Dockera na Windows i Linux (tryb kontenerowy pozostaje dostępny dla VPS/K8s)."
      >
        <button type="button" className="xg-btn" disabled={busy || status.state === 'RUNNING'} onClick={actions.start}>
          Start Agent
        </button>
        <button
          type="button"
          className="xg-btn xg-btn--danger"
          disabled={busy || status.state === 'STOPPED'}
          onClick={actions.stop}
        >
          Stop Agent
        </button>
        <button type="button" className="xg-btn xg-btn--secondary" disabled={busy} onClick={actions.refreshAll}>
          Odśwież
        </button>
      </PageHeader>

      <div className="xg-grid">
        <Card title="Status procesu">
          <div>
            <Kv label="Stan">
              <AgentStateBadge state={status.state} />
            </Kv>
            <Kv label="Tryb wykonawczy" code>
              {config?.runnerMode || 'native'}
            </Kv>
            <Kv label="PID" code>
              {status.pid ?? '—'}
            </Kv>
            <Kv label="Backend API">
              <Badge tone={backendOnline ? 'success' : 'danger'}>{backendOnline ? 'ONLINE' : 'OFFLINE'}</Badge>
            </Kv>
          </div>
        </Card>

        <Card title="Binarka xgpu-agent">
          <div>
            <Kv label="Zainstalowana">
              <Badge tone={preflight?.agentBinaryInstalled ? 'success' : 'warning'}>
                {preflight?.agentBinaryInstalled ? 'TAK' : 'NIE'}
              </Badge>
            </Kv>
            <Kv label="Wersja" code>
              {preflight?.agentVersion || 'brak'}
            </Kv>
            <Kv label="Ścieżka" code>
              {preflight?.agentBinaryPath || '—'}
            </Kv>
          </div>
        </Card>
      </div>

      <Card title={`Wykryte karty GPU (${gpus.length})`}>
        {gpus.length === 0 ? (
          <div className="xg-empty">
            <div className="xg-empty__icon" aria-hidden="true">
              <Icon name="gpu" size={22} />
            </div>
            <p className="xg-empty__title">Brak GPU</p>
            <p className="xg-empty__text">
              Nie wykryto lokalnego GPU przez <code>nvidia-smi</code> — agent może nadal pracować w trybie CPU.
            </p>
          </div>
        ) : (
          <div className="xg-grid">
            {gpus.map((gpu) => (
              <GpuCard key={gpu.uuid || gpu.index} gpu={gpu} />
            ))}
          </div>
        )}
      </Card>
    </>
  );
}
