# Testing

Results of 29 December 2026, version 1.1.0, on one Windows 11 computer (Intel Wi-Fi AX201) and
Ubuntu 24.04 in WSL on the same computer.

## Automated tests

| Tests | Command | Result |
|---|---|---|
| Interface (43) | `npm test` | Pass |
| Engine units (42): codes, expiry, attempts, pairing, relay in the middle, hostile paths, frames and manifests, checksums, placing and rollback, settings, history | `cargo test --lib` | Pass on Windows and Linux |
| Transfers over real sockets (13): files, folders, text, conflicts, wrong and expired codes, declining, cancelling, interruption and resume, changed files, garbage connections, unusable destination, falling back to the local network | `cargo test --test transfer` | Pass on Windows and Linux |
| Two real copies of the app (Windows) | `node tests/e2e/two-instances.mjs` | Pass |
| Every screen of the app (Windows) | `node tests/e2e/ui-smoke.mjs` | Pass |
| BlueZ adapter | `cargo test --no-default-features --features bluez --lib` on Linux | Compiles, unit tests pass; no Bluetooth transfer |

The Linux results are from before version 1.1.0: later changes, such as the limit of 20 GB
instead of 500 MB, were tested on Windows only.

The two-copy test operates the real interface of the release build: discovery by mDNS, a wrong
code, equal verification digits, a folder with an empty folder, a file and a text, a large
file, refusal above the limit, and history. With a file one byte below 20 GB the transfer took
187 seconds on one SSD, with equal checksums and a peak memory of 40 MB for the Rust process.
Both copies ran on one computer, so this says nothing about the speed of a network.

The smoke test opens every screen in the dark theme, the light theme and the smallest window,
and checks that nothing is cut off and every control has a name. It changes most settings (not
the download folder or the connection method), lets a code expire, declines on both sides,
handles an existing file, and closes the receiver in the middle of a transfer. Files are added
with the event that a drag and drop produces; the system's file dialogs and the *Open folder*
button are not operated.

## Scenarios

| # | Scenario | Status |
|---|---|---|
| 1 | Windows to Windows, local network | Pass between two computers, reported by the user |
| 2 | Windows and Linux | Linux to Windows passed with the test peer (60 MB folder, typed address, foreign characters, a name Windows forbids). Windows to Linux not tested |
| 3 | Windows and macOS | Not tested, no Mac |
| 4 | Linux and macOS | Not tested, no Mac |
| 5 | Folder with subfolders, empty files and folders | Pass |
| 6 | Near the 20 GB limit, and above it | Pass |
| 7 | Connection lost and resumed | Pass, by cutting the TCP connection in a test |
| 8 | Wrong, expired and locked codes | Pass |
| 9 | Bluetooth | Pass between two computers, reported by the user |
| 10 | Wi-Fi Direct | Pass between two computers, reported by the user; the log of the sender shows the direct link |

## Installers

| Package | Built | Tested |
|---|---|---|
| Windows NSIS | Yes, unsigned | Installed silently, two-copy test passed on the installed app, uninstalled; no program folder, registry entry or shortcut was left |
| Windows MSI | Yes, unsigned | Unpacked, holds the same program; not installed, needs an administrator |
| Linux DEB, RPM, AppImage | No | No |
| macOS app, DMG | No | No |

## Test on two computers

1. Install ShareFlow on both and connect them to the same network.
2. If Windows asks about the firewall on the sender, allow the kind of network in use.
3. Send a folder in each direction. Compare the four verification digits.
4. During a large transfer switch Wi-Fi off for 20 seconds and on again. It should continue.
5. Bluetooth: pair both in the system settings, choose Bluetooth in the ShareFlow settings on
   both, send a small file.
6. Wi-Fi Direct: the same with Wi-Fi Direct, both on Windows and not on a shared network.

A computer without the app can be replaced by the test peer, see `src-tauri/examples/peer.rs`.
