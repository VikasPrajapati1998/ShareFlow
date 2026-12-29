# Building and packaging

Installers must be built on the system they are for. Everywhere: Node.js 22 or newer,
Rust 1.90 or newer, then:

```sh
npm install
npm run tauri build
```

Results are in `src-tauri/target/release/bundle/`. The first build downloads the installer tools
(WiX and NSIS on Windows) from GitHub into `src-tauri/target/.tauri/`. If that times out, run it
again, or build only the setup file with `npm run tauri build -- --bundles nsis`. `cargo clean`
deletes the tools.

## Releasing a version

1. Set the version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`, and
   in `src/test/tauriMock.ts` and `src/App.test.tsx`.
2. Build, then replace the files in `releases/`: `nsis/ShareFlow_<version>_x64-setup.exe` under
   its own name and `target/release/shareflow.exe` as `ShareFlow_<version>_x64-portable.exe`.
3. Change the version and the links in `README.md`.

## Windows 10 and 11

- Visual Studio Build Tools with *Desktop development with C++* and a Windows SDK.
- WebView2, which is part of Windows 11 and current Windows 10. The installer downloads it
  if it is missing, which is the only step that needs internet.
- Output: `nsis/*-setup.exe` (installs for the current user, no administrator needed),
  `msi/*.msi` (installs for all users), and `target/release/shareflow.exe`.
- Firewall: on first sending Windows asks whether ShareFlow may receive connections. Allow it for
  the kind of network in use, which needs an administrator. A sender that is not allowed cannot
  be reached. The installed program and `shareflow.exe` elsewhere are asked about separately.
- Signing: without a code signing certificate SmartScreen warns about an unknown publisher.
  Set `bundle.windows.certificateThumbprint`, `digestAlgorithm` and `timestampUrl` in
  `tauri.conf.json`, or a `signCommand` for cloud signing.

## Linux

On Ubuntu 22.04 or newer:

```sh
sudo apt install build-essential curl file pkg-config libssl-dev \
  libwebkit2gtk-4.1-dev librsvg2-dev libayatana-appindicator3-dev libxdo-dev libdbus-1-dev
```

- Output: `deb/`, `appimage/`, `rpm/`. Build on the oldest distribution you want to support,
  because the result needs at least that version of glibc.
- `tauri.linux.conf.json` turns on the `bluez` feature. It needs `libdbus-1-dev` to build,
  and the `bluez` service and permission to use the system D-Bus at run time.
- Firewall: allow UDP 5353 (discovery) and incoming TCP for the app. The TCP port is random.
- Packages can be signed with GPG; AppImage and RPM signing are configured by environment
  variables, see the Tauri documentation.

## macOS 11 or newer

- Xcode command line tools: `xcode-select --install`.
- Output: `macos/ShareFlow.app` and `dmg/*.dmg`. For both processor types:
  `rustup target add x86_64-apple-darwin aarch64-apple-darwin` and
  `npm run tauri build -- --target universal-apple-darwin`.
- Signing: other people can only open the app without warnings if it is signed with a
  *Developer ID Application* certificate and notarized. Set `APPLE_SIGNING_IDENTITY`,
  `APPLE_ID`, `APPLE_PASSWORD` (an app-specific password) and `APPLE_TEAM_ID`.
- Permissions: `Info.plist` declares local network use and the Bonjour service, which macOS
  asks the user about. There is no Bluetooth permission, because the macOS build has no
  Bluetooth adapter; adding one requires `NSBluetoothAlwaysUsageDescription`.

## Bluetooth permissions

| System | Requirement |
|---|---|
| Windows | None for desktop apps. The computers must be paired in Settings first. |
| Linux | BlueZ running and the user allowed to use it, which is the default on desktops. Pair first. |
| macOS | Not applicable yet. |
