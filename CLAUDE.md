# xgpu-desktop

XGPU Desktop is a Tauri v2 application for Windows and Linux with a system tray. It runs
`xgpu-agent` natively (without Docker) on a user's machine, plus an optional Docker mode. The UI
is React 18 + Vite in `src/`. The core is Rust in `src-tauri/src/`; README "Architecture" lists
each module.

## Rules

1. **Rust owns the system.** Starting processes, the file system, downloads, GPU detection and
   config all live in Rust (`process_manager.rs`, `release_sync.rs`, `preflight.rs`,
   `config_store.rs`). The UI calls Tauri commands and never shells out. Expose a new command in
   `lib.rs` and give it the narrowest Tauri capability (`src-tauri/capabilities/`).
2. **Never run an unverified binary.** Agent downloads and self-updates come only from the GitHub
   releases of `TBS093A/xgpu-agent` and `TBS093A/xgpu-desktop`, and their SHA-256 is checked
   before use. Never add a path that skips the check or accepts another source.
3. **Never kill running GPU work by accident.** Closing the window minimises to the tray. Stopping
   the agent is an explicit user action.
4. **Secrets.** The node token lives only in the config store. It is never logged (the agent log
   ring buffer is shown in the UI) and never passed on a command line that other users can read.
5. **The design system is a copy.** `src/styles/design` comes from xgpu-frontend
   (`npm run sync:design`, and CI warns on drift with `check:design`). Change it in the frontend
   first, then sync it here.
6. **Platform code is explicit.** Windows-only code (`CREATE_NO_WINDOW`, `.exe` names) sits behind
   `cfg(windows)`. Any change to process handling must be checked on both platforms; CI builds
   both bundles.
7. **Tests.** Every Rust module with logic has `#[cfg(test)]` unit tests: parsing, version
   comparison, checksum verification, config migration. Release versioning has
   `scripts/version.test.mjs`.

## Commands

```bash
npm install
npm run tauri dev                     # app with hot reload
npm run build                         # the Vite build CI runs
node --test scripts/version.test.mjs
cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
npm run sync:design                   # pull the design system from ../xgpu-frontend
```

On Linux, the Tauri build needs the WebKitGTK 4.1 development packages (see
`.github/workflows/pre-merge.yml` for the list).

## Workflow

- `ci-gate.py`, `build-pr-comment.py` and `ci-shared.py` come from
  [TBS093A/xgpu-ci](https://github.com/TBS093A/xgpu-ci), pinned in `.github/ci-shared.lock`.
  Never edit them here: the `shared-ci` check fails on that. Change them in xgpu-ci, then run
  `python3 ci-shared.py update <commit>`. This repository's rows of the PR comment table are in
  `.github/ci-gates.json`.
- Branch from `develop` (`feat/…`, `fix/…`, `chore/…`). PRs target `develop`, and commits follow
  Conventional Commits, which drive the release version (`scripts/version.mjs`).
- `pre-merge` is the gate. It runs CI policy, gitleaks, Trivy fs, the Vite build and version tests,
  then on Windows and Linux: rustfmt, `cargo test`, clippy with `-D warnings` (fix the lint, or
  `#[allow]` it at the item with a comment saying why) and the Tauri bundle.
- The PR description says what changed and why it was done this way. `/review` runs the
  `reviewer` subagent on the diff.
