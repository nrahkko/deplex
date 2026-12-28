# Android TV app

Deplex TV is a native app for Android TV and Google TV (Android 9 or newer): profiles and PIN codes, home rows,
libraries, search, playback with subtitles and audio tracks, the next-episode countdown, live TV with a programme
guide, recordings and channel buttons, and bug reports from the remote. It pairs with your server once and then stays
signed in.

The source is in [`tv/`](../tv) (Kotlin, Compose for TV, Media3).

## Installing

Android installs only signed apps, and updates only apps signed with the same key.

- **From a release:** download `deplex-tv-<version>.apk` from the project's GitHub Releases (signed with the project's
  release key; how to check a download: [mobile-app.md](mobile-app.md#installing)). On the TV, install the
  **Downloader** app from the Play Store, allow it to install unknown apps (Settings → Apps → Security &
  restrictions → Unknown sources), open the APK's address and install. Turn the permission off again afterwards.
- **From the Deplex desktop app** (0.25.0, Linux, Mac and Windows): menu **Deplex → Install on a TV…**. Turn on
  developer options and *USB debugging* (or *Network debugging*) on the TV, enter the TV's IP address and press
  **Install**; accept the connection on the TV (*Always allow from this computer*). The app downloads the TV app from
  the release of the same version, checks its checksum and signing certificate, installs and opens it. No `adb`
  program is needed. TVs that only offer *Wireless debugging* with a pairing code are not supported yet; use
  Downloader. Turn USB debugging off afterwards.
- **With adb** from a computer on the same network: enable developer options on the TV (Settings → About → press
  *Build* seven times), turn on network debugging, then `adb connect <tv-ip>:5555` and `adb install deplex-tv.apk`.
- **Your own build:** see [Building your own copy](#building-your-own-copy).

The APK built by CI for every commit is unsigned and cannot be installed as such; use a release or your own build.

## Pairing

1. Open Deplex on the TV. The public build asks for your **server address** first (`media.example.org`; https only)
   and checks that a Deplex server answers there.
2. The TV shows a code and a QR code. Scan the QR code with your phone, or open `<your server>/liita` and type the
   code, then **approve**. You may be asked to sign in.
3. The TV moves to *Choose a profile*. A main profile asks for its PIN; a main profile without a PIN cannot be
   opened on a TV until a PIN is set in the browser.

Paired TVs are listed in **Settings → Family**, where you can remove them. A TV signs out by itself after
30 days without use or 180 days in total (`DEPLEX_DEVICE_IDLE_DAYS`, `DEPLEX_DEVICE_MAX_DAYS`).

## Using the app

Since 0.44.0:

- **Side menu:** Home, Search, Live TV, your libraries and Settings. Press left from the content to reach it.
- **Libraries:** sort by title, year, date added, rating or length, and filter by category and age group. The choice
  and your place in the list stay until the profile changes or the app is closed.
- **Audio and subtitles before playback:** on the title's page, for a film or a video. For a series or a season you
  choose a language; hold **OK** on an episode to choose its tracks. The next episode keeps the choice.
- **Tracks from the file:** when the file plays as it is, the TV changes the audio track and shows the file's own
  subtitles, also picture-based ones (PGS, VobSub, DVB). The server does not convert the video for them, so the quality
  stays original.
- **Files the TV cannot play:** if the TV's player rejects a file, the server converts it and playback continues.
- **Slow connection:** the app buffers up to three minutes ahead and survives short network breaks. After two buffering
  stops within two minutes, or one longer than 8 seconds, playback continues from the same position at the next quality
  that really needs less data. Away from home the next playback starts at that quality for 6 hours.
- **Recordings:** Live TV → **Recordings** lists the recordings and the scheduled ones, and you can delete and cancel
  them there. In the programme guide, press **OK** twice on an upcoming programme to record it, and again to cancel.
- **Language:** the TV's menu language, or the one chosen with the flags on the pairing, profile and settings screens.
  Finnish, English, Northern Sámi (partly in Finnish), Swedish, Norwegian, German and Chinese; English for other
  languages. On a kiosk TV the guest's choice lasts for that visit.

## Playing from a phone to the TV

While Deplex is open on the TV, it appears in the browser's and the phone app's **To TV** menu for devices on the same
network. Choosing it starts playback on the TV with the sender's profile. The TV's own account and the accounts in
`DEPLEX_TV_CAST_ACCESS` (default: administrators) play straight away; other accounts get a prompt on the TV
(*Allow once / Always allow / Decline*).

## Kiosk mode (shared TVs)

A TV in a shared space (a cabin, a common room) can be switched to **kiosk mode** under **Settings → Family →
Devices**: it shows only live TV with one chosen profile's limits, without profiles, PINs or the library.

- Anyone can **sign in** on the kiosk with a code (the TV shows a code and a QR code; the guest approves it on their
  phone or in a browser, from the same network without a fresh sign-in). The guest session ends after
  `DEPLEX_KIOSKI_VIERAS_IDLE_MINUTES` (default 120) without use, or with *Sign out*.
- Casting to a kiosk TV always asks on the screen (*Accept / Decline*), also for the account that set it up: the
  person at the TV decides.
- `DEPLEX_KIOSKI_VIRITTIMET` *advanced* (0–16, default 2) limits how many antenna channels kiosk TVs may use at the
  same time, so that a kiosk cannot take all tuners. Internet channels do not count.
- Removing the profile ends the kiosk; the TV returns to pairing.

## Lightweight app for older Samsung TVs

Samsung TVs from 2018 on (Tizen 4.0) cannot run the web UI. `tizen/` contains a small packaged app for them: pairing,
profiles, home rows, search, libraries, recordings, live TV and playback. The packaged app fetches its newest version
from the server (`/kevyt/`), so it updates without reinstalling. Since 0.43.0:

- **Library:** sort by title, year, date added, rating or length, and filter by category and age group.
- **Audio and subtitles** can be chosen before playback: per film or episode as a track, per series or season as a
  language. The next episode keeps the choice.
- **Programme guide** at the top of the channel list.
- **Play on TV** from the phone app or a browser, as on Android TV. The TV is on the list while Deplex is open on it,
  and asks on the screen before another account's playback starts.
- **Slow connection:** after two buffering stops within two minutes, or one longer than 8 seconds, playback continues at
  a lower quality (1080p → 720p → 480p) from the same position. Away from home the next playback starts at that quality
  for 6 hours.
- **Language:** the TV's menu language, or the one chosen with the flags on the pairing, profile and settings screens.
  Finnish, English, Northern Sámi (partly in Finnish), Swedish, Norwegian, German and Chinese.

Not included: music, own channels, games, scheduling recordings and kiosk mode. For development see
[`tizen/LUEMINUT.md`](../tizen/LUEMINUT.md).

**Installing from a release (0.25.0):** each release has `deplex-tv-samsung-<version>.wgt`, a generic package that asks
for your server's address (https) on first start. Samsung TVs install only packages signed for that TV, so install it
with [Apps2Samsung](https://github.com/Apps2Samsung/Apps2Samsung), a separate open-source tool that creates the
Samsung certificate and signs the package for you:

1. On the TV: **Apps** → type **12345** → **Developer mode** on → **Host PC IP** = your computer's address → restart
   the TV.
2. In Apps2Samsung: choose the TV, **Custom .wgt** → the downloaded Deplex package → install.
3. Open Deplex on the TV and enter your server's address. *Settings → Change server* changes it later.

Deplex does not maintain Apps2Samsung. The desktop app's **Install on a TV…** window shows the same steps.

**Your own package** with the address built in needs Tizen Studio and a Samsung certificate:
`PALVELIN=https://media.example.org sh tizen/pakkaa.sh`. The address must be `https://`: the app runs the code it
fetches from the server, so a plain-HTTP address would let anyone on the network path run their own code on the TV.

## Update notice (0.31.0)

When the server is newer than the app and the server's own distribution (below) offers nothing, the TV downloads the
server's version (`deplex-tv-<version>.apk`) from the GitHub release, checks it against the release's `SHA256SUMS`
and asks on the home screen: **Update now** or **Later**, with a short list of what was added, changed, fixed and
removed, and the release warnings. A version from the release is never installed silently; **Later** hides the
question until the next version. The device key is not sent to GitHub, and Android installs it only with the same
signing key. Since 0.31.0 the `versionCode` comes from the version number (`major × 1 000 000 + minor × 1 000 + patch`).

## Automatic updates (optional)

The server can hand out new versions of the app. A TV checks at start, when Deplex returns to the screen and every
6 hours, downloads the update in the background and installs it when Deplex leaves the screen (Android 12 and newer:
without asking; Android 9–11: the TV asks once on the home screen).

1. Create a folder on the host with the new `media-tv.apk` and `media-tv.json`:

   ```json
   {"versionCode": 21, "versionName": "0.2.1", "sha256": "<sha256 of media-tv.apk>"}
   ```

   Copy the APK first and the JSON last.
2. Mount the folder read-only into the `deplex` container and point `DEPLEX_TV_JAKELU` at it (advanced variable):

   ```yaml
   services:
     deplex:
       environment:
         DEPLEX_TV_JAKELU: /tv-updates
       volumes:
         - /srv/deplex-tv-updates:/tv-updates:ro
   ```
3. In **Administration → Devices and apps**, mark one or two TVs as test TVs. They get the new version first; the rest get
   it when you press **Publish to all**. **Pause distribution** halts both.

Every update must have a higher `versionCode` and the same application id and signing key as the installed app.
Android cannot downgrade: fix a bad version with a newer one.

## Building your own copy

Requirements: Java 17+, the Android SDK (platform 35, build-tools 35.0.0) and the Gradle wrapper in `tv/`.

Settings come from a properties file **outside the repository**, passed with `-PdeplexConfig=<file>` or the
`DEPLEX_TV_CONFIG` environment variable. Without it you get the public build: application id
`io.github.nrahkko.deplex.tv`, name *Deplex*, the TV's menu language, no fixed server address, unsigned.

```properties
# deplex-tv.properties — Java properties: comments on their own lines only.
# Your own application id. Never change it after installing on TVs.
appId=org.example.deplex.tv
# Fixed server address: the TV does not ask for one.
url=https://media.example.org
appName=Deplex
# Default language: en, fi, se, sv, nb, de or zh. Leave out = the TV's menu language.
lang=en
# File with storeFile, storePassword, keyAlias and keyPassword.
signing=/home/me/keys/deplex-tv-signing.properties
```

```sh
cd tv
./gradlew assembleRelease -PdeplexConfig=$HOME/deplex-tv.properties
# → app/build/outputs/apk/release/app-release.apk
```

Create a signing key once (keep it and its password safe; a lost key means reinstalling the app on every TV):

```sh
keytool -genkeypair -keystore deplex-tv.p12 -storetype PKCS12 -alias deplex-tv \
  -keyalg EC -groupname secp256r1 -validity 10000 -dname "CN=Deplex TV"
```

Check the result before you hand it out:

```sh
$ANDROID_HOME/build-tools/35.0.0/aapt2 dump badging app-release.apk | head -1      # package name and version
$ANDROID_HOME/build-tools/35.0.0/apksigner verify --print-certs app-release.apk   # signing certificate
```

Single values can also be given directly: `-PdeplexAppId=…`, `-PdeplexUrl=…`, `-PdeplexAppName=…`, `-PdeplexLang=…`.

## Troubleshooting

| Symptom | Cause and fix |
|---|---|
| "Cannot reach the server" when pairing | The TV cannot reach the address, or it is not https. |
| "Set a PIN for the main profile in the browser first." | By design: a main profile without a PIN cannot be opened on a TV. |
| The TV returns to pairing by itself | The device was removed, unused for 30 days, 180 days old, or all the account's sessions were ended. |
| A film does not start, others do | `docker logs deplex`: the playback decision and the reason for transcoding are logged. |
| "App not installed" when updating | Different signing key or application id than the installed app. |
| The update does not install by itself | Settings → update status. On Android 9–11 or without the *install unknown apps* permission, the TV asks on the home screen. Is the TV a test TV, the version published, distribution stopped? |
