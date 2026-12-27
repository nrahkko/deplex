# Desktop app (Linux, macOS, Windows)

The desktop app (`desktop/`; Linux since 0.22.0, macOS and Windows since 0.24.0) opens your Deplex server's own interface in a window, so it has the same
features as the browser: home rows, libraries, search, people, photos, Radiopaja, live TV, settings and
administration. The difference is playback: videos play in **mpv**, which plays files as they are (4K HEVC, HDR10,
Dolby Vision, TrueHD, DTS, every subtitle format) without the server converting them. Your position is saved when
you close mpv, as in the browser.

The app is a small [Tauri](https://tauri.app) shell (Rust and the system's web view: WebKitGTK on Linux, WKWebView on
macOS, WebView2 on Windows). It is the same version as your server's interface, because the interface comes from the
server.

## Installing

Download from the project's GitHub Releases:

| File | For | Install |
|---|---|---|
| `deplex-desktop-<version>-amd64.deb` | Debian, Ubuntu, Linux Mint, Pop!_OS | `sudo apt install ./deplex-desktop-<version>-amd64.deb` (installs mpv too) |
| `deplex-desktop-<version>-x86_64.AppImage` | Other distributions | `chmod +x deplex-desktop-*.AppImage`, then run it. Install mpv with your package manager (`sudo dnf install mpv`, `sudo pacman -S mpv`): it brings libmpv too. |
| `deplex-desktop-<version>-arm64.deb`, `-aarch64.AppImage` | 64-bit ARM Linux (0.40.0): Raspberry Pi 4 and 5 with a 64-bit system, ARM laptops | As above. |
| `deplex-desktop-<version>-x86_64.flatpak`, `-aarch64.flatpak` | Any distribution with Flatpak (0.40.0): Fedora, openSUSE, Arch, Steam Deck | Best from the [Deplex Flatpak repository](https://nrahkko.github.io/deplex/) (0.40.1): `flatpak install --user https://nrahkko.github.io/deplex/io.github.nrahkko.deplex.desktop.flatpakref`, after which the app updates with `flatpak update` and in software centres. The `.flatpak` file installs with `flatpak install --user ./deplex-desktop-<version>-x86_64.flatpak` and, from 0.40.1, updates from the same repository. The GNOME runtime comes from Flathub. Includes libmpv for *In this window (mpv)*; no separate mpv window. |

| `deplex-desktop-<version>-macos-arm64.dmg` | Macs with Apple silicon (M1 and newer) | Open the .dmg and drag Deplex to Applications (see *First start on a Mac*). |
| `deplex-desktop-<version>-macos-x64.dmg` | Intel Macs | As above. |
| `deplex-desktop-<version>-windows-x64-setup.exe` | Windows 10 and 11 (64-bit) | Run it (see *First start on Windows*). Installs for your user only, no administrator rights. |

On macOS and Windows, mpv comes inside the app (the official mpv build, version 0.42.0); you do not need to install
anything. The mpv inside the Mac app needs **macOS 15 or newer**; on an older Mac, install mpv with Homebrew
(`brew install mpv`) and the app uses that. The app looks for mpv inside itself first, then on `PATH`, Homebrew
(`/opt/homebrew/bin`, `/usr/local/bin`), MacPorts and `/Applications/mpv.app`.

Check a download against `SHA256SUMS` in the release: `sha256sum -c --ignore-missing SHA256SUMS`.

At first start the app asks for your **server address**, the same one you open Deplex with in a browser
(`https://media.example.org`). It checks that a Deplex server answers there. **Deplex → Change server** in the menu
asks again.

Sign in as in the browser. On Linux, passkeys do not work in the desktop app (WebKitGTK has no WebAuthn); use your
password or your single sign-on. On macOS and Windows, passkeys depend on the system web view and may not work either;
the password and single sign-on always do.

### First start on a Mac

The Mac app is not signed with an Apple developer certificate, so macOS stops the first start: *"Deplex" cannot be
opened because Apple cannot check it*. Close the message, then open **System Settings → Privacy & Security**, scroll
down and press **Open Anyway** next to Deplex, and confirm. This is needed once.

If macOS says Deplex *is damaged*, the download is fine; this is how newer macOS versions treat unsigned apps. Remove
the download mark once in Terminal: `xattr -dr com.apple.quarantine /Applications/Deplex.app`.

### First start on Windows

The installer is not signed, so Windows SmartScreen may warn: *Windows protected your PC*. Press **More info**, then
**Run anyway**. The app needs WebView2, which Windows 10 and 11 normally have; if it is missing, the installer
downloads it from Microsoft.

## Playing videos

### Linux: mpv in the app's own window (0.34.0)

On Linux, mpv plays **inside the Deplex window** (like Jellyfin Desktop): the app loads the system's libmpv
(`libmpv.so.2` or `.so.1`, part of the mpv package) and draws the video under the page, so the player's own controls
(seek bar, pause, audio and subtitle tracks, full screen) sit on top of the picture. Keys: **Space**/**k** pause,
**←/→** 10 s back / 30 s forward, **↑/↓** volume, **f** full screen, **m** mute, **Esc** back. The file is still played
as it is, without conversion.

- The subtitle chosen on the title's page opens in the player, also a track inside the file; without a choice, the
  profile's setting decides (0.42.3).
- **Settings → This device → Video player** chooses between *In this window (mpv)*, *Separate mpv window* and
  *Browser player*.
- If libmpv is missing, the first play asks once whether to use a separate mpv window or the browser player, and
  remembers the answer.
- If playback fails in the window, the player offers the browser player.
- On a computer without a graphics driver (software OpenGL, such as some virtual machines) mpv uses its simpler
  drawing mode. `DEPLEX_EI_UPOTUSTA=1` turns the in-window player off.

macOS and Windows still open mpv in its own window; in-window playback there is planned.

### Separate mpv window

With *Separate mpv window*, pressing play opens mpv in its own window. Useful mpv keys: **Space** pause, **←/→** 5 s, **↑/↓** 1 min, **f** full
screen, **#** audio track, **j** subtitles, **q** close (the position is saved). The Deplex window shows *Playing in
the mpv window* with **Stop playback** and **Play in this window**. The subtitle chosen on the title's page is on when
the window opens (0.42.3).

- **At home** the file is played directly: nothing is converted on the server.
- **Away from home** the quality settings apply as in the browser (1080p at 8 Mbit/s by default), so the server
  converts the picture. Choose *Original* in **Settings → Media player** if your connection is fast enough.
- **Settings → This device → Video player** switches between mpv and the *Browser player* (playback inside the app,
  like a browser: the server converts heavy files). Without mpv installed, the app uses the browser player.

## Desktop integration on Linux (0.40.0)

- **Media keys and the desktop's media panel** (KDE Plasma, GNOME, Cinnamon and others that use MPRIS): play/pause,
  seek, *next episode* and stop work from the keyboard and the panel, which shows the title, the series and the
  poster. For *In this window (mpv)* the app publishes the panel itself; for the browser player and music the web
  view does it.
- **The screen stays on** while a video plays (screensaver and screen blanking are inhibited through
  `org.freedesktop.ScreenSaver`, or GNOME's session manager).
- **Desktop notifications** when a download finishes or fails and when a recording is ready. Turn them off under
  *Settings → This device → Desktop*.
- **System tray:** *Show Deplex*, *Downloads* and *Quit*. Closing the window while downloads are running keeps
  Deplex in the tray (and says so in a notification); *Closing leaves Deplex in the system tray* makes this the
  default. Desktops without a tray (GNOME without the AppIndicator extension) close the app as before. The tray needs
  `libayatana-appindicator3-1` (recommended by the .deb, included in the AppImage).
- **One window:** starting Deplex again shows the window that is already open, also from the tray.

- **No menu bar:** *Change server*, *App downloads* and *Install on a TV* are under *Settings → This device →
  Desktop*. F11 toggles full screen, F5 or Ctrl+R reloads.

`DEPLEX_EI_JARJESTELMAA=1` turns the panel, screen, notification and tray integration off.

## Offline downloads (0.29.0)

**Download → To watch offline** on a film or episode page works in the app too. The server makes the travel version
([offline.md](offline.md)); the app then downloads the video, its subtitles and the poster into its own folder
(Linux `~/.local/share/io.github.nrahkko.deplex.desktop/lataukset`, Mac `~/Library/Application Support/…`,
Windows `%APPDATA%\…`) with signed links valid for 24 hours, so an interrupted download continues where it stopped.
**Downloads** in the profile menu (or **Deplex → Downloads**) lists them; mpv plays them from the folder.

Without a connection the app opens its own Downloads page when the server does not answer at start. Play continues
from the position you reached, and the position goes to the server when the app reaches it again (**Connect to the
server** on the page).

## Updates (0.29.0)

When the server is newer than the app, the app shows **A new version of the Deplex app is available** with your
version and **What's new?**: everything added, changed, fixed and removed between the two versions, and the
release notes' warnings. Nothing happens until you press **Update the app**; **Later** hides the notice until the next
version. The app offers the server's version, so the app and the server stay in step.

Update downloads the same version's installer from the project's GitHub release and checks it against the release's
`SHA256SUMS` before installing:

- **Windows:** the installer runs with a progress bar and starts Deplex again (settings and downloads are kept).
- **Mac:** the new `Deplex.app` replaces the old one and opens. If the app sits in a folder you cannot write to, copy
  it from the downloaded `.dmg` yourself.
- **Linux AppImage:** the file is replaced and started again.
- **Linux .deb:** the package opens in your system's installer, which asks for the administrator password.

The app never moves to an older version.

## Security

- The server's pages can use only the app's playback, download and update commands. Playback accepts only
  addresses of the same server (http or https), so a page cannot make mpv open other sites or local files, and mpv
  gets no options from the page. Downloads accept only the same server's addresses and write only into the app's
  download folder; updates only download the server's version from the project's GitHub releases, checked against
  `SHA256SUMS`.
- The start page (server address) is part of the app. The server's pages cannot read or change the address.
- Single sign-on works: the provider's sign-in page opens in the app window and returns to Deplex.

### Installing Deplex on a TV

**Deplex → Install on a TV…** (0.25.0) opens a window with two parts:

- **Android TV and Google TV:** the app installs the Deplex TV app itself over the home network (ADB, port 5555; no
  `adb` program needed). It downloads `deplex-tv-<same version>.apk` from the project's release, checks it against
  `SHA256SUMS` and checks that it is signed with the Deplex release certificate before installing. Only home-network
  addresses are accepted. The connection key is created once and kept in the app's folder (`adb/adbkey`, readable
  only by you); the TV asks once to allow it. Turn USB debugging off on the TV afterwards.
- **Samsung:** the steps for installing the release's generic `.wgt` with Apps2Samsung (see
  [tv-app.md](tv-app.md#lightweight-app-for-older-samsung-tvs)).

### HDR on macOS and Windows

On a Mac with an HDR screen (for example a MacBook Pro with a Liquid Retina XDR display), mpv
shows HDR10 and Dolby Vision in HDR. On Windows, mpv passes HDR through when **Settings → Display → Use HDR** is on;
otherwise it maps HDR to SDR.

## Building

Linux:

```sh
sudo apt install libwebkit2gtk-4.1-dev librsvg2-dev libayatana-appindicator3-dev libssl-dev patchelf file
cd desktop
cargo test
npx @tauri-apps/cli@2 build --bundles deb,appimage
```

macOS (Xcode command line tools, Rust, Node.js) and Windows (Visual Studio Build Tools, Rust, Node.js; in Git Bash):

```sh
cd desktop
sh hae_mpv.sh macos-arm        # or macos-intel / windows: official mpv build, SHA-256 checked
cargo test
npx @tauri-apps/cli@2 build --bundles app,dmg   # Windows: --bundles nsis
```

The packages are in `desktop/target/release/bundle/`. mpv is GPL-licensed and comes unchanged from the mpv project's
releases (source: <https://github.com/mpv-player/mpv/releases/tag/v0.42.0>); its licence is in the app
(`mpv/LICENSE.GPL` on Windows, inside `mpv.app` on macOS). The end-to-end test (`tools/testi/tyopoyta_e2e.py`) runs the
real app with WebKitWebDriver (`webkit2gtk-driver`) and `tauri-driver` against the test environment, with an mpv
stand-in. `tools/testi/upotus_e2e.py` plays a real video with libmpv in the window (skipped without libmpv).

The Linux AppImage includes GStreamer and its plugins (`bundleMediaFramework`), so the browser player also works on
distributions without them; this makes the AppImage about 150 MB. The `.deb` depends on the distribution's GStreamer
packages and recommends libmpv.

## Flatpak repository (0.40.1)

GitHub Pages serves a signed Flatpak repository at <https://nrahkko.github.io/deplex/> with the newest version for
x86-64 and ARM64. It is rebuilt from the release's bundles after each release (`.github/workflows/flatpak-repo.yml`,
`tools/julkaisu/flatpak_repo.sh`).

```sh
flatpak install --user https://nrahkko.github.io/deplex/io.github.nrahkko.deplex.desktop.flatpakref
flatpak update                      # later updates; software centres do this on their own
```

Commits and the repository summary are signed. The public key is `desktop/flatpak/deplex-flatpak.gpg`, fingerprint
`4F8C F2AE 9F81 2F67 E21A  9940 9E5E 1958 DAA2 9012`; Flatpak refuses anything else.

The `.flatpak` files of 0.40.1 and later carry the repository's address and key, so an install from a file updates
from the repository too (the remote is called `desktop-origin`). A 0.40.0 install from a file has no remote; move it
over once, settings are kept:

```sh
flatpak remote-add --user --if-not-exists deplex https://nrahkko.github.io/deplex/deplex.flatpakrepo
flatpak install --user --reinstall -y deplex io.github.nrahkko.deplex.desktop
```

Use `--system` instead of `--user` in both if you installed system-wide.
