# Phone and tablet app (Android)

The Android app (`mobile/`, Android 8 and newer) shows your **server's own interface** (0.23.0, hybrid), so a phone
or tablet has everything the browser has: home rows, libraries, search, people, collections, photos, Radiopaja,
settings and administration, in the browser's layout for the screen size. What a phone does better natively stays in
the app: the **video player** (direct play, picture in picture, timeline previews, skipping of ads and intros, **To
TV**), **live TV**, **music in the background** and on the lock screen, **downloads** for offline viewing, the
profile choice with PIN or fingerprint, and update notices.

How it fits together:

- The app pairs with the server as before. It then opens the interface with a one-time code from its own device
  session (`POST /api/laite/verkkoistunto`, then `GET /auth/laite-siirto` with the code in a header), so you sign in
  once. The page gets the same account and profile as the app.
- The page asks the app for the native parts through `window.deplexAndroid`, which exists only on your server's
  address. Play, live TV, music and **Download** open the app's own screens; **Switch profile** and **Sign out** go
  through the app, so the page and the player always use the same profile.
- **Settings → This device → Phone app** on the page opens the app's own settings (server address, downloads,
  lock, updates) and **Downloads**.
- Without a connection the app shows its downloads as before.
- The page session is an ordinary browser session that is not "fresh": approving devices, PIN resets and
  administration ask you to sign in again, as in a browser after a while.

## Installing

Download `deplex-mobile-<version>.apk` from the project's GitHub Releases and open it on the phone (Android asks
once for permission to install apps from your browser or file manager). Or build your own copy (below). The public
build asks for your **server address** at first start (`media.example.org`, https only) and checks that a Deplex
server answers there; **Settings → Change server** in the app asks again.

Release APKs (phone and TV) are signed with the project's release key. Android installs an update only if it is
signed with the same key, so a release APK cannot be replaced by someone else's build. To check a download, compare
`sha256sum` with `SHA256SUMS` in the release, or the certificate with
`apksigner verify --print-certs deplex-mobile-<version>.apk`:

Release certificate SHA-256: `DA:6B:60:EC:85:27:47:E4:51:39:98:26:AE:CC:CD:CD:98:C0:68:FA:0D:08:D0:D5:20:C7:64:7B:76:FC:7F:11`

CI also builds unsigned APKs for every commit; Android does not install them as such.

The server can also offer the APK for download in **Settings → This device** on Android phones (see *Updates* below).

## Pairing

The app shows a code; approve it in a browser (**Open the approval page**), where you may be asked to sign in. Paired
phones are listed in **Settings → Family → Your devices** like TVs.

The profile can be opened with a passkey (Face ID, fingerprint) after it is set up in the browser under
**Settings → Sign-in and security**. Passkeys are bound to the server address (`DEPLEX_PUBLIC_URL` or the address set
in the browser), so set the final address before creating them.

## Updates

**From the release (0.31.0):** when the server is newer than the app, the app downloads the server's version
(`deplex-mobile-<version>.apk`) from the GitHub release, checks it against the release's `SHA256SUMS` and asks:
**Update now** or **Later**, with **What's new** — what was added, changed, fixed and removed in between, and the
release warnings. Nothing is installed until you tap **Update now**, and Android asks once more. **Later** hides the
question until the next version (**Settings → Updates** still offers it). The device key is not sent to GitHub, the
app is never offered an older version, and Android installs it only with the same signing key. Since 0.31.0 the
`versionCode` comes from the version number (`major × 1 000 000 + minor × 1 000 + patch`).

**From your own server (optional):** the same distribution as for the TV app ([tv-app.md](tv-app.md#automatic-updates-optional)): put `media-mobiili.apk`
and `media-mobiili.json` in the `DEPLEX_TV_JAKELU` folder. Phones are listed and published separately under
**Administration → Devices**.

## TV QR codes open the app (App Links)

A TV's pairing QR code (`/liita?koodi=…`) can open the app directly instead of the browser. This needs your own build
(the link host is part of the app) and the server must publish your signing certificate:

- build with `linkHost=media.example.org` (or `url=`, which sets it too);
- set `DEPLEX_ANDROID_CERT_SHA256` *advanced* on the server to the SHA-256 fingerprint of your signing certificate
  (`AB:CD:…`, several separated by commas) and, if you changed the application id, `DEPLEX_ANDROID_APP_ID`.

Without these the QR code simply opens in the browser.

## Building your own copy

Requirements: Java 17+, the Android SDK (platform 35) and the Gradle wrapper in `mobile/`.

```properties
# deplex-mobile.properties — outside the repository; pass with -PdeplexConfig=<file> or DEPLEX_MOBILE_CONFIG.
appId=org.example.deplex.mobile
url=https://media.example.org
linkHost=media.example.org
appName=Deplex
signing=/home/me/keys/deplex-signing.properties
```

```sh
cd mobile && ./gradlew assembleRelease -PdeplexConfig=$HOME/deplex-mobile.properties
```

Never change `appId` or the signing key after installing: Android updates an app only with the same id and key.
