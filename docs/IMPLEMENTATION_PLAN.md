# Implementation plan

| Phase | Content | Proof that it works |
|---|---|---|
| 1. Foundation | Tauri 2, React, TypeScript, Tailwind, themes, navigation | Frontend tests, app starts |
| 2. Transfer engine | Frames, manifest, staged writes, SHA-256, TCP | Rust integration tests over real sockets |
| 3. Pairing | mDNS, SPAKE2 in TLS 1.3, expiry, attempt limit | Unit tests, wrong-code and expired-code tests |
| 4. Sharing | Folders, text, archives, cancel, resume | Integration tests that cut the connection |
| 5. Hardening | Hostile paths, hostile frames, memory | Negative tests, transfer near the size limit |
| 6. Bluetooth and Wi-Fi Direct | Windows and Linux adapters, capability detection | Transfers between two computers, done by the user on Windows |
| 7. Packaging | NSIS, MSI, DEB, RPM, AppImage, DMG | Windows built here; others built on their own system |
| 8. Final QA | Two real application instances, documentation | See `TESTING.md` |

## Main decisions

- **The engine does not know Tauri.** It takes a stream and an event callback, so tests and
  the command-line peer run the same code as the app.
- **Transports only produce byte streams.** TLS, pairing and transfer sit above them, so
  Bluetooth has the same security as Wi-Fi.
- **The backend owns the state.** It sends complete session snapshots; the interface only
  draws them and cannot show progress that did not happen.
- **Files appear only when everything is verified.**
