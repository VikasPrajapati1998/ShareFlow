# ShareFlow project knowledge

Read `ARCHITECTURE.md` for the structure, `SETUP.md` for commands, `docs/PROTOCOL.md` before
touching `security/` or `transfer/`.

## Rules of this code base

- The engine never depends on Tauri; it must build with `--no-default-features`.
- A transport only yields byte streams. Security and transfer logic never go into a transport.
- The backend owns state and sends whole snapshots; the interface never estimates progress.
- Everything from the other device is hostile: names go through `safe_path.rs`, sizes are
  checked against the manifest, unexpected frames end the session.
- File names are not disclosed before the sender confirms; content is not sent before the
  receiver approves.
- Files appear in the destination only after all checksums match. Never overwrite unasked.
- Never log codes, keys or text content.
- An unsupported transport says so and why. Do not fake capability.
- The limit is 20 GB (20 x 1024^3 bytes, `HARD_MAX_BYTES`); both sides enforce it. The user
  raised it from 500 MB on 29 December 2026. Never hold a whole file in memory.
- `src/types/index.ts` and `src-tauri/src/model.rs` must change together.
- A change to frames or pairing needs a new `PROTOCOL_VERSION`.

## Decisions

- The Windows programs of the current version are kept in `releases/` for download from GitHub,
  with the version in their names. Older versions are deleted (user, 29 December 2026).
- Encryption uses rustls with aws-lc-rs, not ring, because ring's provider is deprecated.
- The code is not in the mDNS record, not even hashed: a million values are searched at once.
- BlueZ support is a Cargo feature so that the engine builds on Linux without D-Bus.
