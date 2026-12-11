import React, { useMemo, useState } from 'react';
import { PageHeader } from '../components/ui';

const STREAM_CLASS = { stderr: 'xg-terminal__stderr', system: 'xg-terminal__system' };

export default function LogsTab({ desktop }) {
  const { logs, actions } = desktop;
  const [filter, setFilter] = useState('');

  const visible = useMemo(() => {
    const q = filter.trim().toLowerCase();
    return q ? logs.filter((l) => l.line.toLowerCase().includes(q)) : logs;
  }, [logs, filter]);

  return (
    <div className="dt-stack dt-fill">
      <PageHeader
        eyebrow="Logi"
        title="Logi agenta na żywo"
        lead="Strumień stdout/stderr procesu xgpu-agent (bufor pierścieniowy 2000 linii)."
      >
        <input
          className="xg-input dt-log-filter"
          type="search"
          aria-label="Filtruj logi"
          placeholder="Filtruj logi…"
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        />
        <button type="button" className="xg-btn xg-btn--secondary" onClick={actions.clearLogs}>
          Wyczyść
        </button>
      </PageHeader>

      <div className="xg-terminal dt-terminal" role="log" aria-live="polite">
        {visible.length === 0 ? (
          <span className="xg-terminal__ts">
            {logs.length === 0 ? 'Brak logów. Uruchom agenta w zakładce Dashboard.' : 'Brak linii pasujących do filtra.'}
          </span>
        ) : (
          visible.map((l, idx) => (
            <div key={`${l.timestamp}-${idx}`} className="xg-terminal__line">
              <span className="xg-terminal__ts">{l.timestamp.slice(11, 19)}</span>
              <span className={STREAM_CLASS[l.stream] || ''}>{l.line}</span>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
