import React from 'react';
import Icon from '../components/icons';
import { AgentStateBadge, Badge, Card, Kv, Meter, PageHeader } from '../components/ui';

const shortId = (id) => String(id || '').slice(0, 8);
const pctOf = (fraction) => Math.max(0, Math.min(100, Math.round((Number(fraction) || 0) * 100)));

function workloadTone(status) {
  if (status === 'RUNNING') return 'success';
  if (status === 'CHECKPOINT_REQUESTED' || status === 'ASSIGNED') return 'warning';
  return 'muted';
}

function WorkloadRow({ workload }) {
  const pct = pctOf(workload.progress);
  return (
    <div className="dt-workload">
      <div className="dt-workload__head">
        <div>
          <strong>{workload.workloadType}</strong>{' '}
          <code className="dt-workload__id">
            job:{shortId(workload.jobId)} · task #{workload.taskIndex} · attempt #{workload.attemptId}
          </code>
        </div>
        <Badge tone={workloadTone(workload.status)}>
          {workload.status} · {pct}%
        </Badge>
      </div>
      <Meter pct={pct} />
      <div className="dt-workload__meta">
        {workload.allocatedGpuUuids?.length > 0 && (
          <span>
            GPU: <code>{workload.allocatedGpuUuids.map(shortId).join(', ')}</code>
          </span>
        )}
        {workload.allocatedCpuCores > 0 && <span>CPU: {workload.allocatedCpuCores} rdzeni</span>}
        {workload.allocatedRamMb > 0 && <span>RAM: {workload.allocatedRamMb} MiB</span>}
      </div>
    </div>
  );
}

function GpuCard({ gpu, activeWorkloads, liveStatusAvailable }) {
  const vramPct = gpu.memoryTotalMb > 0 ? Math.round((gpu.memoryUsedMb / gpu.memoryTotalMb) * 100) : 0;
  const utilPct = Math.max(0, Math.min(100, Math.round(gpu.utilizationPct || 0)));
  const gpuWorkloads = (activeWorkloads || []).filter(
    (w) => gpu.uuid && (w.allocatedGpuUuids || []).includes(gpu.uuid),
  );
  const powerLabel =
    gpu.powerDrawW != null
      ? gpu.powerLimitW != null
        ? `${gpu.powerDrawW.toFixed(1)} / ${gpu.powerLimitW.toFixed(0)} W`
        : `${gpu.powerDrawW.toFixed(1)} W`
      : 'N/A';

  return (
    <Card
      accent
      title={`GPU #${gpu.index}: ${gpu.name}`}
      actions={
        !liveStatusAvailable ? (
          <Badge tone="warning">Brak danych</Badge>
        ) : (
          <Badge tone={gpuWorkloads.length > 0 ? 'success' : 'muted'}>
            {gpuWorkloads.length > 0 ? `Aktywne (${gpuWorkloads.length})` : 'Bezczynna'}
          </Badge>
        )
      }
    >
      <div>
        <Kv label="UUID" code>
          {gpu.uuid}
        </Kv>
        <Kv label="Obciążenie GPU">{utilPct}%</Kv>
      </div>
      <Meter pct={utilPct} />

      <Kv label="VRAM">
        {gpu.memoryUsedMb} / {gpu.memoryTotalMb} MiB ({vramPct}%)
      </Kv>
      <Meter pct={vramPct} />

      <div>
        <Kv label="Temperatura">{gpu.temperatureC != null ? `${gpu.temperatureC}°C` : 'N/A'}</Kv>
        <Kv label="Moc (Power)">{powerLabel}</Kv>
        <Kv label="Zegar SM">{gpu.smClockMhz != null ? `${gpu.smClockMhz} MHz` : 'N/A'}</Kv>
      </div>

      <div className="dt-gpu-workloads">
        <div className="dt-gpu-workloads__label">Aktualnie na tym GPU:</div>
        {!liveStatusAvailable ? (
          <div className="dt-gpu-workloads__idle">Brak połączenia z backendem — status zadania nieznany</div>
        ) : gpuWorkloads.length === 0 ? (
          <div className="dt-gpu-workloads__idle">Brak przypisanego zadania</div>
        ) : (
          gpuWorkloads.map((w) => (
            <div key={w.attemptId} className="dt-gpu-workload-pill">
              <div className="dt-gpu-workload-pill__top">
                <strong>{w.workloadType}</strong>
                <code>{shortId(w.jobId)}</code>
                <span>{pctOf(w.progress)}%</span>
              </div>
              <Meter pct={pctOf(w.progress)} />
            </div>
          ))
        )}
      </div>
    </Card>
  );
}

export default function DashboardTab({ desktop }) {
  const { status, config, preflight, gpus, nodeLiveStatus, busy, actions } = desktop;
  const backendOnline = Boolean(preflight?.backendReachable);
  const activeWorkloads = nodeLiveStatus?.activeWorkloads || [];
  const hasToken = Boolean(config?.serverToken?.trim());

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
            {nodeLiveStatus && (
              <Kv label="Węzeł w klastrze" code>
                {nodeLiveStatus.name} ({nodeLiveStatus.site})
              </Kv>
            )}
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

      <Card
        title={`Aktualnie przetwarzane na jednostce (${activeWorkloads.length}${nodeLiveStatus ? `/${nodeLiveStatus.tasksLimit}` : ''})`}
        actions={
          nodeLiveStatus && (
            <Badge tone={activeWorkloads.length > 0 ? 'success' : 'muted'}>
              {activeWorkloads.length > 0 ? 'PRZETWARZANIE' : 'IDLE'}
            </Badge>
          )
        }
      >
        {!hasToken ? (
          <p className="dt-muted">
            Wpisz <code>Server Token</code> w zakładce Konfiguracja, aby podglądać zadania przypisane przez backend do
            tej maszyny.
          </p>
        ) : !nodeLiveStatus ? (
          <p className="dt-muted">
            Oczekiwanie na połączenie z backendem (<code>/agent/v1/status</code>) — upewnij się, że backend jest
            zaktualizowany i osiągalny.
          </p>
        ) : activeWorkloads.length === 0 ? (
          <p className="dt-muted">
            Jednostka <strong>{nodeLiveStatus.name}</strong> jest bezczynna — gotowa na przyjęcie kolejnych zadań (
            {nodeLiveStatus.lifecycleState}).
          </p>
        ) : (
          <div className="dt-workload-list">
            {activeWorkloads.map((w) => (
              <WorkloadRow key={w.attemptId} workload={w} />
            ))}
          </div>
        )}
      </Card>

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
              <GpuCard
                key={gpu.uuid || gpu.index}
                gpu={gpu}
                activeWorkloads={activeWorkloads}
                liveStatusAvailable={Boolean(nodeLiveStatus)}
              />
            ))}
          </div>
        )}
      </Card>
    </>
  );
}
