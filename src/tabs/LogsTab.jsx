import React, { useMemo, useState } from 'react';
import { PageHeader } from '../components/ui';

const LEVEL_CLASS = { DEBUG: 'dt-log--debug', INFO: 'dt-log--info', WARN: 'dt-log--warn', ERROR: 'dt-log--error' };
const LEVEL = /\blevel=(DEBUG|INFO|WARN|ERROR)\b/;

/** The desktop's own lines stay green; agent lines take the colour of their slog level. */
export function lineClass(entry) {
  if (entry.stream === 'system') return 'xg-terminal__system';
  const level = LEVEL.exec(entry.line);
  if (level) return LEVEL_CLASS[level[1]];
  return entry.stream === 'stderr' ? 'dt-log--error' : 'dt-log--info';
}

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
              <span className={lineClass(l)}>{l.line}</span>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
