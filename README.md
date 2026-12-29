# ShareFlow

Send files, folders and text directly from one computer to another. No internet connection, no
account, no cloud: the two computers talk to each other over your local network, Wi-Fi Direct or
Bluetooth, and everything is encrypted.

![The start screen of ShareFlow](docs/images/home.png)

## Download

For Windows 10 and 11 (64-bit), version 1.1.0:

| File | What it is |
|---|---|
| [ShareFlow_1.1.0_x64-setup.exe](releases/ShareFlow_1.1.0_x64-setup.exe?raw=true) | **Setup file, recommended.** Installs for the current user, no administrator needed |
| [ShareFlow_1.1.0_x64-portable.exe](releases/ShareFlow_1.1.0_x64-portable.exe?raw=true) | Runs without installing. Needs [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/), which Windows 11 already has |

Both computers need ShareFlow, preferably in the same version.

- **"Windows protected your PC":** the files are not signed, so Windows does not know the
  publisher. Choose *More info*, then *Run anyway*, if you downloaded them from this page.
- **Firewall question:** Windows asks the first time you send. Allow the kind of network you use;
  this needs an administrator. Without it other computers cannot reach the sender.

## How to use it

1. On the first computer choose **SEND**, add files, folders or text, and choose **Get share code**.
2. On the second computer choose **RECEIVE** and enter the six digits.
3. The sender confirms the receiver. Both screens show the same four verification digits.
4. The receiver looks at the list, picks a folder and accepts.

![The share code on the sending computer](docs/images/share-code.png)

If the receiver cannot find the sender, open *Can't find the sender?* and type the address shown
below the code.

## Features

- Files, folders and text, up to 20 GB and 5,000 files per transfer
- Pairing with a six-digit code; the sender and the receiver both have to agree
- TLS 1.3 encryption, and a SHA-256 checksum for every file
- Continues by itself after an interruption of up to 2 minutes, while both apps stay open
- Existing files are never replaced without asking
- History, settings, light and dark theme

## Connection methods

| Method | Windows 10/11 | Linux | macOS | When to use it |
|---|---|---|---|---|
| Local network (Wi-Fi or cable) | Yes | Build it yourself | Build it yourself | The normal way, and the default |
| Wi-Fi Direct | Yes, between two Windows computers | No | No | Without a shared network. No hotspot needed |
| Bluetooth | Yes | Build it yourself | No | Small files. Pair the computers in the system settings first |

Choose the method in **Settings** on both computers. There are no ready-made downloads for Linux
and macOS: the code for them exists, but the app has not been run there yet.
[docs/TESTING.md](docs/TESTING.md) says exactly what was tested, and
[docs/LIMITATIONS.md](docs/LIMITATIONS.md) lists the known limits.

## Build it yourself

You need Node.js 22 or newer, Rust 1.90 or newer and the system tools listed in
[docs/BUILDING.md](docs/BUILDING.md).

```sh
npm install
npm run tauri dev      # run the app
npm test               # interface tests
npm run tauri build    # installers for the current system
```

Engine tests, including real transfers: `cargo test` in `src-tauri`.

ShareFlow is built with [Tauri 2](https://tauri.app): the engine in Rust, the interface in React
and TypeScript.

| Document | Content |
|---|---|
| [docs/PROTOCOL.md](docs/PROTOCOL.md) | Protocol and security design |
| [docs/BUILDING.md](docs/BUILDING.md) | Building and packaging per platform |
| [docs/TESTING.md](docs/TESTING.md) | Tests, scenarios and results |
| [docs/LIMITATIONS.md](docs/LIMITATIONS.md) | Known limits and open work |
| [.claude/ARCHITECTURE.md](.claude/ARCHITECTURE.md) | Code structure |
