#!/usr/bin/env node
// Keeps src/styles/design/ a 1:1 copy of the XGPU design system of xgpu-frontend
// (src/styles/design/: tokens, mixins, base, primitives), so the tray app and the web dashboard
// share one look without a package to publish.
//
//   npm run sync:design                 copy from ../xgpu-frontend (or $XGPU_FRONTEND_DIR)
//   npm run sync:design -- --github     copy from github.com/TBS093A/xgpu-frontend (develop)
//   npm run check:design [-- --github]  only compare; exit 1 when the copy drifted
//
// Never edit the copy here: change the frontend, then sync.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const FILES = ['_index.scss', '_tokens.scss', '_mixins.scss', '_base.scss', '_primitives.scss'];
const SOURCE_DIR = 'src/styles/design';
const GITHUB_RAW = 'https://raw.githubusercontent.com/TBS093A/xgpu-frontend';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const target = join(root, SOURCE_DIR);
const args = process.argv.slice(2);
const check = args.includes('--check');
const github = args.includes('--github');
const ref = process.env.XGPU_FRONTEND_REF || 'develop';
const localFrontend = resolve(process.env.XGPU_FRONTEND_DIR || join(root, '..', 'xgpu-frontend'));

async function source(file) {
    if (github) {
        const response = await fetch(`${GITHUB_RAW}/${ref}/${SOURCE_DIR}/${file}`);
        if (!response.ok) throw new Error(`${file}: GitHub answered ${response.status}`);
        return response.text();
    }
    const path = join(localFrontend, SOURCE_DIR, file);
    if (!existsSync(path)) throw new Error(`${path} not found: set XGPU_FRONTEND_DIR or use --github`);
    return readFileSync(path, 'utf8');
}

const drifted = [];
mkdirSync(target, { recursive: true });
for (const file of FILES) {
    const wanted = await source(file);
    const path = join(target, file);
    const current = existsSync(path) ? readFileSync(path, 'utf8') : null;
    if (current === wanted) continue;
    drifted.push(file);
    if (!check) writeFileSync(path, wanted);
}

const from = github ? `xgpu-frontend@${ref}` : localFrontend;
if (!drifted.length) console.log(`design system in sync with ${from}`);
else if (check) {
    console.error(`design system drifted from ${from}: ${drifted.join(', ')} - run npm run sync:design`);
    process.exit(1);
} else console.log(`synced from ${from}: ${drifted.join(', ')}`);
