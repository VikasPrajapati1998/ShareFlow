# Limits and continuation checklist

## Known limits

- Wi-Fi Direct depends on the Wi-Fi adapters and has been tested with one pair of computers. It
  needs no hotspot and no shared network. If the direct link fails and both computers share a
  network, the app continues over that network.
- Bluetooth needs both computers to be paired in the system settings first, and is slow:
  roughly 1 to 2 Mbit/s, so 1 GB takes one to two hours or more. It does not suit large files.
- Bluetooth is not available on macOS. Wi-Fi Direct is only available on Windows.
- Networks that isolate their devices (guest and hotel Wi-Fi) prevent local transfers. Networks
  that only block mDNS work with the typed address.
- The sender must be reachable, so its firewall has to allow ShareFlow. Windows asks once per
  program location, and only an administrator can allow it. A receiver without the permission
  may not find the sender by itself, but can type the address, which needs no permission.
- Resuming needs both apps to stay open, and works for 2 minutes after the interruption. After
  that, or when an app was closed, partial data is deleted and the transfer starts again.
- FAT32 drives cannot store files of 4 GB or more. The app checks this before the transfer; the
  check has not been tried on a real FAT32 drive.
- Sleep: Windows is kept awake during a transfer, Linux and macOS are not. Closing the lid still
  interrupts it.
- Symbolic links are not sent. File permissions and modification times are not kept.
- At most 5,000 files per transfer.
- An attacker on the network has 5 guesses in 1,000,000 per code, and the sender must still
  confirm the device. Comparing the four verification digits closes that gap.
- The installers are not signed, so Windows shows a warning about an unknown publisher.

## Continuation checklist

- [x] Transfer between two physical computers on a local network (reported by the user)
- [ ] Transfer from Windows to Linux
- [ ] Resume after an app was closed or restarted, if it is wanted
- [x] Bluetooth between two computers (reported by the user)
- [ ] Bluetooth between Windows and Linux
- [x] Wi-Fi Direct between two Windows computers (reported by the user)
- [ ] Build and test on Linux (DEB, RPM, AppImage)
- [ ] Build and test on macOS (app, DMG); the code has never been compiled there
- [ ] Install the MSI as an administrator
- [ ] Test on Windows 10
- [ ] Code signing for Windows, notarization for macOS
- [ ] Bluetooth adapter for macOS, if it is wanted

`.github/workflows/build.yml` can build all systems once the project is on GitHub. It has not run yet.
