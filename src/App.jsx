import React, { useState } from 'react';
import Sidebar from './components/Sidebar';
import UpdateBanner from './components/UpdateBanner';
import { Alert } from './components/ui';
import { useDesktop } from './hooks/useDesktop';
import ConfigTab from './tabs/ConfigTab';
import DashboardTab from './tabs/DashboardTab';
import LogsTab from './tabs/LogsTab';
import PreflightTab from './tabs/PreflightTab';
import SyncTab from './tabs/SyncTab';
import WorkTab from './tabs/WorkTab';

const VIEWS = {
  dashboard: DashboardTab,
  work: WorkTab,
  preflight: PreflightTab,
  sync: SyncTab,
  config: ConfigTab,
  logs: LogsTab,
};

export default function App() {
  const [tab, setTab] = useState('dashboard');
  const desktop = useDesktop();
  const View = VIEWS[tab];

  return (
    <div className="dt-shell">
      <Sidebar tab={tab} onTab={setTab} desktop={desktop} />

      <main className="dt-main">
        <UpdateBanner desktop={desktop} />
        {desktop.error && (
          <Alert tone="danger" onDismiss={desktop.actions.dismiss}>
            {desktop.error}
          </Alert>
        )}
        {desktop.notice && (
          <Alert tone="success" onDismiss={desktop.actions.dismiss}>
            {desktop.notice}
          </Alert>
        )}
        <View desktop={desktop} />
      </main>
    </div>
  );
}
