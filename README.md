# Vado

One mouse and one keyboard, connected to a Windows PC, for that PC and for a Linux computer or a Steam Deck in desktop mode. Move the cursor past the edge of the screen and it goes on over there, with the keyboard, as if it were a second monitor.

- Over the network, or over Bluetooth when there is none.
- Encrypted, and only between computers that were linked with six digits on both screens.
- On Linux it makes a virtual mouse and keyboard, so it works on Wayland and X11 and nobody has to give permission each time.

Text, images and files that you copy on one computer can be pasted on the other one. It does not move windows or sound.

## Use

1. Install Vado on Windows, and run the AppImage on Linux.
2. Choose **Link a computer** on both, pick the Linux one on the PC, and check that the number is the same.
3. Say on which side of your PC the other screen is. Keep pushing against the edge for a moment to go over; how much can be changed. **Ctrl + Alt + J** also goes there and back.

Letters follow the keyboard layout chosen on Linux, so use the one that your keyboard has.

Linux has to allow virtual devices (`/dev/uinput`). SteamOS already does for Steam's controllers; elsewhere, Vado shows a button that adds a udev rule, once.

## Good to know

- The cursor disappears on the computer where it is not. On Linux it waits at the right side, where the tip can still be seen, so that whoever uses that computer by hand finds it.
- What you copy goes with the cursor: text without its format, and images, up to 16 MB over the network and 512 KB over Bluetooth. What a password manager marks as private on Windows is not sent; Linux has no such mark. It can be turned off on the PC.
- Copied files and folders go too, but only over the network: up to 2 GB and 10,000 files each time. They start when the cursor goes over, and Vado tells when the ones that take long can be pasted. Cutting them is the same as copying: the original stays.
- Bluetooth is only used when the network does not answer. For that, press **Prepare Bluetooth** on the PC once.
- Update both computers: with different versions they still connect, but maybe without the clipboard or files.
- When something fails, `vado.log` says why, and `vado.old.log` is the one from the time before. They are in `%LOCALAPPDATA%\io.github.aidem12.vado\vado` on Windows and in `~/.local/share/io.github.aidem12.vado/vado` on Linux. **Do not share `device.key`**, which is next to them.

## Build

Windows: Node, Rust and the Visual Studio build tools. `npm ci`, then `npx tauri build`.

Linux, from any system with Docker:

    docker build -t vado-linux -f tools/linux.Dockerfile tools
    docker run --rm -v "$PWD:/source:ro" -v "$PWD/out:/out" vado-linux bash /source/tools/linux.sh build

Tests: `cargo test` in `src-tauri`. The ones that use the real mouse of Windows or the real devices of Linux only run with `-- --ignored`; see `tests/capture.rs` and `tests/hands.rs`. How it works: [docs/protocol.md](docs/protocol.md).

## Where things are

| | |
|---|---|
| `src/` | The window, with Preact. Its texts, in English and Spanish, are in `i18n.ts` |
| `src-tauri/src/border.rs` | When the cursor goes over and comes back |
| `src-tauri/src/capture.rs`, `hands.rs` | The real mouse and keyboard of Windows, and the virtual ones of Linux |
| `src-tauri/src/session.rs`, `clipboard.rs`, `files.rs` | What travels while both are connected |
| `src-tauri/src/network.rs`, `bluetooth.rs`, `tls.rs` | How they find each other and connect |
| `src-tauri/src/linking.rs`, `pairing.rs`, `identity.rs` | Linking with six digits |
| `docs/protocol.md` | The protocol |

## License

BSD-3-Clause. See [LICENSE](LICENSE).
