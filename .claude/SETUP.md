# Setup

Needs Node.js 22+, Rust 1.90+ and the system libraries in `docs/BUILDING.md`.

| Task | Command |
|---|---|
| Install | `npm install` |
| Run | `npm run tauri dev` |
| Interface tests | `npm test` |
| Engine tests | `cd src-tauri && cargo test` |
| Engine only, no GUI libraries | `cargo test --no-default-features --lib --test transfer` |
| Two real copies (Windows, after a build) | `node tests/e2e/two-instances.mjs` |
| The same with 20 GB (needs 40 GB free in `TEMP`) | `node tests/e2e/two-instances.mjs <app.exe> <screenshots> 20480` |
| Every screen (Windows, after a build) | `node tests/e2e/ui-smoke.mjs` |
| Installers | `npm run tauri build` |

Environment variables, all optional: `SHAREFLOW_LOG` (log filter, for example `debug`) and
`SHAREFLOW_DATA_DIR` (other data folder, used to run two copies on one computer).

No configuration, server or account is needed.
