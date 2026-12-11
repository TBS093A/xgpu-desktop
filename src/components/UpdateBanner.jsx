import React from 'react';

/** Shown above every tab while an XGPU Desktop or xgpu-agent update is pending. */
export default function UpdateBanner({ desktop }) {
  const { desktopUpdate, release, preflight, busy, agentUpdateAvailable, desktopUpdateAvailable, actions } = desktop;
  if (!agentUpdateAvailable && !desktopUpdateAvailable) return null;

  const agentLabel = preflight?.agentBinaryInstalled
    ? `xgpu-agent ${release.tag}`
    : `xgpu-agent ${release.tag} (do zainstalowania)`;
  const pending = [desktopUpdateAvailable && `XGPU Desktop ${desktopUpdate.latestTag}`, agentUpdateAvailable && agentLabel]
    .filter(Boolean)
    .join(' · ');

  return (
    <div className="xg-alert xg-alert--success dt-update" role="status">
      <div className="xg-alert__body">
        <strong>Dostępne aktualizacje:</strong> {pending}
      </div>
      <div className="xg-btn-row">
        {desktopUpdateAvailable && (
          <button type="button" className="xg-btn xg-btn--sm" disabled={busy} onClick={actions.installDesktopUpdate}>
            Aktualizuj Desktop ({desktopUpdate.latestTag})
          </button>
        )}
        {agentUpdateAvailable && (
          <button
            type="button"
            className="xg-btn xg-btn--secondary xg-btn--sm"
            disabled={busy}
            onClick={actions.syncRelease}
          >
            {preflight?.agentBinaryInstalled ? `Aktualizuj agenta (${release.tag})` : `Zainstaluj agenta (${release.tag})`}
          </button>
        )}
      </div>
    </div>
  );
}
