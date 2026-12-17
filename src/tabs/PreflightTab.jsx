import React from 'react';
import { Badge, Card, Kv, PageHeader } from '../components/ui';

function toolBadge(tool) {
  if (tool.found) return <Badge tone="success">OK</Badge>;
  if (tool.optional) return <Badge tone="neutral">Opcjonalne</Badge>;
  return <Badge tone="danger">Brak</Badge>;
}

export default function PreflightTab({ desktop }) {
  const { preflight, busy, actions } = desktop;
  const capabilities = (preflight?.recommendedCapabilities || []).join(', ');

  return (
    <>
      <PageHeader
        eyebrow="Preflight"
        title="Środowisko natywne"
        lead="Lokalne narzędzia wykryte na hoście — Docker jest w pełni opcjonalny."
      >
        <button type="button" className="xg-btn xg-btn--secondary" disabled={busy} onClick={actions.refreshAll}>
          Skanuj ponownie
        </button>
      </PageHeader>

      <div className="xg-grid">
        {(preflight?.tools || []).map((tool) => (
          <Card key={tool.name} title={tool.name} actions={toolBadge(tool)}>
            <div>
              <Kv label="Ścieżka" code>
                {tool.path || 'nie znaleziono w PATH'}
              </Kv>
              <Kv label="Wersja" code>
                {tool.version || '—'}
              </Kv>
            </div>
          </Card>
        ))}
      </div>

      <Card
        title="Rekomendowane capabilities z tego hosta"
        actions={
          <button
            type="button"
            className="xg-btn xg-btn--secondary"
            disabled={busy || !(preflight?.recommendedCapabilities || []).length}
            onClick={actions.applyRecommendedCapabilities}
          >
            Zastosuj rekomendowane
          </button>
        }
      >
        <div>
          <Kv label="Capabilities" code>
            {capabilities || 'brak wykrytych narzędzi'}
          </Kv>
          <Kv label="Połączenie z Backendem" code>
            {preflight?.backendDetail || '—'}
          </Kv>
        </div>
      </Card>
    </>
  );
}
