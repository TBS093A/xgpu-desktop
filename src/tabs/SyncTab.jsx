import React from 'react';
import { Badge, Card, Kv, PageHeader } from '../components/ui';

/** Latest release, its asset and whether the mandatory SHA-256 file exists. */
function ReleaseRows({ tag, upToDate, assetLabel, assetName, sha256Url }) {
  return (
    <>
      <Kv label="Najnowsze wydanie">
        <code>{tag}</code>{' '}
        <Badge tone={upToDate ? 'success' : 'warning'}>{upToDate ? 'aktualna' : 'dostępna aktualizacja'}</Badge>
      </Kv>
      <Kv label={assetLabel} code>
        {assetName}
      </Kv>
      <Kv label="Plik SHA-256">
        <Badge tone={sha256Url ? 'success' : 'danger'}>
          {sha256Url ? 'Dostępny (wymagany)' : 'BRAK — blokada instalacji'}
        </Badge>
      </Kv>
    </>
  );
}

/** The installed agent version: semver from `--version` (v0.20.0+) or Sync marker + short commit. */
function installedAgent(preflight) {
  if (!preflight?.agentBinaryInstalled) return 'niezainstalowana';
  const raw = (preflight.agentVersion || '').replace(/^xgpu-agent\s+/, '').trim();
  if (/^v?\d+\.\d+\.\d+/.test(raw)) return raw.startsWith('v') ? raw : `v${raw}`;
  const short = /^[0-9a-f]{40}$/i.test(raw) ? raw.slice(0, 7) : raw;
  if (!preflight.agentRelease) return `nieznane wydanie${short ? ` (${short})` : ''}`;
  return short ? `${preflight.agentRelease} (${short})` : preflight.agentRelease;
}

export default function SyncTab({ desktop }) {
  const { config, preflight, release, desktopUpdate, agentUpdateAvailable, busy, checkingUpdates, actions } = desktop;
  const locked = busy || checkingUpdates;

  return (
    <>
      <PageHeader
        eyebrow="GitHub Releases"
        title="Aktualizacje & Sync"
        lead={
          <>
            Przy każdym uruchomieniu GUI sprawdzane są aktualizacje zarówno dla <code>XGPU Desktop</code>, jak i
            natywnej binarki <code>xgpu-agent</code> (obowiązkowa weryfikacja <code>SHA-256</code>).
          </>
        }
      >
        <button
          type="button"
          className="xg-btn xg-btn--secondary"
          disabled={locked}
          onClick={() => actions.checkAllUpdates({ silent: false })}
        >
          {checkingUpdates && <span className="xg-spinner" aria-hidden="true" />}
          {checkingUpdates ? 'Sprawdzanie…' : 'Sprawdź wszystko'}
        </button>
      </PageHeader>

      <div className="xg-grid dt-grid-2">
        <Card accent title="XGPU Desktop (aplikacja GUI)">
          <div>
            <Kv label="Repozytorium" code>
              TBS093A/xgpu-desktop
            </Kv>
            <Kv label="Zainstalowana wersja" code>
              {desktopUpdate?.currentVersion ? `v${desktopUpdate.currentVersion}` : '—'}
            </Kv>
            {desktopUpdate && (
              <ReleaseRows
                tag={desktopUpdate.latestTag}
                upToDate={!desktopUpdate.updateAvailable}
                assetLabel="Instalator"
                assetName={desktopUpdate.assetName}
                sha256Url={desktopUpdate.sha256Url}
              />
            )}
          </div>
          <div className="xg-btn-row dt-card-actions">
            <button type="button" className="xg-btn xg-btn--secondary" disabled={locked} onClick={actions.checkDesktopUpdate}>
              Sprawdź aktualizację Desktop
            </button>
            <button type="button" className="xg-btn" disabled={locked} onClick={actions.installDesktopUpdate}>
              Pobierz, zweryfikuj SHA-256 i aktualizuj Desktop
            </button>
          </div>
        </Card>

        <Card accent title="xgpu-agent (binarka workera)">
          <div>
            <Kv label="Repozytorium" code>
              {config?.releaseRepo || 'TBS093A/xgpu-agent'}
            </Kv>
            <Kv label="Zainstalowana wersja" code>
              {installedAgent(preflight)}
            </Kv>
            {release && (
              <ReleaseRows
                tag={release.tag}
                upToDate={!agentUpdateAvailable}
                assetLabel="Artefakt"
                assetName={release.assetName}
                sha256Url={release.sha256Url}
              />
            )}
          </div>
          <div className="xg-btn-row dt-card-actions">
            <button type="button" className="xg-btn xg-btn--secondary" disabled={locked} onClick={actions.checkRelease}>
              Sprawdź nowe wydanie agenta
            </button>
            <button type="button" className="xg-btn" disabled={locked} onClick={actions.syncRelease}>
              Pobierz i zweryfikuj SHA-256
            </button>
            <button
              type="button"
              className="xg-btn xg-btn--secondary"
              disabled={locked || !preflight?.agentBinaryInstalled}
              onClick={actions.bootstrapDeps}
            >
              Zainstaluj zależności procesów
            </button>
          </div>
        </Card>
      </div>
    </>
  );
}
