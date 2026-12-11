import React from 'react';
import Icon from './icons';
import { AgentStateBadge, Cube } from './ui';

// The tab id is also its icon name.
export const TABS = [
  { id: 'dashboard', label: 'Dashboard & GPU' },
  { id: 'work', label: 'Zadania węzła' },
  { id: 'preflight', label: 'Środowisko natywne' },
  { id: 'sync', label: 'Aktualizacje & Sync' },
  { id: 'config', label: 'Konfiguracja' },
  { id: 'logs', label: 'Logi na żywo' },
];

export default function Sidebar({ tab, onTab, desktop }) {
  const { status, config, preflight, desktopUpdate, logs, pendingUpdatesCount } = desktop;
  const counts = { logs: logs.length || null, sync: pendingUpdatesCount || null };

  return (
    <aside className="dt-sidebar">
      <div className="xg-brand dt-sidebar__brand">
        <Cube size={30} padded />
        <div>
          <span className="xg-brand__name">XGPU</span>
          <span className="xg-brand__sub">
            Desktop{desktopUpdate?.currentVersion ? ` v${desktopUpdate.currentVersion}` : ''} · Native GPU Node
          </span>
        </div>
      </div>

      <nav className="xg-nav" aria-label="Sekcje">
        {TABS.map((item) => (
          <button
            key={item.id}
            type="button"
            className="xg-nav__item"
            aria-current={tab === item.id ? 'page' : undefined}
            onClick={() => onTab(item.id)}
          >
            <i aria-hidden="true">
              <Icon name={item.id} />
            </i>
            <span className="xg-nav__label">{item.label}</span>
            {counts[item.id] && (
              <span className={`xg-nav__count${item.id === 'sync' ? ' xg-nav__count--alert' : ''}`}>
                {counts[item.id]}
              </span>
            )}
          </button>
        ))}
      </nav>

      <div className="dt-sidebar__footer">
        <AgentStateBadge state={status.state} />
        <span>Tryb: {(config?.runnerMode || 'native').toUpperCase()}</span>
        <span>
          OS: {preflight?.os || '…'} / {preflight?.arch || '…'}
        </span>
      </div>
    </aside>
  );
}
