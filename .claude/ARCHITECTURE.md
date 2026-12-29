# Architecture

ShareFlow is a Tauri 2 app: a Rust backend (`src-tauri/`) that does all the work, and a React
interface (`src/`) that draws the state the backend reports.

```text
React page -> services/*.ts -> Tauri command -> app.rs -> transfer/session.rs
     ^                                                         |
     +------------- event "session-update" (full snapshot) ----+

session -> sender / receiver -> channel (frames) -> pairing (SPAKE2) -> TLS 1.3 -> transport stream
```

Entry points: `src-tauri/src/main.rs` (program), `src/main.tsx` (interface),
`src-tauri/examples/peer.rs` (test peer without a window).

## Backend: `src-tauri/src/`

| Path | Purpose |
|---|---|
| `lib.rs` | Module list; `desktop` parts are behind the `desktop` feature |
| `desktop.rs` | Starts Tauri, registers commands, forwards session updates and notifications |
| `app.rs` | Application state: the one active session, settings, history. No Tauri types |
| `commands/` | Thin Tauri commands |
| `error.rs` | `Error`, `ErrorCode` and the texts shown to the user |
| `model.rs` | Types shared with the interface; the 20 GB limit |
| `logging.rs` | Central logging: one file per day, kept a week; level with `SHAREFLOW_LOG` |
| `database/` | SQLite: settings and history |
| `power.rs` | Keeps Windows awake while content is read or transferred |
| `security/code.rs` | Codes, expiry, attempt limit |
| `security/pairing.rs` | SPAKE2, key schedule, resume proofs |
| `security/tls.rs` | Per-session certificate, TLS 1.3 |
| `filesystem/selection.rs` | Reads what the user selected |
| `filesystem/safe_path.rs` | Turns remote paths into safe local ones |
| `filesystem/staging.rs` | Staging folders, placing with rollback, cleanup |
| `transfer/frame.rs`, `channel.rs` | Frame format; reader and writer tasks, pings, close |
| `transfer/manifest.rs`, `checksum.rs`, `progress.rs` | Offer, SHA-256, speed and remaining time |
| `transfer/session.rs` | Session handle and snapshot, user actions |
| `transfer/sender.rs`, `receiver.rs` | The two sides, including resume |
| `networking/transport.rs` | `Transport` trait: a transport only yields byte streams |
| `networking/manager.rs` | Chooses and combines transports, reports capability |
| `networking/wifi.rs`, `discovery.rs` | TCP on the local network; mDNS |
| `networking/bluetooth/` | RFCOMM: `windows.rs` (WinRT), `bluez.rs` (feature `bluez`) |
| `networking/wifi_direct/` | `windows.rs` (WinRT); unsupported elsewhere |

Other: `tauri.conf.json` (+ `tauri.linux.conf.json`) packaging and CSP, `capabilities/`
permissions of the window, `Info.plist` macOS permissions, `tests/transfer.rs` engine tests
over real sockets.

## Interface: `src/`

| Path | Purpose |
|---|---|
| `App.tsx` | Navigation, theme, active session |
| `pages/` | Home, Send, Receive, History, Settings |
| `components/` | Parts of the pages |
| `hooks/` | Session, settings, transports, drag and drop, countdown |
| `services/` | The only callers of Tauri |
| `types/index.ts` | The contract with `model.rs`; change both together |
| `utils/` | Formatting, error texts, selection rules |
| `test/` | Tauri mock for tests |

## Elsewhere

- `tests/e2e/`: `instance.mjs` operates a real copy of the app (Windows); `two-instances.mjs`
  tests transfers with it, `ui-smoke.mjs` every screen.
- `.github/workflows/build.yml`: tests and unsigned installers on three systems.
- `docs/`: protocol, building, testing, limitations, plan; `images/` for the README.
- `releases/`: the current Windows programs for download, one version only.
