# Changelog

All notable changes to Deplex. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
the project uses [semantic versioning](https://semver.org/) (pre-1.0: minor versions may change behaviour).

## [Unreleased]

## [0.44.0] — 2026-12-28

A new version of the Android TV app, with the features that the Samsung app got in 0.43.0 and more. It was tested in an
Android TV emulator with the real Jellyfin, but not yet on a real TV: please report anything that looks or works wrong.
It also fixes live TV recording, which did not work with the default storage.

### Added

- **Android TV: side menu** for Home, Search, Live TV, the libraries and Settings. Home video libraries are in it too.
- **Android TV: sorting and filters in the libraries.** Sort by title, year, date added, rating or length; filter by
  category and age group.
- **Android TV: audio and subtitles before playback**, for one film or episode (hold OK on the episode), or for a whole
  series or season. The next episode keeps the choice.
- **Android TV: audio tracks and picture-based subtitles straight from the file.** Choosing them no longer makes the
  server convert the video, so the picture stays original.
- **Android TV: recordings.** Live TV → Recordings shows the recordings and the scheduled ones. Press OK twice on an
  upcoming programme in the guide to record it.
- **Android TV: lower quality on a slow connection.** When playback keeps stopping to load, it continues from the same
  place at a lower quality. The buffer is also bigger, and short network breaks no longer end the playback.
- **Android TV: the language follows the TV's menu language**, and flags on the first screens and in the settings change
  it. A guest's choice on a kiosk TV lasts for that visit.

### Changed

- Lowering the quality on a slow connection skips the steps that would not reduce the data, on Samsung TVs too.
- Building your own Android TV app: without `lang` the app uses the TV's menu language. It used to be English.

### Fixed

- **Android TV: a file that the TV's player cannot open is converted by the server** instead of ending in an error.
- **Android TV: search results can be reached with every remote.** With the TV's own remote over the HDMI cable (CEC)
  the arrow keys stayed in the text field.
- Android TV: Back returns to the same card, episode or channel, and the search keeps its results.
- Android TV: *Try again* after a playback error tries again instead of leaving the player, and more than five profiles
  fit on the profile screen.
- Android TV: the subtitle timing, chapter and next episode windows keep the remote's focus.
- **Live TV: recording works with the default storage.** The `deplex-recordings` Docker volume belonged to root, so
  Jellyfin could not write to it: a recording was scheduled, but no recording appeared. The update corrects an empty
  volume by itself. If the recordings folder (`DEPLEX_RECORDINGS_PATH`) cannot be written to, scheduling now fails at
  once with a clear message.
- **New installation: the first recording appears in Recordings within a minute.** It used to appear only after the
  library scan of the next night.
- **New installation: the first library scan is not lost** when live TV is set up at the same time. The libraries could
  stay empty until the next night.

## [0.43.0] — 2026-12-28

A new version of the lightweight app for Samsung TVs (2018 and later). The app fetches it from your server by itself, so
nothing has to be installed again. It was tested with Chromium 56, the browser engine of the 2018 TVs, but not yet on a
real TV: please report anything that looks or works wrong.

### Added

- **Samsung TV: seven languages.** The app follows the TV's menu language, and English is used for other languages. Flags
  on the pairing, profile and settings screens change it. Until now the app was only in Finnish. In Northern Sámi about
  half of the texts are still in Finnish.
- **Samsung TV: play from the phone or a browser.** The TV is on the *Play on TV* list while Deplex is open on it. Pause,
  seek, subtitles, audio and stop work from the phone, and the TV asks before another account's playback starts.
- **Samsung TV: programme guide** at the top of the channel list.
- **Samsung TV: audio and subtitles before playback**, for one film or episode, or for a whole series or season. The next
  episode keeps the choice.
- **Samsung TV: sorting and filters in the libraries.** Sort by title, year, date added, rating or length; filter by
  category and age group. Genres are recognised in nine languages and age ratings from several countries. Home video
  libraries are in the menu too.
- **Samsung TV: lower quality on a slow connection.** When playback keeps stopping to load, it continues from the same
  place at a lower quality.
- **480p (1.5 Mbit/s) as a quality** in the browser's player and settings, for very slow connections.

### Changed

- Samsung TV: *Remove this TV from Deplex* is now called *Sign out of this TV*, as on Android TV.

### Fixed

- Samsung TV: a long list of subtitles or audio tracks, and the seasons of a long series, no longer run off the screen.
- Samsung TV: when seasons were browsed quickly, episodes of several seasons could end up in the same list.
- Samsung TV: subtitles drawn into the picture that were on by default can be turned off, and changing the audio track
  keeps the subtitle choice.

## [0.42.3] — 2026-12-28

### Fixed

- **The audio track you choose is the one you hear.** When a film or an episode was converted for the device, you heard
  the file's default track although the player showed your choice, and the same happened to a remembered choice. 0.41.0
  was meant to fix this, but it was tested only against a stand-in for Jellyfin; the real one needs one more piece of
  information. The fix is in the server, so it covers the browser, the TV and phone apps and Chromecast.
- **Picture-based subtitles (PGS, DVD) show when you choose them**, for the same reason. One that is on by default
  because of the profile's settings can now also be turned off.
- **Live TV: forgotten channels no longer fill the tuner.** After quick channel changes, or when a television was switched
  off in the middle, a broadcast could stay open until no channel opened any more. Now the previous channel is closed
  before the next one opens, and a channel without a viewer is closed after three minutes.
- **Desktop app: the subtitle chosen on the title's page opens in mpv**, also a track inside the file. Without a choice,
  the profile's setting decides.
- **Desktop app for Mac: returning from an external sign-in service** (OIDC) to a server in the home network could stop
  halfway. The app now loads the page again by itself.

### Changed

- Every release is now also tested with the real Jellyfin before it is published: a film with four audio tracks and two
  subtitles goes through the setup and the player, and the test checks what is heard and seen in the stream.

## [0.42.2] — 2026-12-24

### Fixed

- The installer's last check of your own address (`--proxy edge`) asked for a page that does not exist, so it said that
  there was no trusted certificate even when there was. It now asks for the right one.
- With your own address the installer also shows `https://your-address/setup`, not only `localhost`, which does not help
  on a server without a browser.

## [0.42.1] — 2026-12-23

### Added

- **The bundled reverse proxy works behind another one.** If your router or another proxy already has port 443, it can
  pass Deplex's name on without decrypting it: `--edge-behind ADDR` (Windows: `-EdgeBehind`). The visitor's address
  comes with the PROXY protocol, believed only from that address, so sign-in limits and CrowdSec see the visitor and
  not the proxy. The certificate comes through port 443; port 80 is not needed
  ([docs/remote-access.md](docs/remote-access.md#behind-another-proxy)). Nothing changes in existing installations.

## [0.42.0] — 2026-12-23

### Added

- **AI assistant: a guide for your own AI tool.** Every release has `deplex-assistant.md` (one file for any model),
  `deplex-assistant-full.md` (with the whole documentation) and `deplex-assistant.zip` (a skill for tools that can run
  commands). With it your AI tool helps to install Deplex, add optional parts, find out what is wrong and tell what
  Deplex can do, and to set up a project for looking after your server. It shows every change and waits for your yes
  ([docs/assistant.md](docs/assistant.md)).
- **Read-only connection for AI tools (MCP), off by default.** *Administration → Server settings → AI assistant*: allow
  the connection and create a token for each tool. The tool can read the server's state, tasks, how streams play and why,
  recent problems, updates and the documentation of your version. It cannot change anything, works only from your home
  network or VPN, and never sees accounts, profiles, watching history or names of titles and libraries. Turning it off
  removes every token.
- **`install.sh --check`** (Windows: `-Check`): is this computer ready for Deplex? Docker, port, folders, disk, earlier
  installations. Changes nothing.
- **`deplex-doctor.sh`** and **`deplex-doctor.ps1`**: a report of an installation for troubleshooting, with secrets, names,
  addresses and media paths hidden.
- **Bug reports and ideas with the assistant:** it writes the report without private details and, after your yes, sends it
  with your own GitHub account or gives you a filled-in form. Deplex itself still sends nothing.

## [0.41.0] — 2026-12-19

### Added

- **Previous and next episode buttons** in the player, in the browser and in the desktop app's window playback.
- **Chapters on the timeline.** When a file has chapters, they show as marks on the timeline, and *previous chapter*
  and *next chapter* buttons jump between them (more than 3 s into a chapter, *previous* goes to its start first).
  Media keys for previous track also work.
- **Desktop app (Linux window playback): volume slider**, episode and chapter buttons, and the audio track choice is
  remembered like in the browser.
- **The chosen audio track is remembered.** When a profile picks an audio track, the same choice (language and kind)
  is used the next time for the whole series, or for the film. Tracks only requested by settings are not remembered.
- **How it plays, and why.** Administrators see in the player whether a stream plays directly, is repackaged or is
  converted, with the reasons grouped (container, video, audio, subtitles, quality limit) and Jellyfin's own codes.
  *Live* lists the playback methods of running streams with source and output codecs, without who watches or what.

### Fixed

- **Switching the audio track works without reloading the page.** A file that played directly kept its default
  track until the page was reloaded, because the choice was compared with the track Jellyfin reported back.
- **Files with FLAC or 10-bit video played at home are no longer converted needlessly.** Without
  `DEPLEX_HOME_NETWORKS` every device counted as away from home, so the 8 Mbit/s limit for away (and FLAC, which the
  conversion target cannot carry) forced a conversion (*ContainerBitrateExceedsLimit*, *AudioCodecNotSupported*).

### Changed

- **Default audio language is the file's own track** (*Original*) instead of Finnish. Profiles that saved their
  settings keep their choice.
- **Private addresses count as home for quality** when `DEPLEX_HOME_NETWORKS` is empty: full quality at home without
  setup. Deplex's own container networks (for example a reverse proxy beside it) do not count. Home-only link cards
  and Chromecast still use `DEPLEX_HOME_NETWORKS` only.
- North Sámi: the language model's "thinking" error message is checked by a native speaker (moved from the drafts).

## [0.40.2] — 2026-12-18

### Fixed

- **Language models that think answer again.** Models that reason before answering (DeepSeek V4 Pro and R1, Qwen3,
  gpt-oss and others) could spend the whole answer limit on thinking, so *Background on titles* and *Tips* came back
  empty and the administrator's *Test* showed an error although the model worked. The limits are higher (they are
  only an upper bound; models that do not think answer as briefly as before), a `<think>` block at the start of an
  answer is removed, and if a model still runs out while thinking, the message says so instead of "no answer".
- **OpenAI's thinking models work** (o-series, gpt-5): they refuse `max_tokens` and a custom temperature, so Deplex
  now asks again with `max_completion_tokens` when the service says so.
- **A plugin key that cannot be sent is reported as rejected.** A key with characters an HTTP header cannot carry
  (for example ä, or a line break from pasting) made the request fail before it left, and the plugin showed only as
  unavailable. It now shows *key rejected* like a wrong key.
- **Subtitle height setting:** its element no longer shares the `data-nosto` attribute that looks (0.37.0) use on the
  page root.
- **No error flood in Jellyfin's log on servers without a graphics card.** Deplex looked for `/dev/dri` on every
  check, and Jellyfin logged an error each time the folder did not exist. Deplex now looks in `/dev` first.

### Changed

- **Updated components.** Web interface: Vite 7.3.8 (a security fix for the development server; the built
  interface was not affected), Svelte 5.61, hls.js 1.7.5. Server and desktop app: dependencies updated within their
  versions (tokio, hyper, rustls, reqwest and others). Android TV and phone apps: Media3 1.11.1 (player fixes),
  Jetpack Compose 1.11, AndroidX WebKit 1.18, Lifecycle 2.10, Android Gradle plugin 8.13 and Kotlin 2.3. Bundled reverse proxy:
  Traefik 3.7.23, CrowdSec 1.8.3 and the CrowdSec bouncer plugin 1.8.5. Build actions updated to versions that run
  on Node.js 24.

### Tests

- `tools/testi/aja_testit.sh` now also runs the library management, looks, AI search and language model tests, and
  four tests that no longer matched the interface (looks in the profile appearance, new administration sections, a
  timing race in the wish arrival test, the subtitle height element) were brought up to date.

## [0.40.1] — 2026-12-15

### Added

- **Flatpak repository with automatic updates.** The Linux app's Flatpak is now published in a signed repository on
  GitHub Pages, <https://nrahkko.github.io/deplex/>: `flatpak install --user
  https://nrahkko.github.io/deplex/io.github.nrahkko.deplex.desktop.flatpakref`, and later versions arrive with
  `flatpak update` and through software centres such as GNOME Software and KDE Discover. The repository is rebuilt
  after every release from the release's own bundles, holds x86-64 and ARM64, and its commits and summary are
  signed (public key `desktop/flatpak/deplex-flatpak.gpg`).
- **The `.flatpak` files update themselves.** From 0.40.1 the bundles are signed and carry the repository's address
  and key, so an install from a file also updates from the repository. A 0.40.0 install from a file moves over with
  two commands, see [desktop-app.md](docs/desktop-app.md#flatpak-repository-0401).

## [0.40.0] — 2026-12-15

### Added

- **Linux desktop app: media keys and the desktop's media panel (MPRIS).** With *In this window (mpv)* the app now
  publishes the panel itself: title, series or year, poster, position, play/pause, seeking, *next episode* and stop
  work from the keyboard's media keys and from KDE Plasma's, GNOME's and other desktops' media controls. Stop and
  next go through the page, so the watched position is reported as before. (The browser player and music were
  already shown by the web view.)
- **The screen stays on during videos** in the Linux app: the screensaver and screen blanking are inhibited while a
  video plays, with the app's own player and with the browser player (`org.freedesktop.ScreenSaver`, or GNOME's
  session manager), and released on pause and stop.
- **Desktop notifications** in the Linux app when a download finishes or fails and when a recording is ready.
  *Settings → This device → Desktop* turns them off.
- **System tray** in the Linux app: *Show Deplex*, *Downloads*, *Quit*. Closing the window while downloads are
  running keeps Deplex in the tray; *Closing leaves Deplex in the system tray* makes this the default. Desktops
  without a tray close the app as before.
- **One window:** starting the Linux app again shows the window that is already open.
- **64-bit ARM Linux:** `deplex-desktop-<version>-arm64.deb` and `-aarch64.AppImage` (Raspberry Pi 4 and 5 with a
  64-bit system, ARM laptops). The app's update and the server's app suggestion pick the right file.
- **Flatpak:** `deplex-desktop-<version>-x86_64.flatpak` and `-aarch64.flatpak` (Fedora, openSUSE, Arch, Steam Deck
  and other distributions with Flatpak). `flatpak install ./deplex-desktop-<version>-x86_64.flatpak` fetches the
  GNOME runtime from Flathub. The Flatpak includes libmpv (*In this window (mpv)*) and the tray library; there is no
  separate mpv window. It is updated with Flatpak, not from the app: the update notice says how.

### Changed

- **Linux app without a menu bar** (a tester found the *Deplex / Edit* buttons odd and needless): *Change server*,
  *App downloads* and *Install on a TV* are under *Settings → This device → Desktop*, full screen is F11 and reload
  F5 or Ctrl+R. Copy and paste work as before. macOS and Windows keep their menus.
- **The app's own icon on Wayland:** the window now has the same name as the app's desktop entry (`Deplex`;
  `StartupWMClass=Deplex`), so KDE Plasma, GNOME and others show Deplex's icon in the title bar and task bar instead
  of a generic one.
- The .deb recommends `libayatana-appindicator3-1` (system tray). Without it the app works without a tray icon.
- `DEPLEX_EI_JARJESTELMAA=1` turns the desktop integration off.

## [0.39.1] — 2026-12-15

### Fixed

- **Language model errors are shown in the profile’s language.** The server now returns an error code (no answer in
  time, no connection, key rejected, usage limit reached…) and the app shows it translated, instead of a Finnish
  sentence for everyone. *Too many questions* has its own message.
- **Wording of the new features** (link cards, looks, AI, language model) reviewed in every language: menu paths now
  match the real settings sections (*Settings → Recommendations and privacy*, *Settings → Profile and appearance*),
  “child profiles” is used consistently, the singular is right when one profile has accepted a cloud service, and
  several Finnish, English, Swedish, Norwegian, German and Chinese texts read more naturally. The language model is
  called *Background and tips* in the settings.
- North Sámi: draft texts for search by meaning, looks and the language model (before this, these appeared in
  Finnish). Like the other North Sámi drafts, they are waiting for a native speaker’s review.

## [0.39.0] — 2026-12-15

### Added

- **Language model (optional): more about titles and tips.** On a title page, *Tell me the background* gives a
  short, spoiler-free background, and a profile can ask its own question about the title. On the search page,
  *What should I watch?* suggests up to five titles from the profile’s own library with a reason for each; with
  search by meaning added, the candidates are the titles closest to the wish. Deplex only accepts titles it offered
  the model, fetched as the profile, so age limits and library access apply.
- Administration → Server settings → AI → **Language model**: the address of any server with the OpenAI chat API
  (Ollama, LM Studio, a cloud service), model name, API key (stored encrypted, never shown again), *Test*, the two
  capabilities separately, child profiles (off by default) and *Remove language model*, which deletes the settings,
  the key and every profile’s choices and consents. Or `DEPLEX_AI_CHAT_URL`, `DEPLEX_AI_CHAT_MODEL` and
  `DEPLEX_AI_CHAT_KEY(_FILE)`.
- **Cloud services need two yeses.** Addresses outside your own network are classified as cloud services: they must
  use `https://`, the administrator sees a warning naming the service and must confirm it, and each profile is
  shown where messages go and must accept the service before its first message (withdraw under Settings → Privacy).
  A different service needs new confirmation and consent.
- Settings → Privacy: each profile turns *more about titles* and *tips* off for itself.

### Changed

- The title page no longer reloads when the session is refreshed without a change of profile.

### Privacy

- Sent to the model: the title’s details and the question; for tips also the wish and the names of the profile’s
  recently watched titles and favourites. Never profile, account or e-mail names. Questions and answers are not
  logged. Limit: 30 requests per profile in 10 minutes.

## [0.38.2] — 2026-12-15

### Fixed

- **AI search: a failed model download stopped the whole install** (“starting Deplex failed”, seen on Windows). The
  download step now always lets Deplex start; the reason is shown under Administration → Server settings → AI with
  the command to try again, and the model server waits for the model instead of failing. An existing model is never
  removed by a failed download.

## [0.38.1] — 2026-12-15

### Changed

- **AI search: faster first index on small servers.** Each title is described to the model in about 800 characters
  (title, year, genres, the start of the description and a few people) instead of up to 1,500, and search works for
  the titles already indexed while the first index runs. Measured on a two-core test server with 2,700 titles: about
  one title per second before. The titles are indexed again once after the update.
- The model server (`compose.ai.yaml`) gives way to Jellyfin and the core when the processor is busy (`cpu_shares`).

## [0.38.0] — 2026-12-15

### Added

- **AI search by meaning (optional).** The search page shows *By meaning* results: films and series found from a
  description (“the film about a lonely robot”), also when no word of the title matches. A multilingual model (bge-m3)
  runs on your own server through llama.cpp, on an internal network with no route to the internet: searches and your
  library never leave the server. Results are fetched with the profile's own permissions, so age limits and library
  access apply as in ordinary search. Private libraries are not indexed.
- **Optional at every level.** AI is never added by itself — not to new installs, not on updates. The installer asks
  once on a first install (default no); `--ai on` / `--ai off` (Windows `-AI on|off`) add or remove it later.
  Removing it deletes the model server and the model, and Deplex deletes all its AI data from the database when it
  starts. Administration → Server settings → AI: state of the model and the index, search on or off for everyone,
  *Update now*, and the exact commands to add or remove it. Settings → Privacy: each profile can turn it off for itself.
- `deploy/compose.ai.yaml`; your own OpenAI-compatible embedding server with `DEPLEX_AI_URL` and `DEPLEX_AI_MODEL`.
  See `docs/ai.md`.

### Database

- Migration 1006 adds the search index (`ai_upotus`) and each profile's AI choice (`profile_tekoaly`). The installer
  backs up the database before the update.

## [0.37.0] — 2026-12-15

### Added

- **Looks (skins).** Each profile chooses a look under Settings → Profile → Look. **Deplex** stays the default (the
  original look with its themes); four new looks change the colours and the layout: **Theatre** (black screen, tall
  featured title, wide cards), **Amber** (sidebar on wide screens, grey gradient, posters), **Midnight** (midnight
  blue, framed featured title, library tiles, rounded wide cards) and **Turquoise** (black top bar, turquoise accent,
  wide cards). Text size and card density work with every look.
- **One look for everyone.** Administration → Server settings → Looks: the administrator can choose one look for all
  profiles. Profiles keep their own choice and get it back when this is removed.
- **Your own looks.** A look is a folder with `manifest.json` (colours and layout choices) and optional CSS, images
  and fonts — no scripts. The administrator adds it from the interface (choose the folder) or copies it to
  `<DEPLEX_DATA_DIR>/ulkoasut/`. Deplex refuses `@import`, links to other addresses, SVG and files whose content does
  not match their type, and the page's content security policy keeps a look from loading anything from elsewhere.
  Removing a look moves its profiles back to the Deplex look. Instructions and an example: `docs/skins.md`,
  `docs/skin-example/`.

### Database

- Migration 1005 adds the look to the profile appearance table. The installer backs up the database before the update.

## [0.36.0] — 2026-12-15

### Added

- **Link cards from the administration.** Administration → Server settings → Link cards: add, edit, reorder and remove
  the cards for your other services (home page *Services* and the apps menu at the top) without editing the stack.
  Each card has a name, address, optional description, icon (24 to choose from), colour and who may use it: all
  profiles, adults (not kids' profiles), main profiles only, or chosen profiles. A card can be home-network-only with
  its own away message and can have a health address that hides it while the service does not answer. A preview shows
  the card while you edit. Cards from `DEPLEX_MODULES` and Download services are listed as locked. Only a main profile
  of an administrator account can change cards.
- `DEPLEX_MODULES` accepts the visibility `aikuiset` (every profile except kids' profiles).

### Database

- Migration 1004 adds the `linkkikortti` table. The installer backs up the database before the update.

## [0.35.1] — 2026-12-15

### Fixed

- **Desktop app on Linux: mouse-wheel scrolling lagged.** WebKitGTK animated every wheel step; when drawing took
  time the animations piled up, so faster scrolling moved the page slower and it kept moving after the wheel stopped.
  Smooth scrolling is now off (touchpad scrolling is unchanged). Measured: 1200–1500 px instead of 260–600 px during
  a fast flick, and the page stops ~100 ms after the wheel instead of ~400 ms. `DEPLEX_PEHMEA_VIERITYS=1` brings the
  old behaviour back.
- **Desktop app on Linux: a crash report minutes after closing the app** (WebKitGTK 2.52 with Mesa: the page process
  crashed in its own exit handlers). The app now ends its page processes itself when it closes.

### Changed

- **Server: less memory.** The EPG channel directory (own channel lists with a guide) used ~60 MB all the time; it is
  now stored compactly (~20 MB). The server image sets `MALLOC_ARENA_MAX=2`: after load the server keeps ~12 MB less
  at the same CPU use. The administrator log view reads the media engine's log files as a stream instead of whole.
- **Server: large API responses are gzip-compressed** when the client accepts it (library pages, home, search, guide):
  a 60-item library page went from ~65 kB to a few kB, which shows on remote connections and phones. Responses that
  carry secrets (session, invites, keys, download links) are never compressed.

## [0.35.0] — 2026-12-15

### Added

- **Log view for administrators** (Administration → Status → Log). Two sources:
  - **Deplex:** the server's latest 3000 events, kept in memory (a restart clears them; `DEPLEX_LOG_DIR` still
    keeps a file). Request lines are hidden by default; filter by level, search, follow new lines.
  - **Media engine (Jellyfin):** its log files read through Jellyfin's own API — the server log and the
    transcoding (FFmpeg) logs, the last 3000 lines of the chosen file. No access to Docker is needed.
  Keys, tokens, passwords and stream signatures are hidden in both. The shown lines can be downloaded as a text
  file for a bug report.

## [0.34.3] — 2026-12-14

### Fixed

- **Desktop app: menus were slow and the app used a lot of CPU while idle (Linux, Windows and macOS).** The real
  cause was not GPU compositing (0.34.2 did not help): since 0.29.0 the page asked the app for its download list
  thousands of times a second, because the code that resumes downloads re-ran itself every time the list was
  updated. The list is now read every 1.5 seconds as intended, and only redrawn when it changes. Measured on the
  home page: from about 180 % CPU to under 1 %.
- Browsers: the same code could also loop while offline downloads had viewing positions waiting to be sent.

## [0.34.2] — 2026-12-14

### Fixed

- **Linux desktop app: menus were slow and the app used a lot of CPU.** 0.34.0 turned off WebKit's GPU compositing
  for the whole app whenever libmpv was installed. That is no longer done: the page is drawn with the GPU again, and
  in-window mpv playback works with it.
- **In-window player: audio and subtitle tracks had uninformative names** (twelve times "Surround 5.1", or a file
  name like "Stream.vtt"). The track menus now use the same names as the playback page ("English, TRUEHD 7.1");
  when those are not available, the name is built from the track's language, codec and channels.

## [0.34.1] — 2026-12-14

### Fixed

- **Linux AppImage: the browser player could not play H.264.** 0.34.0 put GStreamer into the AppImage, but the build
  machine lacked the `gst-libav` decoders, so videos the server converts (H.264) still did not play with the
  *Browser player*. The AppImage now includes them, and the build checks that they are there. In-window mpv playback
  and the `.deb` are unchanged.

## [0.34.0] — 2026-12-14

### Added

- **Linux desktop app: mpv plays inside the app's own window.** The app loads the system's libmpv and draws the
  video under the page, so the Deplex player controls (seek bar, pause, ±10/30 s, volume, audio and subtitle tracks,
  full screen) sit on top of the picture, as in Jellyfin Desktop. No separate mpv window pops up. The file is still
  played as it is. *Settings → This device → Video player* has *In this window (mpv)*, *Separate mpv window* and
  *Browser player*. Without libmpv the first play asks once which player to use and remembers the answer.
  macOS and Windows still use a separate mpv window.

### Fixed

- **Linux AppImage: *Play in this window* (the browser player) did not work.** The AppImage had no GStreamer plugins,
  so the page crashed when a video started. The AppImage now includes them (it grows to about 150 MB); the `.deb`
  depends on the distribution's GStreamer packages, including `gstreamer1.0-libav` for H.264, and recommends libmpv.

## [0.33.1] — 2026-12-13

### Changed

- **Settings → This device: one *Apps* card** instead of up to four (*Download a Deplex app*, *Deplex app for
  Android*, *Install on this computer*, *Apps*). *For this device* is first: the file for the device from the
  release, the server's own Android package on an Android phone when the administrator offers one, and on a computer
  also *Without a download: install from the browser*. *Other devices* below has the administrator's own app links
  and the link to all apps.
- **Settings → Family: the two device cards are named *Your devices* and *Devices of all accounts*** (were *Devices*
  and *Connected devices*), and their descriptions say that paired phones are listed there too, not only TVs.
  The explanation of kiosk mode is shown only when the list has a TV that kiosk mode can be switched on for.
- The version line in *Settings → Sign-in and security → About* no longer says "beta"; the version number (0.x) and
  the README say what stage the project is at.

## [0.33.0] — 2026-12-13

### Added

- **Password reset links.** *Settings → Family → Invites and accounts → Password reset link* gives a one-time link
  for a local account. The person opens it and chooses a new password; two-factor sign-in is switched off for the
  account, a lockout from wrong attempts is cleared and the account's sessions end. A link works once and for
  24 hours, and making a new password also cancels other links made before it. If the only administrator is locked
  out: `docker exec deplex /deplex reset-link <username or email>` on the server. The sign-in page tells where to ask.
- **Backup from the administration pages.** *Administration → Status → Backup → Download backup* gives one file
  (`deplex-backup-<date>.tar.gz`) with the database and the server's own keys; the page shows when a backup was last
  downloaded. The same from the server: `docker exec deplex /deplex backup > file`.
  **Restoring:** `docker exec -i deplex /deplex restore-backup - --yes < file`, then `docker restart deplex`.
  A backup from an older version restores into a newer Deplex; without `--yes` the command only describes the file.
  The file holds keys and password hashes: keep it private. Media and the media engine's library database are not
  in it ([docs/install.md](docs/install.md), *Backups*).
- **Download season** above a season's episodes adds every episode of the season to the offline downloads; episodes
  that are already there are skipped.
- **Mark an episode watched** (and back) straight from the episode list.
- **A rating prompt when a film ends** ("What did you think?" with the three thumbs), and after the last available
  episode of a series for the series. It is not shown for something already rated, and it closes by itself in
  30 seconds or from *Not now*. Browser playback only.

### Changed

- **Administration → Status is split in two.** *Status* is what the server is doing: media engine, plugins, engine
  tasks, backup and updates. The new **Server settings** has what you set: address, download and request services,
  subtitle search, live TV, offline downloads, hardware conversion, sign-in and features. Old links and bookmarks
  (`?osio=tila&kohta=…`) open the new place, and the settings search knows both.
- **One Download button on the title page.** It opens a choice: *To watch offline* (a smaller version, watched in
  Deplex) or *Original file* (to the browser's downloads). With one way available (the phone app, or offline
  downloads switched off) it downloads directly. While a download is running or done the button shows it.
- **Title page actions on three rows:** watch and send to TV · audio and subtitles · My list, Download, Watched,
  Rate. On a phone the four small actions fit one row. The thumbs open from *Rate*.
- An episode's buttons (download, watched) are one group in the corner of its row.
- Dropdowns on the title page close with Esc and the back key without leaving the page.

### Notes

- New dependencies in the core: `tar` and `flate2` (the backup file). No database migration.
- New Northern Sámi texts in this version are unreviewed drafts, like the rest of the drafts from 0.32.0.

## [0.32.2] — 2026-12-13

### Fixed

- **Text fields that looked like the browser's default grey boxes** now match the rest of the interface: service
  addresses and API keys, sign-in (OIDC) settings and app links in *Administration → Status*, the invite form and the
  TV pairing code in *Settings → Family*, and the Jellyfin key form.
- Series page: the season count was in Finnish in every language and used the plural for a series with one season and
  specials. It is now translated (`1 season` / `3 seasons`).
- *Downloads* said "in use on the phone" on computers too; it now says "on this device".
- Statistics: plays from the phone app and the Samsung app were labelled "TV app"; the label is now "App" (the device
  name tells which app it was).
- *Settings → Sign-in and security* had two cards titled "Account"; the second is now "About". In *Settings → Family*
  the invites card is titled "Invites and accounts" instead of repeating "Family".
- Administration has its own icon; it used the same grid icon as the Services menu.
- Administration: the Tasks badge also counts radio sources waiting for approval, and Content shows a badge for
  channel sources and channel sharing requests waiting for approval.

## [0.32.1] — 2026-12-13

### Fixed

- **Sailfish OS app: the RPM installs again.** The package required `nemo-qml-plugin-keepalive`, which does not exist
  on Sailfish OS, so `pkcon install-local` stopped with *nothing provides 'nemo-qml-plugin-keepalive'* (all versions
  since 0.23.0; installing with `rpm -i --nodeps` worked). The package now requires `libkeepalive`, which holds
  `Nemo.KeepAlive`, and `qt5-qtdeclarative-import-multimedia` for the player. CI now checks that the built RPM's
  dependencies resolve on the Sailfish target, and a test keeps the list to Harbour's allowed dependencies.

## [0.32.0] — 2026-12-12

### Added

- **North Sámi (davvisámegiella) in every part of Deplex**, about 2 500 strings:
  - the web interface: settings, administration, the setup wizard, libraries, Live TV and own channels, Radiopaja,
    photos, wishes, statistics, updates and the bug and idea forms;
  - the Android TV app (the rest of its texts) and the Android phone app, where North Sámi is new in the language
    list;
  - the desktop app's own pages (server address, Downloads, Install on a TV) and its menu;
  - the Sailfish OS app, where North Sámi is new in the language list.

  The glossary has been reviewed by a native speaker. The sentences are draft translations and will be corrected as
  they are reviewed, so expect mistakes in inflection. Where North Sámi has no established word, the English term is
  used. Reviewed strings stay in `web/src/lib/i18n/se.ts`; the drafts are in `se-luonnos.ts` and move over as they
  are reviewed.

### Changed

- The desktop app's own pages and menu follow the operating system's language: Finnish, North Sámi, otherwise
  English.
- Release notes in the Android and Sailfish apps are shown in Finnish when the app's language is North Sámi, as in
  the browser.

## [0.31.0] — 2026-12-12

### Added

- **Update notice in the Android phone and TV apps**: when the server is newer than the app and the server's own
  distribution offers nothing, the app downloads the server's version from the GitHub release, checks it against
  `SHA256SUMS` and asks **Update now** or **Later**, with **What's new** (added, changed, fixed, removed, warnings).
  Nothing is installed without your choice (on TVs too: a release version is never installed silently); **Later**
  hides the question until the next version. The device key is not sent to GitHub. The notice from the server's
  own distribution shows the same list of changes.

### Changed

- Android apps: `versionCode` is derived from the version number (`major × 1 000 000 + minor × 1 000 + patch`), so
  every release can update the previous one.

## [0.30.0] — 2026-12-12

### Added

- **Offline downloads in the Sailfish OS app**: *Download for offline* in the pull-down menu of a film or episode
  (and in an episode's long-press menu) has the server make the travel version and downloads it, with its subtitles
  and poster, into the app's own folder. **Downloads** on the home page lists them with the space left; an
  interrupted download continues. Without a connection the app opens straight to Downloads, and the position you
  reached goes to the server when it is reachable again.
- **Update notice in the Sailfish OS app**: when the server is newer, the home page offers the new version with
  **What's new** (added, changed, fixed, removed, warnings). **Update app** downloads the RPM of the server's version
  from the GitHub release, checks it against `SHA256SUMS` and opens it in the system installer; **Later** hides it
  until the next version. Never to an older version, and the device key is not sent to GitHub.

### Fixed

- Radiopaja: a song wish's timestamp could still be updated once after its recording had ended (the heartbeat thread
  is now waited for).

## [0.29.0] — 2026-12-12

### Added

- **Offline downloads in the desktop app**: *Download for travel* saves the travel version, its subtitles and poster
  into the app's own folder (an interrupted download continues), and mpv plays them from there. Without a
  connection the app opens its own Downloads page (also **Deplex → Downloads**); the position you reached goes to
  the server when it is reachable again. The server gives the app signed download links for 24 hours
  (`GET /api/matka/{key}/linkit`), so no browser cookie leaves the page.
- **Update notice in the desktop app**: when the server is newer, the app shows the new version, your version and
  **What's new?** — what was added, changed, fixed and removed in between, with the release warnings. **Update the
  app** downloads the server's version from the GitHub release, checks it against `SHA256SUMS` and installs it
  (Windows installer, Mac app bundle, AppImage; a `.deb` opens in the system installer). **Later** hides it until the
  next version. Never to an older version.
- **Reload notice in the browser**: a page older than the server (a tab left open, an app opened from the Home Screen)
  offers **Reload**, with the same list of changes.
- `GET /api/julkaisutiedot?alkaen=<version>`: the releases after a version (sections and warnings from the changelog
  and release notes, compiled into the core), for the apps' update notices. No session needed.

### Fixed

- Desktop app: the server page's permissions applied to the app's own pages too (Tauri's default). They apply only to
  the server's address now.

## [0.28.0] — 2026-12-12

### Added

- **Offline viewing in the browser and on iPhone and iPad**: *Download for travel* on a film or episode page saves it
  with its subtitles and poster to the device; **Downloads** in the profile menu lists them with the space left. The
  app opens without a connection straight to the downloads and plays them; the position you reached is sent to the
  server when the connection returns. Interrupted downloads continue where they stopped. Adult profiles only. Works
  in an app added to the iPhone Home Screen or the Mac Dock (see [offline.md](docs/offline.md)).
- **Travel versions** on the server: a new container `deplex-matka` (in `compose.yaml`, no network, libraries
  read-only) makes once per film an MP4 every phone plays — the picture copied when it is H.264 or HEVC, otherwise
  converted to H.264 (4K becomes 1080p), the sound AAC stereo in the profile's audio language, up to eight text
  subtitles as WebVTT with the profile's subtitle language first. GPU overlays give it the GPU (NVENC, VA-API).
  Shared by everyone who can see the film; the least recently used go above `DEPLEX_MATKA_LIMIT_GB` (200) and after
  `DEPLEX_MATKA_DAYS` (60). **Administration → Status → Offline downloads** shows and removes them. `DEPLEX_MATKA=off`
  turns the feature off. The Android and Sailfish apps may download travel versions too (for their own downloads).

## [0.27.0] — 2026-12-12

### Added

- **Download the apps from Settings**: *Settings → This device → Apps* has a *Download a Deplex app* section. It
  recognises the device (Mac with Apple silicon or Intel, Windows, Linux, Android phone, Android TV, Samsung TV,
  Sailfish OS) and offers the matching file from the GitHub release of the server's version, with a short
  installation hint. iPhone and iPad get the *Add to Home Screen* instructions. Inside the desktop or phone app the
  section says so instead. A link to the release page with all apps is always there. Settings search finds the
  section with words like *windows*, *mac*, *tv* or *sailfish*.

## [0.26.0] — 2026-12-11

### Added

- **Audio and subtitle choice before playing**: the item page of a movie, an episode or a series has two drop-down
  menus next to *Watch*: *Audio* (when there are at least two tracks) and *Subtitles* (*Default*, *No subtitles* and
  the tracks). On a series page they list the tracks of the episode that *Watch* plays. The choice goes to playback
  (`/katso/<id>?aani=<track>&teksti=<track|-1>`), also in the phone app's player; *Default* lets the server choose by
  the profile's languages as before. The details section shows the number of tracks instead of the full list.
- Core: `media.audio[]` and `media.subtitles[]` carry the track index.

## [0.25.0] — 2026-12-11

### Added

- **Install Deplex on a TV from the desktop app** (*Deplex → Install on a TV…*): Android TV and Google TV over the home
  network (ADB in Rust, no `adb` program); the TV app comes from the release of the same version and its checksum and
  signing certificate are checked before installing. Only home-network addresses; the connection key stays in the
  app's folder. See [tv-app.md](docs/tv-app.md#installing).
- **Samsung package in every release**: `deplex-tv-samsung-<version>.wgt`, a generic package for the lightweight
  Samsung app that asks for the server's address (https only) on first start; install with Apps2Samsung. The TV's
  settings have *Change server*.

## [0.24.0] — 2026-12-11

### Added

- **Desktop app for macOS and Windows**: the same app as on Linux (the server's interface in a window, videos in mpv
  without conversion), with mpv inside the app, so nothing else needs installing. `.dmg` for Apple silicon and Intel
  Macs, an installer for Windows 10 and 11. Not signed: the first start needs one confirmation (see
  [desktop-app.md](docs/desktop-app.md)).
- Desktop app: the menu language follows the system language on every platform.

## [0.23.0] — 2026-12-11

### Added

- **Phone and tablet app shows the server's own interface (hybrid)**: everything the browser has (photos,
  Radiopaja, people, collections, settings, administration) is now in the app, in the layout for the screen size.
  The video player, live TV, music in the background, downloads, profile choice and update notices stay native.
  The app opens the page with a one-time code from its device session, so you sign in once; the page gets the same
  account and profile. See [mobile-app.md](docs/mobile-app.md).
- Core: `POST /api/laite/verkkoistunto` (device session → one-time code, 60 s) and `GET /auth/laite-siirto` (code in
  the `X-Deplex-Siirto` header → browser session for the same account and profile, not fresh).
- Web: `lib/android.ts`; inside the app, play, live TV, music, downloads, profile switch and sign-out go to the app.
- **Sailfish OS app** (`sailfish/`, native Silica, Sailfish OS 5.0 and newer): home rows, libraries, search, movies
  and series, video player with resume, subtitles and audio tracks, live TV, music in the background with cover
  controls, profiles with PIN. RPMs for aarch64 and armv7hl in the release. See
  [sailfish-app.md](docs/sailfish-app.md).

## [0.22.0] — 2026-12-10

### Added

- **Desktop app for Linux** (`desktop/`, Tauri 2): your server's own interface in a window, so everything in the
  browser is there, and videos play in **mpv** directly from the file (4K HEVC, HDR10, Dolby Vision, TrueHD, DTS,
  every subtitle format) with no conversion at home. The position is saved when mpv closes. `.deb` (installs mpv) and
  AppImage in the release. **Settings → Media player → Video player** switches between mpv and the app window. See
  [desktop-app.md](docs/desktop-app.md).
- Core: a device profile for native players (`caps.natiivi`): any container, codec and subtitle format plays
  directly; quality limits away from home still apply.

### Development

- **TypeScript types for request bodies are generated from the core** (ts-rs, `web/src/lib/gen/`, 78 types). CI
  fails if they no longer match the Rust structs, so the web app and the core cannot drift apart unnoticed (as the
  browser capabilities did in 0.21.3). See [development.md](docs/development.md#types-shared-with-the-web-app).

## [0.21.3] — 2026-12-09

### Fixed

- **4K Dolby Vision films (profile 7) did not play properly in the browser.** Deplex did not tell Jellyfin which
  dynamic ranges (SDR, HDR10, HLG, Dolby Vision) the browser can show, so Jellyfin sent UHD Blu-ray remuxes to the
  browser with their Dolby Vision enhancement layer, which browsers cannot play. The browser now reports this the
  same way Jellyfin's own web app does: Chrome and Edge on a computer and Safari get the picture copied as HDR10
  (Dolby Vision removed, no re-encoding, TrueHD converted to stereo AAC); Firefox outside macOS and phone browsers get
  an SDR conversion instead of washed-out colours. The TV and phone apps are unchanged.

### Security

- `serde` 1.0.229 was yanked upstream; updated to 1.0.230.

### Documentation

- [install.md → 4K HDR and Dolby Vision in the browser](docs/install.md#4k-hdr-and-dolby-vision-in-the-browser):
  what happens to UHD remuxes in each browser, and why a GPU matters away from home.
- [remote-access.md](docs/remote-access.md): moving an existing level 1 or 2 install to your own reverse proxy.

## [0.21.2] — 2026-12-08

### Security

- **`DEPLEX_PROXY_HOST=gateway` only with a port on this computer.** If `DEPLEX_BIND` was changed by hand to the
  network (`0.0.0.0`), devices on the home network could arrive from the same gateway address on some Docker setups
  (Docker Desktop, OrbStack, Docker without iptables) and claim any address in `X-Real-Ip`. The core now ignores
  `gateway`, and logs an error, unless the port listens on `127.0.0.1` or `::1` (`DEPLEX_PUBLISHED_BIND`, set by
  `compose.yaml`). The installer already refused this combination.

## [0.21.1] — 2026-12-07

### Fixed

- **Your own reverse proxy: every visitor looked like the proxy.** With `--proxy other` (Caddy, nginx, Nginx Proxy
  Manager …) the installer did not tell Deplex which proxy to trust, so Deplex saw every request as coming from the
  proxy. The sign-in rate limit was then shared by everyone (failed attempts from outside could hold back the
  family's sign-ins), and devices at home were not recognised (quality, home-only links, casting). The installer now
  sets `DEPLEX_PROXY_HOST`: `gateway` for a proxy on the same computer, also inside the same container or VM, or the
  proxy's address with `--proxy-host ADDR` for a proxy on another computer. **Existing installs with your own
  proxy:** run the installer once with `--proxy other` (PowerShell `-Proxy other`), or set
  `DEPLEX_PROXY_HOST=gateway` in `.env` and run `docker compose up -d`.

### Added

- `DEPLEX_PROXY_HOST=gateway`: trust connections from the computer itself when Deplex listens only on `127.0.0.1`
  (the gateway of Deplex's network, read from the routing table, so it follows if the network is created again).
  The installer refuses `gateway` together with a `--bind` to the network.
- Installer: `--proxy-host gateway|ADDR` (`-ProxyHost`) and `--home-network CIDR` (`-HomeNetwork`, the old
  `--vpn-network` still works), which now also works with an own domain. With your own proxy the installer prints a
  ready Caddy example.
- Guides in [docs/remote-access.md](docs/remote-access.md): **Your own reverse proxy** (Caddy, nginx, Nginx Proxy
  Manager, a proxy on another computer, and a proxy in front of another proxy), **An address only for home and VPN**
  (your own DNS, a wildcard certificate with the DNS challenge, TVs and Chromecast) and **Getting a domain**
  (European registrars and DNS providers, and what the registrar, DNS provider and certificate logs reveal).
- Getting started links for Sonarr, Radarr and Seerr in the setup wizard and **Administration → Status**, and links
  to Immich's home page in the Immich cards and the docs.

### Changed

- The setup wizard's domain tips recommend a European registrar and describe an address only for home and VPN.

## [0.21.0] — 2026-12-07

### Added

- **Record programmes and series from own and shared channels.** With the guide overlay (`compose.livetv.yaml`),
  programmes on users' own and shared channels that have a guide can be recorded from the guide like antenna
  channels: **Record**, **Cancel recording**, and **Record series**, which records every new episode of a programme on
  that channel (reruns are skipped when the guide describes the episode; up to ten upcoming recordings per rule).
  Rules are listed under *Live TV → Recordings → Series being recorded*, and removing one cancels its upcoming
  recordings. The core adds a tuner *Own channels (recording)* to the media engine; its list holds the own and
  shared channels with a guide (not private or broken ones, only from approved servers), numbered from 10000 and
  hidden from the channel list and guide. The engine never gets a channel's own address: every stream goes through
  the core with the same home-network protection as when watching, and only the engine container may open it. The
  best quality up to 1080p is recorded. Recordings and timers of an own channel are visible to the owner's account's
  adults, on a shared channel to every account's adults, never to kids' profiles. `DEPLEX_LIVETV_OMAT_TALLENNUS`
  (overlay default `3` recordings at a time, `0` = off) and `DEPLEX_LIVETV_OMAT_TALLENNUS_ESTETYT` (streaming servers
  to leave out). See [docs/live-tv.md](docs/live-tv.md#recording-own-channels-0210). From the family media platform
  this project is derived from (Media 1.11.0–1.12.0); in Deplex the recording tuner is also kept next to tuners set
  in the administration, and the core's address comes from `DEPLEX_INTERNAL_URL`.
- **Recordings can be identified as a series**: a series rule's recording or an episode is matched to a TMDb series,
  and the correction search finds films and series ("Identify film or series").

### Changed

- `compose.livetv.yaml` also gives the guide of own channels to the media engine (read-only) and turns recording of
  own channels on. Without own channels (`DEPLEX_LIVETV_OMAT=0`) recording stays off and the core starts as before.

## [0.20.1] — 2026-12-07

### Fixed

- **Radiopaja's recorded songs could not be read by the media engine** (since 0.14.0). The container ran the service
  with `umask 077`, meant only for its key file, so every saved song was `600` and every artist folder `700`, owned
  by the Radiopaja user. The engine reads the library as another user through a read-only mount, so the songs showed
  up without a length, did not play, and were read again (and failed again) at every scan; nothing in the
  administration showed it. Now:
  - the service runs with `umask 022` (the key file keeps `600`), and Radiopaja sets `644` on each saved song and
    `755` on its folders itself, whatever the umask;
  - at every start Radiopaja fixes its own files and folders in the library that others cannot read, and logs how
    many it fixed (only its own files; the owner is never changed, links are not followed);
  - *Administration → Status → Media engine* shows, under each music library, how many songs the engine could not
    read (no length), with the likely cause.
  Songs you copy into `DEPLEX_RADIO_PATH` yourself must be readable by others: see
  [docs/radio.md](docs/radio.md#file-permissions). The same fault was found and fixed by hand on the family media
  platform this project is derived from, where 218 of 221 imported songs were `600`.

## [0.20.0] — 2026-12-07

### Added

- **Photos from Immich.** A *Photos* section and a home row with *Memories from this day*, a timeline by month,
  albums and named people, a viewer with arrows, swipe and a slideshow, and videos. The administrator gives only
  Immich's address (*Administration → Status → Download and request services → Immich*, or `DEPLEX_IMMICH_URL`);
  each account's main profile adds its own read-only Immich API key under *Settings → Family → Photos* and decides
  which albums the account's other profiles see. Deplex refuses keys that could change, delete, download or share,
  keeps the key encrypted, never sends it to the browser and never shows locked, hidden or deleted photos. The
  browser never talks to Immich: the core streams previews and videos. TV and phone apps do not show photos yet.
  From the family media platform this project is derived from (Media 1.10.0–1.10.2), with the address also settable
  in the administration. See [docs/configuration.md](docs/configuration.md#photos-immich).
- *Administration* overview has a *Settings* row, so a phone gets from the administration to the settings without the
  profile menu.

### Changed

- **The top bar shows groups instead of every library:** Home · Films · Videos · Series · (Live TV) · Music · Photos.
  A group with several libraries opens a list of them under it: with a mouse when the pointer is over it, on a touch
  screen with a tap (a second tap closes it), and with the keyboard with arrow down. *Music* also lists Radiopaja,
  Live radio and Podcasts when they are on. A group with one library is a plain link, and empty groups are hidden.
  Home videos and libraries of other kinds are under *Videos*.
- **Every settings and administration section with more than one part has a sub-menu**, like *Status* in 0.19.0:
  *Device*, *Security* and *Family* in the settings, *Tasks*, *Content* and *Devices and apps* in the administration.
  A section first shows all its parts (*All*), and a part in the sub-menu shows only that part (*Status* still opens
  its first part); on a phone the parts are a row of buttons. Pressing the open section again folds its sub-menu
  away (and opens it again). Search results and old links (for example `#kanavalahteet` in notifications)
  open the right part.
- **A new logo**: a midnight sun over the horizon and its reflection, next to the name. Only the mark on a phone.

### Fixed

- **Security:** `serde_json` 1.0.157 (RUSTSEC-2026-0649 and RUSTSEC-2026-0650, published 6 December 2026: a
  deeply nested JSON value could overflow the stack, and `RawValue` from a map skipped validation).
- The setup wizard and the library folder browser no longer offer macOS app packages (an iMovie library, an iMovie
  theater, a Photos library, Final Cut bundles …) as library folders. They are app databases, and choosing them
  filled the top bar with libraries such as *iMovie Library.imovielibrary*.

## [0.19.0] — 2026-12-07

### Changed

- **Administration → Status is split into parts.** The page had grown long, so Status now opens a submenu under
  it in the side bar, indented: Media engine, Address, Download and request services, Subtitles, Live TV, Hardware
  transcoding, Sign-in (SSO), Features, Plugins, Engine tasks and Updates. Each part opens on its own
  (`/yllapito?osio=tila&kohta=…`). On a phone the parts are a row of buttons above the content. Old addresses
  (`?osio=palvelin`, `?osio=liitannaiset`, `?osio=jellyfin`) lead to the right part.

### Added

- **Search in settings.** A search field in the side bar of both *Settings* and *Administration* finds a setting by
  its name or by a related word (for example "sonarr", "api key", "gpu", "xmltv"), also while a section is open.
  A result opens the right section and part, scrolls to the setting and highlights it for a moment.

### Fixed

- **A long address ran over its card** in *Live TV → Channel sources* (for example the example source's XMLTV
  address). Fields in Status cards now shrink to the card and long text wraps.

## [0.18.1] — 2026-12-06

### Fixed

- **An update with `curl … | sh` stopped silently after the database backup** (0.18.0). With a pipe, the shell reads
  the installer from standard input, and `docker compose exec` (used for the backup) read the rest of it, so the
  installer ended after the backup without an error: `.env` already named the new version, but the containers kept
  running the earlier one. Nothing was lost. Every `docker compose exec` in the installer now reads from
  `/dev/null`, and a test runs an update through a pipe. If you updated to 0.18.0 that way and Deplex still shows
  the earlier version, run the installer once more. `install.ps1` was not affected.

## [0.18.0] — 2026-12-06

### Added

- **Check for updates** in *Administration → Status → Updates*. It shows the installed and the newest release, the
  kind of update (fix, new features, new major version) and its size: **big** when a release in between changes the
  database, removes something, changes how media is handled or needs you to do something; those are listed with
  the release they come from. It also shows what changes in each release, links to the release notes, the full
  changelog and backups, and the command that updates your installation (the installer's way first, with your
  folder; also Windows and Compose/Portainer), ready to copy. Deplex asks github.com only when you press the button,
  and it never updates itself: it has no access to Docker. `DEPLEX_UPDATE_CHECK=off` hides it.
- **Release impact** in `docs/releases.json`, published with each release as `releases.json`. CI fails a release
  that adds a database migration, or removes an overlay or an installer option, without saying so there.
- **A database backup before every update** with the installer: saved in `backups/` next to `.env` before the
  version changes (the five newest are kept, readable only by you). If the backup fails, nothing is changed.
  `--no-backup` (Windows: `-NoBackup`) skips it. The installer also writes `DEPLEX_INSTALL_METHOD` and
  `DEPLEX_INSTALL_DIR` for the update check.

### Fixed

- **`--add-overlay` works with a real release.** Releases only carried the reverse proxy's and Radiopaja's overlays,
  so adding e.g. `nvidia` or `livetv` (0.16.0) stopped with "no such file". Every overlay is now part of the release
  and its checksums, and CI checks that each name the installer accepts is there. If such a failed run left the name
  in `COMPOSE_FILE`, running the installer of this release fixes it; a missing overlay file now also puts
  `COMPOSE_FILE` back as it was.

## [0.17.0] — 2026-12-06

### Fixed

- **4K films with ASS/SSA subtitles (anime) no longer stall in the browser.** The browser's device profile did not
  accept ASS, so Jellyfin burned the subtitle into the picture, and the whole video had to be re-encoded on the
  server (a 4K HEVC film is far too much for a CPU). This happened even with subtitles off, because the file's
  default subtitle was burned in. ASS and SSA are now delivered as subtitles: Chrome and Edge play such a film
  directly, Safari only repackages it.
- The "forced" mark in the subtitle menu was always in Finnish ("pakotettu").

### Added

- **ASS/SSA subtitles are drawn in the browser as authored** (signs where they belong, styles and the file's
  embedded fonts), like in Jellyfin's own web app, with JASSUB (libass as WebAssembly). The library loads only when
  such a track is chosen. If it cannot start (an old browser, WebAssembly blocked), the same track is shown as plain
  WebVTT. Subtitle timing (±0.25 s) works for both. The TV and phone apps get the WebVTT version instead of a
  burned-in picture.
- **The subtitle menu shows more:** language and the track's own name ("English – Signs"), forced, SDH, default,
  the format (ASS, SRT, PGS) and whether it is a separate file. Before, two English tracks were both just "English".

### Security

- The page's Content Security Policy allows `'wasm-unsafe-eval'` (compiling WebAssembly, needed for the subtitle
  renderer). JavaScript `eval` stays blocked.

## [0.16.0] — 2026-12-06

### Added

- **Turning parts on later** with the installer: `--add-overlay NAME` and `--remove-overlay NAME` (Windows:
  `-AddOverlay`, `-RemoveOverlay`) for GPU transcoding (`nvidia`, `intel`), live TV (`livetv`, `livetv-fi`,
  `livetv-teksti`, `adbreaks`) and Sonarr and Radarr (`arr`, `sonarr`; `sonarr` brings `arr`). An added or
  removed overlay is checked with `docker compose config` before anything restarts; if it needs settings first,
  nothing changes. The table in docs/install.md lists every part and how to turn it on later.
- **An example podcast** in Radiopaja: the European Parliament's research service (EPRS) policy podcasts
  (© European Union, reuse allowed with the source named). It is added once; an administrator can remove it on
  the Podcasts tab and it is not added again. `DEPLEX_RADIO_EXAMPLE_PODCASTS=` (empty) adds none, other feed
  addresses add those instead. Radiopaja still comes with no radio channels.
- Radiopaja 0.6 in `deplex-radio` (`RADIOPAJA_SEED_PODCASTS`).

### Fixed

- The installer no longer drops overlays from `COMPOSE_FILE`. Since 0.14.0 every run rewrote it with only the
  reverse proxy's and Radiopaja's files, so an overlay added by hand (e.g. `compose.nvidia.yaml` or live TV) was
  lost on the next update. Overlays in `COMPOSE_FILE` are now kept and their files refreshed from the release, so
  they match the new `compose.yaml`; a file of your own is kept as it is. If an update already dropped yours,
  add it back with `--add-overlay`.

## [0.15.0] — 2026-12-06

### Changed

- **Radiopaja's three parts are chosen separately**: the song recorder, live radio and podcasts. When you turn
  Radiopaja on, the installer first shows a reminder (check the laws and regulations where you live about recording
  broadcasts; you are responsible for how you use your own server) and then asks about each part: song recorder
  (default no), live radio and podcasts (default yes). New options `--radio-live` and `--radio-podcasts`
  (Windows: `-RadioLive`, `-RadioPodcasts`) next to `--radio-recording`; choosing none keeps Radiopaja off.
- The song recorder is now **off by default** (`DEPLEX_RADIO_RECORDING=0` in `compose.radio.yaml`). An existing
  installation keeps its own setting.
- The Radiopaja page shows only the parts that are on; turned-off parts answer 403 in the core and in Radiopaja
  (`DEPLEX_RADIO_LIVE`, `DEPLEX_RADIO_PODCASTS`). Channels stay available to the song recorder when live radio is off.
- Approving Radiopaja channels and podcasts in the administration no longer needs the song recorder.
- Radiopaja 0.5 in `deplex-radio`. Song recognition with Shazam stays off by default, and Radiopaja still starts
  with no channels.

## [0.14.0] — 2026-12-06

### Added

- **Radiopaja** (optional, `deploy/compose.radio.yaml`, new image `deplex-radio`; see [docs/radio.md](docs/radio.md)):
  a *Radiopaja* page with **live radio** and a guide (now playing and the last 7 days), **podcasts** as RSS
  subscriptions with the listening position remembered per profile, and **songs recorded from the radio**: a wished
  song is recorded into the music library *Radiopaja* when it plays on one of your channels. Adults add channels and
  podcasts; a new server waits for the administrator's approval. Kids' profiles do not see Radiopaja.
  - **Recording is a switch you can turn off** (`DEPLEX_RADIO_RECORDING=0`, installer `--radio-recording off`):
    live radio and podcasts stay. Before recording is turned on, the installer reminds you to check the laws and
    regulations where you live about recording broadcasts; you are responsible for how you use your own server.
  - No internet download: songs are only ever recorded from your own channels. Song recognition with Shazam is off by
    default (`DEPLEX_RADIO_SHAZAM=1` turns it on); the channels' own *now playing* information is used.
  - Installer: `--radio on|off` and `--radio-recording on|off` (Windows: `-Radio`, `-RadioRecording`); the key
    between the core and Radiopaja is generated, and only the core can reach Radiopaja.
- **Missing episodes** on series pages (optional, `deploy/compose.sonarr.yaml` with `compose.arr.yaml`): aired,
  monitored episodes that are not in the library show dimmed in the episode list, and **Request missing episodes**
  starts Sonarr's search. The bridge holds Sonarr's key and passes only four calls; kids' profiles cannot request.
- **Subtitle timing** in the player's subtitle menu: earlier or later in 0.25-second steps, remembered for this
  device and title. In the browser, the TV app, the phone app and the lightweight Samsung app.
- **Remote control for the Android TV app** when you play to it from the browser or the phone: pause, play, seek,
  subtitles and audio track (older TV app versions: stop only).
- Long descriptions on the title page show three lines with **Read more**.

### Changed

- Database migrations 0035 (song wishes) and 0036 (Radiopaja sources, servers and podcast positions).
- `deplex-arr-bridge` also listens on port 8989 (Sonarr), answering only the core's network and only with a key file;
  without `compose.sonarr.yaml` it answers 503 there and nothing else changes.
- Android TV app, phone app and the lightweight Samsung app: subtitle timing, missing episodes, remote control.

## [0.13.0] — 2026-12-06

### Added

- **Extras** on the title page of films and series: the library's own extras (behind the scenes, deleted scenes,
  featurettes, interviews …; for series also each season's extras), played in Deplex's player, and through Seerr the
  title's other videos from TMDb (behind the scenes, featurettes, clips, teasers). Those play from YouTube in the
  trailer window, which says so; their pictures come through the server, so opening the page does not reveal the
  viewer's address. Kids' profiles get no YouTube videos.
- **Scenes** in the player: the file's chapters with their names (generic names show as *Scene N*, intros and end
  credits by role), or automatic scenes every five minutes from the timeline preview images when a file has no
  chapters. In the browser, the Android TV app, the phone app and the lightweight Samsung app.
- **Copies of the same series in different folders show as one series**: the copy with the most episodes in lists,
  all copies' seasons and episodes on the series page, and *Next up* across the copies.

### Changed

- Android TV app, phone app and the lightweight Samsung app: extras and scenes.

## [0.12.0] — 2026-12-06

### Added

- **New for you.** A home row with new films, series and episodes from the profile's own libraries, and optional
  notifications on Android phones (*Settings → Notifications*): choose films, series, episodes (series you follow or
  all), albums and games, and quiet hours. The phone checks for new arrivals itself every few hours; nothing goes
  through Google or other outside services.
- **Your own ratings**: *Not for me*, *I liked it*, *I loved it* on the title page, on the TV and in the phone app.
  Ratings are visible only to the profile itself.
- **Recommendations on your own server**: *For you*, *Because you liked …* and *Because you watched …* rows, computed
  in the background from the profile's ratings and watching.
- **Privacy settings per profile** (*Settings → Recommendations and privacy*): what is collected and who can see it,
  turning viewing data collection off (no recommendations then), and deleting viewing data, with the choice to also
  delete ratings and playback positions. A main profile manages its children's settings.
- Cast and crew lists on the title page are short, with *Show all*.

### Changed

- Database migrations 0033 (new arrivals and phone notifications) and 0034 (ratings, recommendations, privacy).
- Android TV app and phone app: ratings, and on the phone notifications of new arrivals.

## [0.11.0] — 2026-12-06

### Added

- **Fix a wrong match** (*Wrong film? / Wrong series?* on the title page, adult profiles): search by title, year or an
  IMDb/TMDb link and pick the right one. The title, description and pictures change for everyone, the fix is shown on
  the page with who made it, and it can be undone. Deplex keeps the fix if a library scan would undo it, and the
  administration lists the fixes (Matrix message to administrators when Matrix is set up).
- **Person pages.** Cast and crew on a title page are links: photo, years, place of birth, biography and their films
  and series in your libraries (as actor with the role, director, writer, producer). Search finds people too. Kids'
  profiles see only people with titles they are allowed to watch.
- **Library filters**: several genres, decade and year, age rating, HD/4K, audio and subtitle language (films),
  studio or TV network. Active filters show as chips with a clear button.
- **Collections** (TMDb collections such as film series) as their own view, with names, descriptions and pictures
  through Seerr; only collections with at least two films the profile can see.
- **Live view for administrators** (*Administration → Live*, first section): playbacks, people online and data rate
  now, with graphs and history. Counts only: no names or titles.

### Changed

- Database migrations 0031 (live view summaries) and 0032 (identification fixes).

## [0.10.2] — 2026-12-06

### Fixed

- **Transcoded playback of interlaced live TV recordings no longer stops after about six minutes.** Jellyfin's
  transcoding throttle paused ffmpeg for good on these recordings (their segments are longer than the playlist
  promises). Deplex writes Jellyfin's transcoding settings on every start, so the fix is in Deplex: throttling is
  now off, and old segments are still deleted.
- **No more silent playback of E-AC-3 (Dolby Digital Plus) audio in browsers that cannot decode it.** Jellyfin can
  offer direct play for a track the device cannot play; Deplex now checks the playing track's codec itself and asks
  for the audio to be converted (the picture is copied). If a browser claims a codec it then does not play, the
  player notices the missing sound after a few seconds and restarts that spot with converted audio.
- **Clicking or dragging on the player's timeline seeks again** in Chrome (the release of the pointer came before the
  change event, and the click was lost).

## [0.10.1] — 2026-12-05

### Fixed

Found in a clean installation test on a new computer (5 December 2026):

- **Installing again on the same computer** no longer leaves Deplex failing to start. The old database would be
  found with the new installation's new password; the installer now stops before changing anything and tells you
  how to keep the old data (`--dir` with the old folder) or delete it. Same in `install.ps1`.
- **Home videos in the setup wizard.** The wizard offers the *Home videos* type and picks it for folders named like
  `kotivideot` or `home videos`. Before, such a folder became a series library, and own videos were matched to
  unrelated titles on the internet. The type guess also looks one folder deeper (season folders → series, files →
  films).
- **Two libraries with the same name** (the same folder name on the main media folder and an extra disk) no longer
  end up as an unrecognised "Films2": the wizard names the extra disk's library "Films (extra disk 2)", and the
  server refuses two libraries with the same name.
- **The live TV recordings folder** is shown as locked in *Administration → Libraries*, no longer as a library you
  could edit or delete.
- **The server address in the wizard** no longer stays `localhost`, which TVs and phones cannot reach: the installer
  passes this computer's home network address (`DEPLEX_LAN_URL`), the wizard suggests it and warns if the address
  would only work on this computer. The installer's last lines show the real address.
- Children's profiles no longer list home videos libraries (they have no age rating, so a child sees nothing in
  them); the profile editor does not offer them for children.
- The examples under Radarr, Seerr and RomM show their own addresses, not Sonarr's.
- The warning never to forward Deplex's port shows the port in use, not always 8080.
- "1 elokuva", "1 film", "1 kirjasto": singular forms.
- The setup token step says the installer printed the token and copied it to the clipboard.
- The idea forwarding marker says *Opened on GitHub*, since Deplex cannot know whether the issue was submitted.
- Texts about live TV fallbacks and kiosk tuners no longer mention one Finnish broadcaster.
- Accessibility: the settings page, the setup wizard, the login page and the invitation page no longer have a
  landmark `main` inside another.

## [0.10.0] — 2026-12-04

### Added

- **Suggest an idea.** A new item under *Report a bug* in the profile menu: write an idea and, if you like, what
  it is about. No technical details are attached. Ideas appear in **Administration → Tasks → Ideas**, next to bug
  reports, with the same statuses and notes.
- **Send to the developers.** On a bug report or an idea in Administration → Tasks: Deplex shows what would be sent
  (the text, the version and technical details without names, titles, addresses or identifiers) and opens a
  ready-made GitHub issue in your browser, which you check and submit with your own account. Deplex holds no GitHub
  key and sends nothing itself; reports never leave your server unless you do this. `DEPLEX_FEEDBACK_REPO` points a
  fork to its own repository. Issue forms *Bug* and *Idea* in the repository.

## [0.9.0] — 2026-12-04

### Added

- **Administration → Libraries.** Add, rename and remove libraries, and add or remove their folders, without the
  setup wizard. A folder browser shows your media folders; a folder belongs to one library. Libraries from
  `DEPLEX_LIBRARIES` are shown locked. Removing never touches the files (the media is mounted read-only).
  Guide: [docs/libraries.md](docs/libraries.md).
- **Extra disks.** `DEPLEX_MEDIA_PATH_2`, `_3` and `_4` mount up to three more folders or disks read-only
  (`/media2` … `/media4`); the installer asks for them and takes `--media-extra PATH` (PowerShell `-MediaExtra`).
  Unset places are empty volumes, so existing installations and Portainer stacks work unchanged.
- **Home videos** library type: a film library that looks nothing up on the internet; titles come from the file names.
- **Who sees each library.** Per library: the profiles with *All shared libraries*, and each profile of every
  account. A new library is visible only to administrators until you share it, so adding e.g. adult films does not
  show them to the family. Another account's main profile is a ceiling for that account's other profiles.
- **Private libraries.** A library can be marked private: it is left out of every profile's normal view (search,
  Continue watching and recommendations never see it) and opens from the profile menu with the account's private PIN,
  the same PIN as private channels. The private view has its own watching history, locks after 30 minutes, and is not
  shown on TVs, in statistics or in bug reports. Child profiles cannot be given private libraries.
- **The version in the profile menu.** The menu under your profile picture (settings, bug report, administration,
  switch profile, sign out) now ends with *Deplex 0.9.0 · What's new*, which opens the release notes.

### Changed

- *All libraries* in a profile is now **All shared libraries**: every library shared with everyone, also later ones.
  Before 0.9.0 nothing is restricted, so existing profiles see what they saw before.
- Unticking every library of an adult profile now really hides them all (before, an empty selection meant all).
- An account's main profile keeps the libraries the administration chose for it when the profile is edited.

## [0.8.0] — 2026-12-04

### Added

- **A ready reverse proxy for your own domain.** On level 3 the installer now asks how your address reaches Deplex:
  - *First time*: it sets up the bundled reverse proxy (`deploy/compose.edge.yaml`): Traefik with a free certificate
    from Let's Encrypt, http → https, HSTS and a rate limit, and CrowdSec, which bans scanning and attacking addresses.
    You only set up the DNS and forward ports 80 and 443. The installer checks that the ports are free, generates the
    keys and waits for a trusted certificate.
  - *I already run Traefik*: Deplex joins your Traefik's network (`compose.traefik.yaml`).
  - *Another reverse proxy*: Deplex listens only on this computer, as before.

  New options `--proxy`, `--domain`, `--email` and `--traefik-network|resolver|entrypoint` (PowerShell `-Proxy`, …).
  The overlays are release files, checked against `SHA256SUMS` like `compose.yaml`.
- **New image `deplex-edge`**: Traefik 3.7 with the CrowdSec bouncer plugin built in, so Traefik never downloads it
  at start. Traefik has no access to Docker; its routes come from a file in the image.
- **Administration → Status → Security of your address** (with the bundled proxy): the certificate's issuer, expiry
  and whether browsers trust it, and CrowdSec's state and number of banned addresses. Read only: Deplex's CrowdSec key
  cannot ban or unban.

### Changed

- **The example channel is an ordinary channel source.** EbS is now a row in *Administration → Status → Channel
  sources* like your own list: its name, M3U address, stream count and guide are shown and can be changed or
  removed, and *Open file* shows what the M3U list and the XMLTV guide look like. The setup wizard shows the row it
  adds. Installations from 0.6 and 0.7 show their example as such a row.
- **Each channel source can have its own programme guide** (XMLTV address or file), beside the shared guide.
  `DEPLEX_LIVETV_TUNERS` takes it as an optional fifth field: `Name|type|source|streams|guide`.
- The example's M3U list can be opened at any time; its guide is fetched from the Commission only while the row is
  in use.

## [0.7.1] — 2026-12-04

### Fixed

- **The example channel's guide was mostly empty.** The European Commission's schedule lists only the day's live
  programmes (three or four), and EbS shows recordings and background footage in between. The gaps are now filled
  hour by hour with *EbS – EU news and recorded events*, so the guide always shows something. The filled guide arrives
  with the next nightly guide refresh.

## [0.7.0] — 2026-12-04

### Added

- **Away from home: three levels.** A new guide, [docs/remote-access.md](docs/remote-access.md), with diagrams:
  at home only, through a VPN (Tailscale, NetBird, Headscale, WireGuard), or at your own https domain behind a
  reverse proxy with CrowdSec, two-factor sign-in and single sign-on through OpenID Connect (not forward-auth).
- **The installer warns and asks the level.** `install.sh` and `install.ps1` start with a warning never to forward
  Deplex's port to the internet and ask how Deplex will be used. *Domain* makes Deplex listen only on this computer
  (`127.0.0.1`) for a reverse proxy; *VPN* adds the VPN's network to `DEPLEX_HOME_NETWORKS`. New options
  `--access`, `--bind` and `--vpn-network` (`-Access`, `-Bind`, `-VpnNetwork`). On Linux, a public IPv4 address on
  the machine (a rented server) brings a strong warning and makes *domain* the default.
- **Setup wizard:** the address step opens with the same warning and shows the three levels with small diagrams,
  preselected from the installer's choice, each with its own guidance and a link to the guide.
- `DEPLEX_BIND` (the host address the port listens on, default `0.0.0.0`) and `DEPLEX_ACCESS` in `compose.yaml`;
  the Portainer template has a *Listen address* field.

## [0.6.0] — 2026-12-04

### Added

- **Live TV and recording without a tuner device.** The administration card is now *Channel sources*: a channel
  list (M3U) is the default source, an HDHomeRun-compatible tuner is optional. Recording works with either.
- **Live TV step in the setup wizard**, with an **example channel** selected by default: *EbS*, the European Union's
  TV service (European Commission), with audio in 27 languages and a programme guide built from the Commission's
  schedule. The stream and guide are fetched from the Commission only when the example is on; it can be removed in
  *Channel sources* and is never added back by an update. EU-owned EbS content is licensed under CC BY 4.0
  (see `docs/live-tv.md`).
- `DEPLEX_INTERNAL_URL` (default `http://deplex:8080`): the core's address as the media engine sees it.

## [0.5.0] — 2026-12-03

### Added

- **One-command install** for macOS and Linux (`install.sh`) and Windows (`install.ps1`), attached to every release:
  checks Docker, downloads the release's `compose.yaml` and checks it against `SHA256SUMS`, asks for the media
  folder, writes `.env` with a random database password, starts Deplex, and opens the setup page with the setup
  token on the clipboard. Running it again updates to the latest release and keeps the settings.
- Releases now also carry `compose.yaml`, `install.sh` and `install.ps1`, all listed in `SHA256SUMS`.

### Fixed

- On a machine or Docker Desktop with fewer than 4 CPUs, Docker refused to start Jellyfin (its default limit is 4
  CPUs). The install scripts now set `DEPLEX_JELLYFIN_CPUS` to the number of CPUs; the configuration guide tells how
  to do it by hand.

## [0.4.0] — 2026-12-03

### Added

- **ARM64 images.** Every image is now published for `linux/amd64` and `linux/arm64`, built natively on each
  platform: Deplex runs on Apple Silicon Macs (without Rosetta), Raspberry Pi 4/5 and ARM servers.
- **Mac and Windows guide** ([docs/mac-windows.md](docs/mac-windows.md)): running the server with OrbStack or
  Docker Desktop, and what differs from Linux (no GPU transcoding on a Mac, sleep).
- **Install as an app** under *Settings → This device* on a computer (Mac, Windows and Linux): an install button in
  Chrome, Chromium and Edge, and the steps for Safari. Deplex then opens in its own window from the Dock, the Start
  menu or the Linux app menu.

## [0.3.2] — 2026-12-03

### Added

- **RomM in the services step and in Administration → Status**, like Sonarr, Radarr and Seerr: address, an https
  address games open from, and a read-only API token. *Connect* checks the token, and the games rows turn on at once
  without a restart. The `DEPLEX_ROMM_*` stack variables still work and lock the card.

## [0.3.1] — 2026-12-03

### Security

- `pin-project-lite` 0.2.17 → 0.2.19. Versions 0.2.17 and 0.2.18 were yanked on 2026-12-02 for a bug that could break
  Rust's drop guarantee; 0.2.19 fixes it. The 0.3.0 release has no app downloads because the release check stopped
  on this; use 0.3.1.

## [0.3.0] — 2026-12-02, the first public release

Deplex is the open-source release of a family media server that has run privately since October 2026 as
"media-alusta" 0.1.0-beta.1 … beta.42. 0.3.0 makes it installable by anyone.

### Added

- **Local accounts:** username or email with a password (Argon2id), optional TOTP two-factor sign-in, password
  change, sign-in rate limit. OpenID Connect is now optional.
- **Setup wizard** (`/setup`): one-time setup token from the log, language, administrator account, engine check,
  library folders. A glass window with a fixed footer (Back · progress dots · primary button), phone-first and
  shared with the sign-in and invite pages.
- **Light and dark appearance** for the setup, sign-in and invite pages: an *Automatic / Light / Dark* switch at the
  top. Automatic (the default) follows the device setting; the choice is remembered in the browser.
- **Family invites:** single-use links valid for 7 days; each invitee gets an account and a main profile.
- **Configuration for everyone:** `DEPLEX_*` variables, libraries from the wizard or `DEPLEX_LIBRARIES`, generated
  keys in `/data/secrets`, English as the default language (seven languages in total).
- **Deployment:** `deploy/compose.yaml` that runs as is (CPU transcoding), overlay files for NVIDIA and Intel/AMD
  transcoding, the live TV guide containers and Traefik, a Portainer App Template and `.env.example`. Optional integrations
  (Seerr, OpenSubtitles, Matrix) and host folders for live TV can be set as stack variables.
- **Images and CI:** `ghcr.io/nrahkko/deplex`, `deplex-epg`, `deplex-epg-fi`, built by GitHub Actions, signed with
  cosign, with SBOM and provenance; distroless core image running as uid 10001 with a read-only root. CI also builds
  the Android TV app.
- **Android TV app:** generic application id `io.github.nrahkko.deplex.tv`; the public build asks for the server
  address. Own builds set the id, address, name, language and signing key in a properties file.
- **Documentation:** README, installation, configuration, live TV, TV app, development and security guides.

### Added in 0.3.0-pre.4 (21 November 2026)

- **Phone and tablet app** (`mobile/`, Android 8+): home, libraries, search, live TV, music in the background,
  downloads, skipping, requests and *To TV*. The public build asks for the server address; own builds set the id,
  address, App Links host and signing key ([docs/mobile-app.md](docs/mobile-app.md)). CI builds an unsigned APK.
  `DEPLEX_ANDROID_CERT_SHA256` / `DEPLEX_ANDROID_APP_ID` publish `/.well-known/assetlinks.json`.
- **Lightweight app for older Samsung TVs** (`tizen/`, Tizen 4.0+): updates itself from `/kevyt/` on the server.
- **Kiosk mode for shared TVs:** live TV only with one profile's limits, guest sign-in with a code, a limit on antenna
  channels (`DEPLEX_KIOSKI_VIRITTIMET`, `DEPLEX_KIOSKI_VIERAS_IDLE_MINUTES`).
- **Permission prompt on the TV** when another account casts to it (*Allow once / Always allow / Decline*);
  *Always allow* can be withdrawn under Devices.
- **Passkeys** (Face ID, fingerprint) for opening a profile, in the browser and the phone app.
- **Recordings recognised as films** through Seerr/TMDB, with a manual correction dialog; an empty series folder is
  removed after its last recording is deleted, and deleting a recording deletes the file.
- **Commercial-break view during live TV:** blur and mute until the channel logo returns; optional automatic start
  on measured channels (`DEPLEX_LIVETV_AUTOKATKO`).
- **Subtitles for antenna channels** and a fix for mislabelled HE-AAC audio: `compose.livetv-teksti.yaml` with the
  new `deplex-teksti` image; `DEPLEX_LIVETV_TEKSTITYS`. Subtitles on antenna channels also in the apps (the profile's
  subtitle setting is used when no choice is made).
- **Settings reorganised:** five sections (Profile and appearance, Playback, This device, Sign-in and security,
  Family) with an overview and search; server administration on its own page (`/yllapito`). Old links redirect.
- **Intro for TVs** (the TV app shows the intro before films and first episodes), phone app download in Settings.
- **TV app 0.1.0-beta.48:** kiosk, permission prompt, intro, new settings layout; remote play also from the profile
  picker.

### Changed in 0.3.0-pre.4

- **Deplex's own database migrations are numbered from 1001**, so that media-alusta's numbers (0027–0030) stay the
  same. 0.3.0-pre.3's `0027_jarjestelma` is renumbered to 1001 automatically at start (content unchanged).

### Added in 0.3.0-pre.3 (9 November 2026)

- **Settings in the browser** (stored in the database; API keys and passwords encrypted with the core's key; take
  effect immediately): address, Sonarr, Radarr, Seerr, OpenSubtitles, live TV tuners, hardware transcoding, OpenID
  Connect and feature switches. Settings given as environment variables are shown locked and always win.
- **Setup wizard:** media folders are listed through the media engine (they were not visible to the core before),
  then optional Sonarr/Radarr/Seerr, then the server address with a short guide to domains, Let's Encrypt
  certificates, reverse proxies (Traefik, Caddy, Nginx Proxy Manager), CrowdSec and port forwarding.
- `DEPLEX_PUBLIC_URL` is optional. Without an address, same-origin requests are accepted by host.
- **Hardware transcoding:** the media engine reports which GPU devices it sees; the mode can be chosen in Settings.
- **Feature switches:** casting (Chromecast and the TV app), download as file, Android TV and mobile app links.
- Seerr users are listed so that family requests go to a request-only user.
- Restart button for settings that need one (tuners).

### Added in 0.3.0-pre.2 (9 November 2026)

- **Download as file** on film and episode pages (adult profiles in a browser): a signed link to the original file,
  for watching offline in another player. Kids' profiles, TVs and devices get 403.
- **Wide cards:** the picture starts playback, the title opens the details page.
- Timeline previews: `If-None-Match`/304 for sprite sheets, negative answers cached, `DEPLEX_TRICKPLAY=0` also
  removes the nightly schedule; the Jellyfin task list explains when the engine is not ready yet.
- `deplex-arr-bridge` answers the configuration request that Sonarr 4.0.20's *Test* button makes (tested with
  Sonarr 4.0.20.3014).

### Added in 0.3.0-pre.1 (8 November 2026)

- **Plugins with API keys:** `DEPLEX_MODULES` entries can carry an API key (`DEPLEX_MODULE_KEY_<ID>`, its `_FILE`
  form or `avain_file=`). The health check is sent with the key in the service's own format (`X-Api-Key` for
  Sonarr/Radarr/*arr and Immich, `Bearer` for RomM, Nextcloud and AI services); a rejected key is shown in
  **Settings → Integrations**. New kinds `sonarr`, `radarr`, `arr`; icons by kind.
- **Sonarr and Radarr:** `compose.arr.yaml` with the `deplex-arr-bridge` image, and Jellyfin API keys created from
  **Settings → Integrations** (Jellyfin has no exposed interface).
- **Games rows from RomM:** *Latest games* and *Favourite games* on the home page, age-rating filter for kids'
  profiles; `DEPLEX_ROMM_URL`, `DEPLEX_ROMM_PUBLIC_URL`, `DEPLEX_ROMM_TOKEN`.
- **OpenID Connect for any provider:** `DEPLEX_OIDC_GROUPS_CLAIM` (nested claims such as `realm_access.roles`),
  `DEPLEX_ALLOWED_GROUPS=*` for providers without groups, RSA-PSS/ECDSA/EdDSA ID tokens, `client_secret_post`,
  ID tokens without `kid` when the provider has one key.
- **Home rows per profile**, Live TV row, hidden-row explanations.
- **Audio:** audio-language order per profile, audio description tracks recognised, language notice with a subtitle
  search shortcut.
- **Themes and appearance:** own accent colour, text size and density; eight landscape themes.
- **Intro before films and first episodes:** built-in Deplex ident, administrators' own videos and notice cards
  (`DEPLEX_ALKUTEEMAT`).
- **Commercial-break detection** for recordings (`compose.adbreaks.yaml`, `deplex-adbreaks` image) and skipping of
  ads, intros and credits in the web player.
- **Timeline preview images** (Jellyfin trickplay, nightly), `DEPLEX_TRICKPLAY`.
- `DEPLEX_LOG_DIR` for a log file that survives re-creating the container.

### Changed

- **`X-Real-Ip` is trusted only from `DEPLEX_PROXY_HOST`** (container name or IP; the Traefik overlay sets
  `traefik`). Without it no proxy is trusted. Fixes spoofing the home network from another container or, without a
  proxy, from the client.
- Jellyfin 12.4.20261026-211555, with a health check and a process limit.
- The TV app compares scheme, host and port before sending its device token.
- The Finnish guide container ships a default channel list and copies it on first start.
- Episode codes, file sizes and audio/subtitle language names follow the interface language.
- The TV app sends its device token only to paths under the configured server address.

### Security (release review, November–December 2026)

- An invite link could create several accounts when it was accepted many times at once; it is now claimed in one
  database update before the account is made.
- Wrong two-factor codes lock the account like wrong passwords (5 attempts, growing lock time).
- The Samsung app accepts only an https server address: it runs the code it fetches from the server.
- CI checks dependencies (`cargo audit`, `npm audit`) on every build; `url` 2.5.9 (RUSTSEC-2026-0592).
- Android TV and phone APKs in releases are signed with the project's release key; the certificate fingerprint is in
  [docs/mobile-app.md](docs/mobile-app.md).

### Removed

- Channel logo images: they are the broadcasters' trademarks. `deploy/livetv/logot/README.md` shows how to make the
  tiles for your own server.

### Deprecated

- `MEDIA_*` environment variables still work as aliases of `DEPLEX_*` and log a warning. They will be removed in a
  future major version.

## 0.1.0-beta.1 … beta.42 (private, 18 October – 4 November 2026)

Pre-release history of the private installation, summarised:

- Profiles with PIN codes, kids' profiles with age limits and libraries; Jellyfin as a headless engine.
- Web player with direct play and HLS transcoding, versions of the same film, continue watching, My list,
  next-episode countdown, subtitle styles and height per profile.
- Live TV: tuners, XMLTV guides (including the Finnish tv_grab_fi container), recordings, users' own channels with
  approval, private channels, sharing and per-channel guides from iptv-org/epg.
- Chromecast control from the server, browser Remote Playback, the Android TV app with pairing, remote play from
  phones and automatic updates.
- Requests and trailers through Seerr, Matrix notifications, bug reports with diagnostics, watch statistics.
- Subtitle search and upload (OpenSubtitles.com, hash matching, optional background filling).
