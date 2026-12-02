# Phone and tablet app (Android)

The Android app (`mobile/`, Android 8 and newer) is a native player for phones and tablets: home rows, libraries,
search, live TV, music in the background, downloads for offline viewing, timeline previews, skipping of ads and
intros, requests, and **To TV** (playback on a paired Deplex TV app with the phone's profile). Profiles, PIN codes,
home rows and administration stay in the browser; the app opens them there.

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
phones are listed in **Settings → Family → Devices** like TVs.

The profile can be opened with a passkey (Face ID, fingerprint) after it is set up in the browser under
**Settings → Sign-in and security**. Passkeys are bound to the server address (`DEPLEX_PUBLIC_URL` or the address set
in the browser), so set the final address before creating them.

## Updates

The same distribution as for the TV app ([tv-app.md](tv-app.md#automatic-updates-optional)): put `media-mobiili.apk`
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
