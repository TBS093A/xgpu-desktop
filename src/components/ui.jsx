// Small presentational building blocks on top of the shared XGPU design system (styles/design).
import React from 'react';

const FACES = ['front', 'back', 'right', 'left', 'top', 'bottom'];

/** The rotating XGPU cube: the same markup as the web dashboard's <Cube/>. */
export function Cube({ size = 40, padded = false }) {
  return (
    <div
      className={`xg-cube-scene${padded ? ' xg-cube-scene--padded' : ''}`}
      style={{ '--xg-cube-size': `${size}px` }}
      aria-hidden="true"
    >
      <div className="xg-cube">
        {FACES.map((face) => (
          <div key={face} className={`xg-cube__face xg-cube__face--${face}`} />
        ))}
      </div>
    </div>
  );
}

export function PageHeader({ eyebrow, title, lead, children }) {
  return (
    <header className="xg-page-header">
      <div>
        {eyebrow && <div className="xg-page-header__eyebrow">{eyebrow}</div>}
        <h1 className="xg-page-header__title">{title}</h1>
        {lead && <p className="xg-page-header__lead">{lead}</p>}
      </div>
      {children && <div className="xg-btn-row">{children}</div>}
    </header>
  );
}

export function Card({ title, actions, accent = false, children }) {
  return (
    <section className={`xg-card${accent ? ' xg-card--accent' : ''}`}>
      {(title || actions) && (
        <div className="xg-card__header">
          {title && <h2 className="xg-card__title">{title}</h2>}
          {actions}
        </div>
      )}
      {children}
    </section>
  );
}

/** One label/value row; `code` renders the value monospaced. */
export function Kv({ label, children, code = false }) {
  return (
    <div className="xg-kv">
      <span>{label}</span>
      {code ? <code>{children}</code> : <span>{children}</span>}
    </div>
  );
}

const STATE_TONES = {
  RUNNING: 'success',
  STARTING: 'warning',
  DRAINING: 'warning',
  ERROR: 'danger',
  STOPPED: 'neutral',
};

export function Badge({ tone = 'neutral', pulse = false, children }) {
  return <span className={`xg-badge xg-badge--${tone}${pulse ? ' xg-badge--pulse' : ''}`}>{children}</span>;
}

export function AgentStateBadge({ state = 'STOPPED' }) {
  return (
    <Badge tone={STATE_TONES[state] || 'neutral'} pulse={state === 'RUNNING' || state === 'STARTING'}>
      {state}
    </Badge>
  );
}

export function Alert({ tone = 'info', children, onDismiss }) {
  return (
    <div className={`xg-alert xg-alert--${tone}`} role={tone === 'danger' ? 'alert' : 'status'}>
      <div className="xg-alert__body">{children}</div>
      {onDismiss && (
        <button type="button" className="xg-btn xg-btn--ghost xg-btn--sm" onClick={onDismiss} aria-label="Zamknij">
          ×
        </button>
      )}
    </div>
  );
}

export function Meter({ pct }) {
  const tone = pct >= 90 ? ' xg-meter--danger' : pct >= 75 ? ' xg-meter--warning' : '';
  return (
    <div className={`xg-meter${tone}`} role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
      <div className="xg-meter__fill" style={{ width: `${pct}%` }} />
    </div>
  );
}

export function Field({ id, label, help, children }) {
  return (
    <div className="xg-field">
      <label className="xg-label" htmlFor={id}>
        {label}
      </label>
      {children}
      {help && <span className="xg-help">{help}</span>}
    </div>
  );
}
