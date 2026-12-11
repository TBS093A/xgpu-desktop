import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
// The UI font ships with the app (offline tray app, same look on every machine).
import '@fontsource-variable/inter';
import './styles/app.scss';

ReactDOM.createRoot(document.getElementById('root')).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
