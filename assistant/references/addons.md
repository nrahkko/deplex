# Optional parts

Add one part at a time: check what it needs → show the command → add → verify → next. Run the installer again in the same
folder; settings, database and media stay. If a part misses a setting, the installer stops before anything restarts.

PowerShell: `-AddOverlay NAME`, `-RemoveOverlay NAME`, `-Radio on`, `-AI on`, `-MediaExtra PATH`.

| Part | Needs first | Add | Verify | Remove |
|---|---|---|---|---|
| **NVIDIA GPU** for conversion | NVIDIA driver and Container Toolkit; `nvidia-smi` works | `--add-overlay nvidia` | Administration → Server settings shows the GPU; play something that converts | `--remove-overlay nvidia` |
| **Intel or AMD GPU** | `/dev/dri/renderD128` exists. AMD and old Intel: `DEPLEX_HWACCEL=vaapi` in `.env`. If access is denied: `DEPLEX_RENDER_GID` = the number from `getent group render` | `--add-overlay intel` | as above | `--remove-overlay intel` |
| **Another disk or folder** | the folder exists and is readable | `--media-extra /mnt/disk2` | Administration → Libraries lists it | edit `DEPLEX_MEDIA_PATH_2`–`_4` in `.env` |
| **Sonarr and Radarr update the library at once** | `docker network create deplex-arr`; Sonarr and Radarr joined to that network | `--add-overlay arr` | *Test* succeeds in Sonarr → Settings → Connect | `--remove-overlay arr` |
| **Missing episodes on series pages** | the row above; Sonarr reachable as `sonarr`; the key file `secrets/sonarr_bridge.conf` | `--add-overlay sonarr` | a series with a gap shows the count | `--remove-overlay sonarr` |
| **Radio, podcasts, song recorder** | the user has read the reminder: recording broadcasts can be restricted by local law, and the user is responsible | `--radio on --radio-live on --radio-podcasts on --radio-recording off` | *Radiopaja* appears in the menu | `--radio off` |
| **AI search by meaning** | about 1.5 GB of disk, 200–700 MB of memory | `--ai on` | Administration → Server settings → AI shows the index growing | `--ai off` (also deletes the model and its data) |
| **Commercial breaks in recordings** | live TV with recordings | `--add-overlay adbreaks` | *Skip ad* appears in a new recording | `--remove-overlay adbreaks` |
| **Programme guide for users' own channels** | users' own channel lists in use | `--add-overlay livetv` | Administration → Content → Channel sources → Guides | `--remove-overlay livetv` |
| **Finnish TV guide** | channels with the right `tvg-id` | `--add-overlay livetv-fi` | the guide fills in | `--remove-overlay livetv-fi` |
| **Subtitles for antenna channels** | a network tuner; `DEPLEX_TEKSTI_LAHDE` and `DEPLEX_TEKSTI_KANAVAT` in `.env` | `--add-overlay livetv-teksti` | subtitles can be turned on for the channel | `--remove-overlay livetv-teksti` |

## Without the installer's help: in Administration

These need no new container. The user does them signed in as the owner, under **Administration → Server settings**:

- **Download services:** Seerr, Sonarr, Radarr (address + API key), RomM (games), Immich (photos).
- **Live TV:** channel sources: live TV from an M3U list or an HDHomeRun tuner, with an XMLTV guide.
- **Subtitle search:** OpenSubtitles.com account.
- **Sign-in (SSO):** single sign-on through OpenID Connect (Authentik, Keycloak, Pocket ID, Authelia). Create an application in
  the provider with the redirect address shown on the page.
- **AI → Language model:** background on titles and tips, with a model in the own network or a cloud service. A cloud
  service gets the question and title details; each profile must accept it.
- **AI assistant:** the read-only connection for an AI tool.

The user types keys and passwords into Deplex, never into the chat.

## Sonarr and Radarr, step by step

1. `docker network create deplex-arr`, and add that external network to Sonarr's and Radarr's own compose files. This
   changes the user's other services: show the change and ask first.
2. `--add-overlay arr`.
3. In Deplex: **Administration → Status → Plugins**, *Jellyfin keys*: application `Sonarr` → *Create key*. Repeat for `Radarr`.
4. In Sonarr: **Settings → Connect → + → Emby / Jellyfin**: host `deplex-arr-bridge`, port `8096`, SSL off, the key,
   *Update Library* on → *Test* → *Save*. The same in Radarr.

Details for every part: `docs/install.md` → Other optional parts, `docs/live-tv.md`, `docs/radio.md`, `docs/ai.md`,
`docs/configuration.md`.
