import React, { useCallback, useEffect, useState } from 'react';
import { Alert, Badge, Card, Meter, PageHeader } from '../components/ui';
import { desktopApi } from '../services/tauriBridge';
import AttemptDetail, { STATUS_TONES, shortId } from './AttemptDetail';

const REFRESH_MS = 5000;
const REVEAL_MS = 360; // a little over $dt-reveal-duration in app.scss

/** "3 min temu" from an ISO timestamp the backend sends in UTC without a zone. */
function ago(iso) {
  if (!iso) return '—';
  const seconds = Math.max(0, Math.round((Date.now() - Date.parse(iso.endsWith('Z') ? iso : `${iso}Z`)) / 1000));
  if (seconds < 60) return `${seconds} s temu`;
  if (seconds < 3600) return `${Math.round(seconds / 60)} min temu`;
  if (seconds < 86400) return `${Math.round(seconds / 3600)} h temu`;
  return `${Math.round(seconds / 86400)} d temu`;
}

function ActiveTable({ active, selected, onSelect }) {
  if (active.length === 0) return <p className="dt-muted">Węzeł nie wykonuje teraz żadnego zadania.</p>;
  return (
    <table className="xg-table dt-work-active">
      <thead>
        <tr>
          <th>Job</th>
          <th>Workload</th>
          <th>Status</th>
          <th>Postęp</th>
          <th>Zasoby</th>
        </tr>
      </thead>
      <tbody>
        {active.map((w) => {
          const pct = Math.round((w.progress || 0) * 100);
          const gpus = (w.allocated_gpu_uuids || []).length;
          return (
            <tr
              key={w.attempt_id}
              className={selected === w.attempt_id ? 'is-selected' : ''}
              tabIndex={0}
              aria-expanded={selected === w.attempt_id}
              title="Pokaż zużycie i logi tego zadania"
              onClick={() => onSelect(w.attempt_id)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  onSelect(w.attempt_id);
                }
              }}
            >
              <td>
                <span className="dt-work-chevron" aria-hidden="true">
                  ›
                </span>
                <code>{shortId(w.job_id)}</code> · task #{w.task_index} · próba {w.attempt_id}
              </td>
              <td>{w.workload_type}</td>
              <td>
                <Badge tone={STATUS_TONES[w.status] || 'neutral'} pulse={w.status === 'RUNNING'}>
                  {w.status}
                </Badge>
              </td>
              <td className="dt-work-progress">
                <Meter pct={pct} />
                <span>{pct}%</span>
              </td>
              <td>
                {gpus ? `${gpus} GPU · ` : ''}
                {w.allocated_cpu_cores || 0} CPU · {w.allocated_ram_mb || 0} MB RAM
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

function QueueTable({ queue }) {
  if (queue.length === 0) return <p className="dt-muted">W kolejce nie ma zadań, które ten węzeł mógłby przejąć.</p>;
  return (
    <table className="xg-table">
      <thead>
        <tr>
          <th>Job</th>
          <th>Workload</th>
          <th>Tasków</th>
          <th>Priorytet</th>
          <th>Czeka od</th>
          <th>Powód oczekiwania</th>
        </tr>
      </thead>
      <tbody>
        {queue.map((q, idx) => (
          <tr key={q.job_id || `foreign-${idx}`}>
            <td>{q.own ? <code>{shortId(q.job_id)}</code> : <Badge>inny użytkownik</Badge>}</td>
            <td>{q.workload_type}</td>
            <td>{q.tasks}</td>
            <td>{q.priority}</td>
            <td>{ago(q.created_at)}</td>
            <td className="dt-muted">{q.pending_detail || '—'}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** Slides the detail panel out from under the running table, pushing the queue down; it stays
 * mounted while it closes, so it slides back in instead of vanishing. */
function Reveal({ open, onClosed, children }) {
  useEffect(() => {
    if (open) return undefined;
    const timer = setTimeout(onClosed, REVEAL_MS); // unmount (and stop polling) once it slid back
    return () => clearTimeout(timer);
  }, [open, onClosed]);
  return (
    <div className={`dt-reveal${open ? ' is-open' : ''}`}>
      <div className="dt-reveal__inner">{children}</div>
    </div>
  );
}

export default function WorkTab({ desktop }) {
  const [work, setWork] = useState(null);
  const [error, setError] = useState(null);
  const [updatedAt, setUpdatedAt] = useState(null);
  const [openId, setOpenId] = useState(null); // the attempt whose panel is open
  const [shownId, setShownId] = useState(null); // the one rendered (kept while the panel closes)

  const clearShown = useCallback(() => setShownId(null), []);

  const select = (attemptId) => {
    if (openId === attemptId) {
      setOpenId(null);
      return;
    }
    setOpenId(attemptId);
    setShownId(attemptId);
  };

  const load = useCallback(async () => {
    try {
      setWork(await desktopApi.getNodeWork());
      setError(null);
      setUpdatedAt(new Date());
    } catch (err) {
      setError(String(err?.message || err));
    }
  }, []);

  useEffect(() => {
    load();
    const timer = setInterval(load, REFRESH_MS);
    return () => clearInterval(timer);
  }, [load]);

  const active = work?.active || [];
  const queue = work?.queue || [];

  return (
    <div className="dt-stack">
      <PageHeader
        eyebrow="Zadania"
        title="Zadania węzła"
        lead={
          <>
            Co ten worker wykonuje teraz i które oczekujące zadania mógłby przejąć (te same reguły co scheduler:
            capability, dostęp, sprzęt). Odświeżane co {REFRESH_MS / 1000} s
            {updatedAt ? `, ostatnio ${updatedAt.toLocaleTimeString()}` : ''}.
          </>
        }
      >
        <button type="button" className="xg-btn xg-btn--secondary" onClick={load}>
          Odśwież
        </button>
      </PageHeader>

      {error && <Alert tone="danger">{error}</Alert>}

      <Card accent title={`W trakcie (${active.length}${work?.tasks_limit ? ` / ${work.tasks_limit} slotów` : ''})`}>
        <ActiveTable active={active} selected={openId} onSelect={select} />
      </Card>

      <Reveal open={openId !== null} onClosed={clearShown}>
        {shownId !== null && (
          <AttemptDetail
            attemptId={shownId}
            workload={active.find((w) => w.attempt_id === shownId)}
            logs={desktop?.logs || []}
            onClose={() => setOpenId(null)}
          />
        )}
      </Reveal>

      <Card title={`Kolejka dla tego węzła (${queue.length})`}>
        <QueueTable queue={queue} />
      </Card>
    </div>
  );
}
