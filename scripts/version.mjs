#!/usr/bin/env node
/**
 * Single source of truth for XGPU Desktop release versioning (DRY across pre-merge, post-merge & release.yml).
 *
 * Subcommands:
 *   node scripts/version.mjs next [ref] [--github-output]
 *   node scripts/version.mjs stamp <version> [--root <dir>]
 *   node scripts/version.mjs stamp-next [ref]
 *   node scripts/version.mjs verify-assets <version> <dir>
 */
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const SEMVER_RE = /^(\d+)\.(\d+)\.(\d+)$/;
const MAJOR_COMMIT_RE = /^[a-z]+(\([^)]*\))?!:/m;
const FEAT_COMMIT_RE = /^feat(\([^)]*\))?:/m;

export function computeNextVersion({ lastTag, subjects, bodies }) {
  let bump = 'patch';
  if (MAJOR_COMMIT_RE.test(subjects || '') || (bodies || '').includes('BREAKING CHANGE')) {
    bump = 'major';
  } else if (FEAT_COMMIT_RE.test(subjects || '')) {
    bump = 'minor';
  }

  const raw = (lastTag || '').replace(/^v/, '');
  const match = raw.match(SEMVER_RE);
  let major = match ? Number(match[1]) : 0;
  let minor = match ? Number(match[2]) : 0;
  let patch = match ? Number(match[3]) : 0;

  if (bump === 'major') {
    major += 1;
    minor = 0;
    patch = 0;
  } else if (bump === 'minor') {
    minor += 1;
    patch = 0;
  } else {
    patch += 1;
  }

  return { version: `${major}.${minor}.${patch}`, bump };
}

function git(args, cwd) {
  return execFileSync('git', args, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
}

export function resolveNextVersionFromGit(ref = 'HEAD', cwd = process.cwd()) {
  const sha = git(['rev-parse', ref], cwd);
  let lastTag = '';
  try {
    lastTag = git(['describe', '--tags', '--abbrev=0', '--match', 'v[0-9]*.[0-9]*.[0-9]*', sha], cwd);
  } catch {
    lastTag = '';
  }

  if (lastTag) {
    const tagSha = git(['rev-list', '-n1', lastTag], cwd);
    if (tagSha === sha) {
      return {
        sha,
        lastTag,
        version: lastTag.replace(/^v/, ''),
        bump: 'none',
        skip: true,
      };
    }
  }

  const range = lastTag ? `${lastTag}..${sha}` : sha;
  const subjects = git(['log', '--format=%s', range], cwd);
  const bodies = git(['log', '--format=%b', range], cwd);
  const { version, bump } = computeNextVersion({ lastTag, subjects, bodies });
  return { sha, lastTag, version, bump, skip: false };
}

export function stampCargoToml(content, version) {
  let inPackage = false;
  let replaced = false;
  const lines = content.split(/\r?\n/);
  const updated = lines.map((line) => {
    const trimmed = line.trim();
    if (trimmed.startsWith('[')) {
      inPackage = trimmed === '[package]';
    } else if (inPackage && !replaced && /^version\s*=\s*"[^"]*"/.test(trimmed)) {
      replaced = true;
      return line.replace(/version\s*=\s*"[^"]*"/, `version = "${version}"`);
    }
    return line;
  });
  if (!replaced) {
    throw new Error('Could not find version field under [package] in Cargo.toml');
  }
  return updated.join('\n');
}

export function stampVersionFiles(version, rootDir = process.cwd()) {
  if (!SEMVER_RE.test(version)) {
    throw new Error(`Invalid semver version: ${version}`);
  }

  const pkgPath = path.join(rootDir, 'package.json');
  const pkg = JSON.parse(fs.readFileSync(pkgPath, 'utf8'));
  pkg.version = version;
  fs.writeFileSync(pkgPath, `${JSON.stringify(pkg, null, 2)}\n`, 'utf8');

  const tauriPath = path.join(rootDir, 'src-tauri', 'tauri.conf.json');
  const tauriConf = JSON.parse(fs.readFileSync(tauriPath, 'utf8'));
  tauriConf.version = version;
  fs.writeFileSync(tauriPath, `${JSON.stringify(tauriConf, null, 2)}\n`, 'utf8');

  const cargoPath = path.join(rootDir, 'src-tauri', 'Cargo.toml');
  const cargoRaw = fs.readFileSync(cargoPath, 'utf8');
  fs.writeFileSync(cargoPath, stampCargoToml(cargoRaw, version), 'utf8');

  return [pkgPath, tauriPath, cargoPath];
}

export function verifyReleaseAssets(version, assetsDir) {
  if (!SEMVER_RE.test(version)) {
    throw new Error(`Invalid semver version: ${version}`);
  }
  if (!fs.existsSync(assetsDir)) {
    throw new Error(`Assets directory does not exist: ${assetsDir}`);
  }
  const entries = fs.readdirSync(assetsDir);
  const installers = entries.filter(
    (name) => name.endsWith('.exe') || name.endsWith('.deb') || name.endsWith('.rpm'),
  );
  if (installers.length === 0) {
    throw new Error(`No .exe, .deb, or .rpm installer assets found in ${assetsDir}`);
  }
  const hasExe = installers.some((name) => name.endsWith('.exe'));
  const hasDeb = installers.some((name) => name.endsWith('.deb'));
  const hasRpm = installers.some((name) => name.endsWith('.rpm'));
  if (!hasExe || !hasDeb || !hasRpm) {
    throw new Error(
      `Expected .exe, .deb, and .rpm installers in ${assetsDir}, found: ${installers.join(', ')}`,
    );
  }
  const escaped = version.replace(/\./g, '\\.');
  const markerRe = new RegExp(`[_-]${escaped}[_.-]`);
  const mismatched = installers.filter((name) => !markerRe.test(name));
  if (mismatched.length > 0) {
    throw new Error(
      `Installer version mismatch for release v${version} (expected version '${version}' in filename): ${mismatched.join(', ')}`,
    );
  }
  return installers;
}

function main() {
  const [, , cmd, ...rest] = process.argv;
  if (cmd === 'next') {
    const githubOutput = rest.includes('--github-output');
    const ref = rest.find((a) => !a.startsWith('--')) || 'HEAD';
    const info = resolveNextVersionFromGit(ref);
    if (githubOutput && process.env.GITHUB_OUTPUT) {
      fs.appendFileSync(
        process.env.GITHUB_OUTPUT,
        `version=${info.version}\nskip=${info.skip}\nlast=${info.lastTag || 'none'}\nbump=${info.bump}\n`,
      );
      console.log(`last=${info.lastTag || 'none'} bump=${info.bump} -> v${info.version} (skip=${info.skip})`);
    } else {
      console.log(info.version);
    }
    return;
  }

  if (cmd === 'stamp') {
    const version = rest[0];
    if (!version) throw new Error('Usage: node scripts/version.mjs stamp <version>');
    const rootIdx = rest.indexOf('--root');
    const rootDir = rootIdx >= 0 ? rest[rootIdx + 1] : process.cwd();
    const files = stampVersionFiles(version, rootDir);
    console.log(`Stamped version ${version} into ${files.map((f) => path.relative(rootDir, f)).join(', ')}`);
    return;
  }

  if (cmd === 'stamp-next') {
    const ref = rest.find((a) => !a.startsWith('--')) || 'HEAD';
    const info = resolveNextVersionFromGit(ref);
    const files = stampVersionFiles(info.version);
    console.log(
      `Resolved v${info.version} (last=${info.lastTag || 'none'}, bump=${info.bump}) and stamped ${files.length} files`,
    );
    return;
  }

  if (cmd === 'verify-assets') {
    const [version, assetsDir] = rest;
    if (!version || !assetsDir) {
      throw new Error('Usage: node scripts/version.mjs verify-assets <version> <dir>');
    }
    const verified = verifyReleaseAssets(version, assetsDir);
    console.log(`Verified ${verified.length} installer asset(s) for v${version}: ${verified.join(', ')}`);
    return;
  }

  throw new Error('Usage: node scripts/version.mjs <next|stamp|stamp-next|verify-assets> ...');
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main();
}
