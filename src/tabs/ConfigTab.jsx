import React from 'react';
import { Card, Field, PageHeader } from '../components/ui';

const NATIVE_TOOLS = ['blender', 'python', 'ffmpeg'];

const TEXT_FIELDS = [
  { key: 'backendUrl', label: 'Backend URL', placeholder: 'http://localhost:8080/api' },
  { key: 'serverToken', label: 'Server Token (z panelu Serwery w XGPU)', placeholder: 'xgpu_srv_...', type: 'password' },
  {
    key: 'releaseRepo',
    label: 'Repozytorium wydań agenta (owner/repo)',
    placeholder: 'TBS093A/xgpu-agent',
    fallback: 'TBS093A/xgpu-agent',
  },
];

const splitList = (value) =>
  value
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean);

export default function ConfigTab({ desktop }) {
  const { config, setConfig, busy, actions } = desktop;
  if (!config) return null;

  const set = (patch) => setConfig({ ...config, ...patch });
  const bind = (key, fallback = '') => ({
    id: key,
    value: config[key] || fallback,
    onChange: (e) => set({ [key]: e.target.value }),
  });

  const submit = (e) => {
    e.preventDefault();
    actions.saveConfig();
  };

  return (
    <form className="dt-stack" onSubmit={submit}>
      <PageHeader
        eyebrow="Ustawienia"
        title="Konfiguracja węzła"
        lead="Zapisywana lokalnie (0600 na Unix); zmienne XGPU_* przekazywane bezpośrednio do agenta."
      >
        <button type="submit" className="xg-btn" disabled={busy}>
          Zapisz konfigurację
        </button>
      </PageHeader>

      <Card title="Połączenie i tryb uruchomienia">
        <div className="xg-form-grid">
          {TEXT_FIELDS.map(({ key, label, placeholder, type, fallback }) => (
            <Field key={key} id={key} label={label}>
              <input className="xg-input" type={type || 'text'} placeholder={placeholder} {...bind(key, fallback)} />
            </Field>
          ))}
          <Field id="runnerMode" label="Tryb wykonawczy (XGPU_RUNNER)">
            <select className="xg-select" {...bind('runnerMode')}>
              <option value="native">Native (bez Dockera — Windows & Linux)</option>
              <option value="auto">Auto (Docker jeśli dostępny, inaczej Native)</option>
              <option value="docker">Docker (kontenery — VPS / K8s)</option>
            </select>
          </Field>
          <Field id="capabilities" label="Capabilities (po przecinku)">
            <input
              id="capabilities"
              className="xg-input"
              value={(config.capabilities || []).join(',')}
              onChange={(e) => set({ capabilities: splitList(e.target.value) })}
            />
          </Field>
          <Field id="site" label="Site / Lokalizacja">
            <input className="xg-input" {...bind('site')} />
          </Field>
          <Field id="address" label="Adres LAN / overlay dla multi-node DDP (XGPU_ADDRESS)">
            <input className="xg-input" placeholder="opcjonalny, np. 192.168.1.50 lub 10.8.0.2" {...bind('address')} />
          </Field>
          <Field id="workDir" label="Katalog roboczy (XGPU_WORK_DIR)">
            <input className="xg-input" {...bind('workDir')} />
          </Field>
        </div>
      </Card>

      <Card title="Własne ścieżki narzędzi natywnych (opcjonalne)">
        <div className="xg-form-grid">
          {NATIVE_TOOLS.map((tool) => (
            <Field key={tool} id={`tool-${tool}`} label={`Ścieżka do ${tool}`}>
              <input
                id={`tool-${tool}`}
                className="xg-input"
                value={config.nativeTools?.[tool] || ''}
                placeholder={`auto z PATH (np. C:\\Program Files\\...\\${tool}.exe)`}
                onChange={(e) => set({ nativeTools: { ...(config.nativeTools || {}), [tool]: e.target.value } })}
              />
            </Field>
          ))}
        </div>
      </Card>

      <Card title="Zachowanie aplikacji w tle">
        <label className="xg-check">
          <input
            type="checkbox"
            checked={Boolean(config.minimizeToTray)}
            onChange={(e) => set({ minimizeToTray: e.target.checked })}
          />
          Minimalizuj do zasobnika systemowego (System Tray) przy kliknięciu Zamknij
        </label>
        <label className="xg-check">
          <input
            type="checkbox"
            checked={Boolean(config.autoStartAgent)}
            onChange={(e) => set({ autoStartAgent: e.target.checked })}
          />
          Automatycznie uruchamiaj agenta po starcie XGPU Desktop
        </label>
      </Card>
    </form>
  );
}
