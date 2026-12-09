# Desktop app (Linux)

The desktop app (`desktop/`, 0.22.0) opens your Deplex server's own interface in a window, so it has the same
features as the browser: home rows, libraries, search, people, photos, Radiopaja, live TV, settings and
administration. The difference is playback: videos play in **mpv**, which plays files as they are (4K HEVC, HDR10,
Dolby Vision, TrueHD, DTS, every subtitle format) without the server converting them. Your position is saved when
you close mpv, as in the browser.

The app is a small [Tauri](https://tauri.app) shell (Rust, the system's WebKitGTK). It is the same version as your
server's interface, because the interface comes from the server.

## Installing

Download from the project's GitHub Releases:

| File | For | Install |
|---|---|---|
| `deplex-desktop-<version>-amd64.deb` | Debian, Ubuntu, Linux Mint, Pop!_OS | `sudo apt install ./deplex-desktop-<version>-amd64.deb` (installs mpv too) |
| `deplex-desktop-<version>-x86_64.AppImage` | Other distributions | `chmod +x deplex-desktop-*.AppImage`, then run it. Install mpv with your package manager (`sudo dnf install mpv`, `sudo pacman -S mpv`). |

Check a download against `SHA256SUMS` in the release: `sha256sum -c --ignore-missing SHA256SUMS`.

At first start the app asks for your **server address**, the same one you open Deplex with in a browser
(`https://media.example.org`). It checks that a Deplex server answers there. **Deplex → Change server** in the menu
asks again.

Sign in as in the browser. Passkeys do not work in the desktop app (WebKitGTK has no WebAuthn); use your password or
your single sign-on.

## Playing videos

Pressing play opens mpv in its own window. Useful mpv keys: **Space** pause, **←/→** 5 s, **↑/↓** 1 min, **f** full
screen, **#** audio track, **j** subtitles, **q** close (the position is saved). The Deplex window shows *Playing in
the mpv window* with **Stop playback** and **Play in this window**.

- **At home** the file is played directly: nothing is converted on the server.
- **Away from home** the quality settings apply as in the browser (1080p at 8 Mbit/s by default), so the server
  converts the picture. Choose *Original* in **Settings → Media player** if your connection is fast enough.
- **Settings → Media player → Video player** switches between mpv and *This window* (playback inside the app, like a
  browser). Without mpv installed, the app plays in its window.

## Security

- The server's pages can use only three app commands: start mpv, read its position, stop it. They accept only
  addresses of the same server (http or https), so a page cannot make mpv open other sites or local files, and mpv
  gets no options from the page.
- The start page (server address) is part of the app. The server's pages cannot read or change the address.
- Single sign-on works: the provider's sign-in page opens in the app window and returns to Deplex.

## Building

```sh
sudo apt install libwebkit2gtk-4.1-dev librsvg2-dev libayatana-appindicator3-dev libssl-dev patchelf file
cd desktop
cargo test
npx @tauri-apps/cli@2 build --bundles deb,appimage
```

The packages are in `desktop/target/release/bundle/`. The end-to-end test (`tools/testi/tyopoyta_e2e.py`) runs the
real app with WebKitWebDriver (`webkit2gtk-driver`) and `tauri-driver` against the test environment, with an mpv
stand-in.
