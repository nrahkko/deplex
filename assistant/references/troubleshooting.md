# Troubleshooting

## Start with the facts

- **Connected:** `get_status`, `get_log`, then `get_tasks` or `get_playback`.
- **Agent:** `sh deplex-doctor.sh` (Windows: `deplex-doctor.ps1`). It only reads, and hides secrets, names and addresses.
- **Text:** ask the user to run the doctor script on the server and paste its output.

The script is in this skill's `scripts/` folder and in every release. Then: one cause at a time, the simplest first; one
change, then check. If two attempts do not help, stop, sum up what you know, and offer a bug report (`feedback.md`).

## Starting and signing in

| Symptom | Likely cause → what to do |
|---|---|
| `Docker refuses this user` | The user is not in the `docker` group → `sudo usermod -aG docker $USER`, sign out and in |
| `port 8080 is in use` | Another service → `--port 8090` |
| `an earlier installation's data is still here` | Old volumes. Keep them: `--dir OLDFOLDER`. Start over: delete them, only after a separate yes |
| `password authentication failed for user "deplex"` in the log | The database volume is from an earlier installation: same as above |
| `deplex` restarts again and again | `docker logs --tail 50 deplex`: a settings error names the variable |
| No setup token | It is printed only while setup is unfinished: `docker logs deplex 2>&1 \| grep "Setup token"` |
| The owner forgot the password or lost the two-factor device | On the server: `docker exec deplex /deplex reset-link USERNAME`. The user opens the link themselves |
| Sign-in does not stay after moving to https | The address under Administration → Server settings → Address must be exactly the one in the browser |

## Libraries

| Symptom | Likely cause → what to do |
|---|---|
| Empty library | The media folder must be the one that **contains** the subfolders. Check `DEPLEX_MEDIA_PATH` and Administration → Libraries |
| Some files are missing or unreadable | File permissions: Jellyfin must be able to read them. Check with `ls -l`; suggest a read permission, not `chmod 777` |
| Empty after a restart, media on a NAS | The network share was not mounted when Docker started → mount first, then `docker compose restart deplex-jellyfin` |
| New downloads appear only the next day | Normal without the Sonarr/Radarr bridge → `addons.md`, or *Scan libraries now* in Administration → Status |

## Playback

An administrator sees in the player how a stream plays and why; **Administration → Live** lists running streams.

| Reason shown | Meaning → what to do |
|---|---|
| `ContainerBitrateExceedsLimit` | A quality limit. Away from home the default is 1080p at 8 Mbit/s. At home: is the device seen as home? If `DEPLEX_HOME_NETWORKS` is set, it must contain the home network. Behind a proxy: is `DEPLEX_PROXY_HOST` right? |
| `AudioCodecNotSupported` | The browser cannot play the audio (TrueHD, DTS …). Only the audio is converted: light. The desktop app plays it directly |
| `VideoCodecNotSupported`, `VideoRangeTypeNotSupported` | The browser cannot show HEVC, AV1 or HDR → another browser, the desktop or TV app, or a GPU |
| `SubtitleCodecNotSupported` | Picture-based subtitles are burned in → choose text subtitles |
| It stutters while converting | The CPU is too slow → a GPU part, 720p, or the desktop app |

`DirectPlay` = the file as it is. `DirectStream` = repackaged, light. `Transcode` = converted, heavy.

## Away from home and https

| Symptom | Likely cause → what to do |
|---|---|
| No certificate with `edge` | The DNS name must point to the home's public address, and ports 80 and 443 must reach this computer. Test on mobile data. `docker logs deplex-edge` |
| Works outside but not at home | The router cannot loop back to its own address → use `http://<computer>:8080` at home, or a local DNS record |
| Everyone seems to come from one address, or home devices get low quality | `DEPLEX_PROXY_HOST` is missing or wrong → `--proxy other --proxy-host …` |
| 403 for one person | CrowdSec may have banned the address: Administration → Server settings → Address |
| TV or phone app cannot connect through the proxy | A sign-in wall (forward-auth) in front of Deplex → remove it, use OpenID Connect in Deplex instead |

## Other

| Symptom | Likely cause → what to do |
|---|---|
| Disk full | `docker system df`; the Jellyfin cache and recordings grow. `docker image prune` removes old images safely |
| An update failed | The installer stops before changing anything if the backup fails. Otherwise go back: `install.md` → Updating |
| AI search does not start | The model comes from huggingface.co: `docker logs deplex-ai-malli` |

Log messages are mostly in Finnish; translate them for the user. More: `docs/install.md` → Troubleshooting.
