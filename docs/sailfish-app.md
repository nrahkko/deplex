# Sailfish OS app

A native Sailfish OS app (`sailfish/`, Silica) for phones running **Sailfish OS 5.0 or newer** (also 5.1 and 5.2).
It is a separate app written for Sailfish, so it looks and behaves like the system's own apps: pulley menus, the
cover on the home screen, landscape video.

What it has:

- **Home**: continue watching, next up, my list and the server's other home rows; continue watching starts playback
  directly.
- **Libraries**, **search**, movies, series (seasons and episodes), **mark watched** and **my list**.
- **Video player** with resume, a seek bar, 10 s back and 30 s forward, the next episode at the end, audio track and
  subtitle choice. Text subtitles (WebVTT, SRT, and ASS/SSA converted by the server) are drawn by the app; picture
  subtitles are burned into the video by the server. The screen stays on while a video plays.
- **Live TV** with now and next. Private channels must be unlocked in the browser first.
- **Music**: albums, artists and tracks. Music keeps playing in the background; the cover shows the track and has
  play/pause and next.
- **Profiles** with PIN, and the app's settings: HEVC direct play, quality, language (Finnish, English, Swedish),
  removing the phone from the server, changing server.

What it does not have: photos, Radiopaja, people, collections, downloads, casting to a TV and administration. Use the
browser (Sailfish Browser works) for those.

## Installing

Download `harbour-deplex-<version>.aarch64.rpm` from the project's GitHub Releases (or `.armv7hl.rpm` for a 32-bit
Sailfish image; **Settings → About product** shows which). On the phone:

1. **Settings → Untrusted software → Allow untrusted software** (once).
2. Open the downloaded RPM from **Transfers** or the file manager and install it.

Or from the terminal (developer mode): `devel-su pkcon install-local harbour-deplex-<version>.aarch64.rpm`.

The RPM needs `qt5-qtmultimedia` and `nemo-qml-plugin-keepalive`, which are part of every Sailfish OS 5 image.

## First start and pairing

1. Enter your **server address**, the same one you open Deplex with in a browser (`https://` is added if missing).
   The app checks that a Deplex server answers there.
2. The app shows a code and an address. Open the address in any browser, sign in if asked, and approve the code.
   The phone then appears under **Settings → Family → Devices** like other phones and TVs.
3. Choose who is watching (PIN if the profile has one).

The device key is stored in `~/.config/io.github.nrahkko/harbour-deplex/asetukset.ini`, readable only by your
user, and is sent only to your own server (the same scheme, host and port). Removing the phone in the app or in
**Devices** in the browser ends its access.

## Video formats

Sailfish phones play H.264 with AAC through the hardware decoder, and the server converts anything else. If your phone
also decodes **HEVC** (most phones from 2019 on), turn on **Settings → Play HEVC videos directly**: HEVC files then
play without conversion. HDR is converted to SDR by the server. With playback problems, turn HEVC off again.

## Building

CI builds both RPMs with the Sailfish platform SDK image (`coderus/sailfishos-platform-sdk`, target 5.0.0.43). With
the Sailfish SDK installed, open `sailfish/harbour-deplex.pro` in Qt Creator, or:

```sh
cd sailfish
mb2 -t SailfishOS-5.0.0.43-aarch64 build
```

The test suite runs the app's API layer against the test core with Node, compiles the C++ part with desktop Qt 5 and
opens every page on a minimal Silica stand-in (`tools/testi/sailfish_api_testi.py`, `tools/testi/sailfish_tynka/`).
It does not replace testing on a phone.
