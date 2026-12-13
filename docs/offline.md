# Offline viewing (downloads for travel)

Films and episodes can be downloaded to a device and watched without a connection: on a flight, at a cabin, on a
train. From 0.28.0 this works in the browser and in an app added to the iPhone or iPad Home Screen (or the Mac Dock), and
from 0.29.0 in the desktop app (into the app's own folder, played with mpv; see
[desktop-app.md](desktop-app.md#offline-downloads-0290)), and from 0.30.0 in the Sailfish OS app
([sailfish-app.md](sailfish-app.md#downloads-0300)). The Android phone app has its own downloads
([mobile-app.md](mobile-app.md)).

## How it works

1. **Download → To watch offline** on a film or episode page (adult profiles; not children's profiles, TVs or
   kiosks). From 0.33.0 there is one *Download* button: it offers the offline version and, when file downloads are
   allowed, the original file. **Download season** above a season's episodes adds all of them at once.
2. The server makes a **travel version** once: an MP4 that every phone plays. The picture is copied as it is when it
   already is H.264 or HEVC (most films; this takes about a minute), otherwise converted to H.264. 4K becomes 1080p.
   The sound is AAC stereo in the profile's audio language (**Settings → Playback**). Up to eight text subtitles come
   along as WebVTT, the profile's subtitle language first. Picture subtitles (PGS, DVD) do not.
3. The device downloads the video, the subtitles and the poster into its own storage. An interrupted download
   continues where it stopped.
4. **Downloads** (profile menu) shows what is ready, what is unfinished and how much room is left. Without a
   connection the app opens straight to the downloads. The position you reached is sent to the server when the
   connection returns, so *Continue watching* is right on your other devices too.

A travel version is shared by everyone who can see the film, so a second download does not convert again.

### iPhone and iPad

- Add Deplex to the Home Screen (Safari: **Share → Add to Home Screen**) and download from there. Downloads made in a
  Safari tab are not visible in the Home Screen app.
- Keep Deplex open while it downloads: iOS pauses downloads in the background. They continue when you return.
- iOS may remove downloads when the phone runs low on storage. The Downloads page checks every download when it
  opens and tells you if one has gone missing, so look at it before you leave.

## The server side

The `deplex-matka` container makes the travel versions. It is part of `compose.yaml` from 0.28.0 and is idle until
someone downloads. It has no network, runs as uid 10001 with a read-only root filesystem, and sees the media folders
read-only at the same paths as Jellyfin. The core writes a request into the shared `/matka` folder; the container
builds the ffmpeg command itself, so a request cannot run anything else. The image is built on the Jellyfin image, so
it shares its layers.

| Variable | Default | |
|---|---|---|
| `DEPLEX_MATKA` *stack* | `/matka` | `off` turns offline downloads off (the button disappears; the container stays idle). |
| `DEPLEX_MATKA_LIMIT_GB` *stack* | `200` | Total size of the travel versions. Above it, the versions unused for longest are removed. |
| `DEPLEX_MATKA_DAYS` *stack* | `60` | A version nobody has downloaded for this many days is removed. |
| `DEPLEX_MATKA_PATH` *stack* | the `deplex-matka` volume | A host folder for the travel versions instead, e.g. on a large disk. Give it to uid 10001: `sudo chown 10001:10001 /srv/deplex-matka`. |
| `DEPLEX_MATKA_ENCODER` *stack* | `libx264`, or the GPU overlay's | `libx264` (processor), `h264_nvenc` (NVIDIA, `compose.nvidia.yaml`) or `h264_vaapi` (Intel and AMD, `compose.intel.yaml`). A failed GPU job is retried on the processor. |
| `DEPLEX_MATKA_CPUS`, `DEPLEX_MATKA_MEM` *stack* | `2.0`, `2g` | Limits for the container. Conversions run one at a time at a lower priority. |

**Administration → Server settings → Offline downloads** lists the versions (queued, in progress, ready, failed), who asked
first, the space used and the limit, whether the container answers, and lets you remove a version (an unfinished one
is cancelled).

Removing a version on the server does not remove it from devices that have already downloaded it.
