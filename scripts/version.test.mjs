import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { computeNextVersion, stampCargoToml, stampVersionFiles, verifyReleaseAssets } from './version.mjs';

test('computeNextVersion computes patch, minor, and major bumps from conventional commits', () => {
  assert.deepEqual(
    computeNextVersion({ lastTag: 'v0.3.1', subjects: 'fix(updater): stamp version\nchore: cleanup', bodies: '' }),
    { version: '0.3.2', bump: 'patch' },
  );
  assert.deepEqual(
    computeNextVersion({ lastTag: 'v0.3.1', subjects: 'feat(ui): add dark toggle', bodies: '' }),
    { version: '0.4.0', bump: 'minor' },
  );
  assert.deepEqual(
    computeNextVersion({ lastTag: 'v0.3.1', subjects: 'feat!: drop legacy config', bodies: '' }),
    { version: '1.0.0', bump: 'major' },
  );
  assert.deepEqual(
    computeNextVersion({ lastTag: 'v0.3.1', subjects: 'refactor: api', bodies: 'BREAKING CHANGE: schema' }),
    { version: '1.0.0', bump: 'major' },
  );
});

test('stampCargoToml updates only [package] version and preserves dependency versions', () => {
  const input = [
    '[package]',
    'name = "xgpu-desktop"',
    'version = "0.2.1"',
    'edition = "2021"',
    '',
    '[dependencies]',
    'serde = { version = "1", features = ["derive"] }',
    '',
  ].join('\n');

  const out = stampCargoToml(input, '0.3.2');
  assert.match(out, /\[package\]\nname = "xgpu-desktop"\nversion = "0\.3\.2"/);
  assert.match(out, /serde = \{ version = "1"/);
});

test('stampVersionFiles updates package.json, tauri.conf.json, and Cargo.toml together', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'xgpu-ver-'));
  try {
    fs.mkdirSync(path.join(tmp, 'src-tauri'), { recursive: true });
    fs.writeFileSync(path.join(tmp, 'package.json'), JSON.stringify({ name: 'xgpu-desktop', version: '0.2.1' }));
    fs.writeFileSync(
      path.join(tmp, 'src-tauri', 'tauri.conf.json'),
      JSON.stringify({ productName: 'XGPU Desktop', version: '0.2.1' }),
    );
    fs.writeFileSync(
      path.join(tmp, 'src-tauri', 'Cargo.toml'),
      '[package]\nname = "xgpu-desktop"\nversion = "0.2.1"\n',
    );

    stampVersionFiles('0.3.2', tmp);

    assert.equal(JSON.parse(fs.readFileSync(path.join(tmp, 'package.json'), 'utf8')).version, '0.3.2');
    assert.equal(JSON.parse(fs.readFileSync(path.join(tmp, 'src-tauri', 'tauri.conf.json'), 'utf8')).version, '0.3.2');
    assert.match(fs.readFileSync(path.join(tmp, 'src-tauri', 'Cargo.toml'), 'utf8'), /version = "0\.3\.2"/);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test('verifyReleaseAssets accepts matching .exe/.deb/.rpm installers and rejects stale version filenames', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'xgpu-assets-'));
  try {
    fs.writeFileSync(path.join(tmp, 'XGPU.Desktop_0.3.2_x64-setup.exe'), 'exe');
    fs.writeFileSync(path.join(tmp, 'XGPU.Desktop_0.3.2_amd64.deb'), 'deb');
    fs.writeFileSync(path.join(tmp, 'XGPU.Desktop-0.3.2-1.x86_64.rpm'), 'rpm');
    assert.equal(verifyReleaseAssets('0.3.2', tmp).length, 3);

    assert.throws(() => verifyReleaseAssets('0.3.3', tmp), /Installer version mismatch/);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});
