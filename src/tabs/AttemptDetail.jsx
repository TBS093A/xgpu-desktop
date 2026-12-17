import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Alert, Badge } from '../components/ui';
import { desktopApi } from '../services/tauriBridge';
import { lineClass, linesOfAttempt } from '../services/logLines';

const REFRESH_MS = 3000;
const HISTORY = 40; // samples kept per chart: a few minutes at the heartbeat rate

export const STATUS_TONES = {
  RUNNING: 'success',
  ASSIGNED: 'warning',
  CHECKPOINT_REQUESTED: 'warning',
  SUCCEEDED: 'success',
  FAILED: 'danger',
  CANCELLED: 'neutral',
};

export const shortId = (id) => (id ? String(id).slice(0, 8) : '—');

/** A small line of the latest samples; the scale is 0..max (or the samples' own peak). */
function Sparkline({ values, max }) {
  const points = values.filter((v) => v != null);
  if (points.length < 2) return <div className="dt-usage__spark dt-usage__spark--empty" />;
  const top = Math.max(max || 0, ...points, 1);
  const step = 100 / (HISTORY - 1);
  const offset = (HISTORY - points.length) * step;
  const path = points.map((v, i) => `${(offset + i * step).toFixed(1)},${(30 - (v / top) * 28).toFixed(1)}`).join(' ');
  return (
    <svg className="dt-usage__spark" viewBox="0 0 100 30" preserveAspectRatio="none" aria-hidden="true">
      <polyline points={path} />
    </svg>
  );
}

function UsageTile({ label, value, unit, note, values, max }) {
  return (
    <div className="dt-usage__tile">
      <span className="dt-usage__label">{label}</span>
      <span className="dt-usage__value">
        {value == null ? '—' : value}
        {value != null && unit ? <small> {unit}</small> : null}
      </span>
      <span className="dt-usage__note">{note}</span>
      <Sparkline values={values} max={max} />
    </div>
  );
}

function UsageTiles({ usage, history, workload }) {
  if (!usage) {
    return (
      <p className="dt-muted">
        Brak pomiaru zużycia: proces jeszcze nie wystartował (np. buduje się środowisko Pythona), zadanie się
        zakończyło albo agent jest starszy niż v0.7.
      </p>
    );
  }
  const series = (key) => history.map((h) => h[key]);
  const vramNote =
    usage.gpu_memory_source === 'device'
      ? 'cała karta (sterownik nie dzieli pamięci per proces)'
      : usage.gpu_memory_source === 'process'
        ? 'procesy tego zadania'
        : 'nie mierzone na tym hoście';
  return (
    <div className="dt-usage">
      <UsageTile
        label="CPU"
        value={usage.cpu_percent}
        unit="%"
        note={`całego hosta · przydział ${workload?.allocated_cpu_cores || 0} rdz.`}
        values={series('cpu')}
        max={100}
      />
      <UsageTile
        label="RAM"
        value={usage.ram_mb}
        unit="MB"
        note={workload?.allocated_ram_mb ? `przydział ${workload.allocated_ram_mb} MB` : `${usage.processes} proc.`}
        values={series('ram')}
        max={workload?.allocated_ram_mb}
      />
      <UsageTile label="VRAM" value={usage.gpu_memory_mb} unit="MB" note={vramNote} values={series('vram')} />
      <UsageTile
        label="GPU"
        value={usage.gpu_util_percent}
        unit="%"
        note={usage.gpu_util_percent == null ? 'karta współdzielona lub brak GPU' : 'obciążenie karty'}
        values={series('gpu')}
        max={100}
      />
    </div>
  );
}

function LogView({ lines, empty }) {
  const box = useRef(null);
  const pinned = useRef(true);
  useEffect(() => {
    if (box.current && pinned.current) box.current.scrollTop = box.current.scrollHeight;
  }, [lines]);
  return (
    <div
      ref={box}
      className="xg-terminal dt-attempt-log"
      role="log"
      aria-live="polite"
      onScroll={(e) => {
        const el = e.currentTarget;
        pinned.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24; // follow unless scrolled up
      }}
    >
      {lines.length === 0 ? (
        <span className="xg-terminal__ts">{empty}</span>
      ) : (
        lines.map((l, idx) => (
          <div key={idx} className="xg-terminal__line">
            {l.timestamp ? <span className="xg-terminal__ts">{l.timestamp.slice(11, 19)}</span> : null}
            <span className={lineClass(l)}>{l.line}</span>
          </div>
        ))
      )}
    </div>
  );
}

/** One attempt of this node: live usage (polled) and its logs, both the workload's own output
 * (kept by the backend) and the agent's lines about it (the desktop's local buffer). */
export default function AttemptDetail({ attemptId, workload, logs, onClose }) {
  const [detail, setDetail] = useState(null);
  const [error, setError] = useState(null);
  const [source, setSource] = useState('workload');
  const [history, setHistory] = useState([]);
  const lastSample = useRef(null);

  useEffect(() => {
    let alive = true;
    setDetail(null);
    setHistory([]);
    lastSample.current = null;
    const load = async () => {
      try {
        const next = await desktopApi.getNodeAttempt(attemptId);
        if (!alive) return;
        setDetail(next);
        setError(null);
        const u = next.usage;
        if (u && u.measured_at !== lastSample.current) {
          lastSample.current = u.measured_at; // one point per heartbeat, not per poll
          setHistory((h) =>
            [...h, { cpu: u.cpu_percent, ram: u.ram_mb, vram: u.gpu_memory_mb, gpu: u.gpu_util_percent }].slice(-HISTORY),
          );
        }
      } catch (err) {
        if (alive) setError(String(err?.message || err));
      }
    };
    load();
    const timer = setInterval(load, REFRESH_MS);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, [attemptId]);

  const workloadLines = useMemo(() => (detail?.log_tail || []).map((line) => ({ line, stream: 'stdout' })), [detail]);
  const agentLines = useMemo(() => linesOfAttempt(logs, attemptId), [logs, attemptId]);
  const status = detail?.status || workload?.status;

  return (
    <section className="xg-card dt-attempt" aria-label={`Szczegóły próby ${attemptId}`}>
      <header className="dt-attempt__head">
        <div>
          <span className="dt-attempt__eyebrow">Szczegóły zadania</span>
          <h3 className="dt-attempt__title">
            <code>{shortId(detail?.job_id || workload?.job_id)}</code> · task #{detail?.task_index ?? workload?.task_index} ·
            próba {attemptId}
          </h3>
        </div>
        <div className="dt-attempt__actions">
          {status && (
            <Badge tone={STATUS_TONES[status] || 'neutral'} pulse={status === 'RUNNING'}>
              {status}
            </Badge>
          )}
          <button type="button" className="xg-btn xg-btn--ghost" onClick={onClose} aria-label="Zamknij szczegóły">
            Zamknij
          </button>
        </div>
      </header>

      {error && <Alert tone="danger">{error}</Alert>}
      {detail?.error && <Alert tone="danger">{detail.error}</Alert>}

      <UsageTiles usage={detail?.usage} history={history} workload={workload} />

      <div className="dt-attempt__logs">
        <div className="dt-segmented" role="tablist" aria-label="Źródło logów">
          <button
            type="button"
            role="tab"
            aria-selected={source === 'workload'}
            className={source === 'workload' ? 'is-active' : ''}
            onClick={() => setSource('workload')}
          >
            Wyjście zadania ({workloadLines.length})
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={source === 'agent'}
            className={source === 'agent' ? 'is-active' : ''}
            onClick={() => setSource('agent')}
          >
            Agent ({agentLines.length})
          </button>
        </div>
        {source === 'workload' ? (
          <LogView lines={workloadLines} empty="Zadanie nie wypisało jeszcze nic (backend trzyma ostatnie 200 linii)." />
        ) : (
          <LogView lines={agentLines} empty="Brak linii agenta o tej próbie w buforze desktopu." />
        )}
      </div>
    </section>
  );
}
