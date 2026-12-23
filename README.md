<p align="center"><img src="docs/images/home.webp" alt="Deplex home screen" width="900"></p>

# Deplex

**A self-hosted family media server.** Movies, shows, music and live TV for the whole household, with profiles
for every family member, an Android TV app and no telemetry. Deplex runs on your own server next to
[Jellyfin](https://jellyfin.org), which does the heavy lifting (library scanning, transcoding) as an invisible
engine. Deplex is what the family sees: accounts, profiles, PIN codes, age limits and a calm, fast interface.

The name says what it is for: *de-Plex* your home. Deplex is not affiliated with Plex Inc.

> **Status:** pre-1.0 (latest release on the [releases page](https://github.com/nrahkko/deplex/releases)). The code
> has run a real family's media server since October 2026; the public packaging is newer. Never
> forward its port to the internet: [docs/remote-access.md](docs/remote-access.md) shows how to use Deplex away from
> home, and [SECURITY.md](SECURITY.md) what protects it.

## What you get

- **Profiles like on a streaming service.** Each account has a main profile and as many family profiles as it needs.
  Kids' profiles have age limits and their own libraries; the main profile is protected by a PIN.
- **Libraries your way.** Add, rename, share and remove libraries in the administration, from several disks; choose
  who sees each one. Home videos without internet lookups, and private libraries that only open with a PIN
  ([docs/libraries.md](docs/libraries.md)).
- **Local accounts out of the box.** Passwords (Argon2id), optional two-factor codes (TOTP), invite links for
  family members and one-time password reset links. Single sign-on through any OpenID Connect provider (Authentik, Keycloak, Pocket ID, Authelia, …)
  is optional.
- **A setup wizard.** Language, administrator account, engine check and libraries in about five minutes, on a phone
  or a computer.
- **Watching.** Continue watching, My list, next-episode countdown, multiple versions of the same film, subtitle
  styles and height per profile, subtitle timing you can adjust while watching, subtitle search from
  OpenSubtitles.com and your own `.srt` files. Scenes (chapters) and extras on the title page.
- **Offline viewing.** *Download* saves a film, an episode or a whole season with its subtitles to the device (also an
  iPhone's Home Screen app) for a flight or a cabin; the server makes a version every phone plays
  ([docs/offline.md](docs/offline.md)).
- **Finding things.** Person pages for cast and crew, collections, library filters (genre, decade, age rating,
  HD/4K, audio and subtitle language, studio), *New for you* with optional phone notifications, your own thumbs up
  and down, and recommendations computed on your own server (with privacy settings per profile).
- **Live TV.** Works without a tuner device: an M3U channel list is enough (HDHomeRun tuners optional), with an XMLTV
  guide, recordings and series rules (through Jellyfin). The setup wizard offers a licensed example channel (EbS).
  Users can add their own M3U channel lists, with a guide from [iptv-org/epg](https://github.com/iptv-org/epg), and
  record programmes and whole series from them too.
- **On the big screen.** An Android TV app (pairing with a code or QR, automatic updates, kiosk mode for shared
  TVs), a lightweight app for older Samsung TVs, Chromecast control from the server and AirPlay/Cast from the browser.
- **On the phone.** An Android app for phones and tablets with downloads for offline viewing, music in the background,
  passkey sign-in to profiles and *To TV*.
- **Requests and notifications.** Optional Jellyseerr/Overseerr integration for requests and trailers, and Matrix
  messages about requests and shared channels.
- **Your own set of services around the core.** Plugin cards with API keys for whatever you run next to it (Sonarr,
  Radarr, RomM, Immich, Nextcloud, …), games rows from RomM, a bridge that lets Sonarr and Radarr update the
  library the moment a download finishes, and missing episodes on series pages that viewers can request from Sonarr.
- **Photos from [Immich](https://immich.app) (optional).** Memories from this day, a timeline, albums and people in a Photos section and on
  the home page. Each person adds their own read-only Immich key; other profiles see only the albums they are allowed
  ([docs/configuration.md](docs/configuration.md#photos-immich)).
- **Radiopaja (optional).** Three parts you choose separately: live internet radio with a guide, podcasts, and a
  song recorder for your own radio channels (off by default; check your local rules first) ([docs/radio.md](docs/radio.md)).
- **AI search by meaning (optional).** Find a film from a description (“the film about a lonely robot”) with a
  multilingual model that runs on your own server without internet access. Never added by itself; the administrator
  and each profile can turn it off, and `--ai off` removes it with its data ([docs/ai.md](docs/ai.md)).
- **Language model (optional).** Spoiler-free background and answers about a title, and *What should I watch?*
  tips from your own library, with a model in your own network (Ollama, LM Studio) or a cloud service you choose:
  the cloud needs the administrator’s confirmation and each profile’s consent ([docs/ai.md](docs/ai.md)).
- **AI assistant (optional).** Give your own AI tool the Deplex guide, and it helps you install, add parts, troubleshoot
  and report bugs, asking before every change. A read-only connection to your server is off by default
  ([docs/assistant.md](docs/assistant.md)).
- **Looks.** Each profile picks a look: the default Deplex look with its themes, or one of four other layouts
  (a sidebar, wide cards, library tiles and their own colours). The administrator can set one look for everyone and
  add looks of their own: a folder with colours, layout choices and CSS, no scripts ([docs/skins.md](docs/skins.md)).
- **Polish.** Home rows per profile, themes, timeline preview images, an intro before films, audio-language order,
  audio description tracks, and commercial-break skipping for recordings.
- **Seven languages:** English, Finnish, North Sámi, Swedish, Norwegian Bokmål, German and Chinese.

<p align="center">
  <img src="docs/images/setup-phone.webp" alt="Setup wizard on a phone" height="420">
  <img src="docs/images/profiles.webp" alt="Profile picker" height="420">
</p>
<p align="center">
  <img src="docs/images/title.webp" alt="Title page" width="49%">
  <img src="docs/images/library.webp" alt="Movie library" width="49%">
</p>

## Quick start

You need a machine with Docker (Linux on x86-64 or ARM64; a Mac or Windows PC also works, see
[docs/mac-windows.md](docs/mac-windows.md)), and a folder with your media in subfolders such as `movies/`,
`shows/` and `music/`.

**With one command** (macOS and Linux; it asks for your media folder, starts Deplex and opens the setup page):

```sh
curl -fsSL https://github.com/nrahkko/deplex/releases/latest/download/install.sh | sh
```

On Windows (Docker Desktop), in PowerShell:

```powershell
& ([scriptblock]::Create((irm https://github.com/nrahkko/deplex/releases/latest/download/install.ps1)))
```

Prefer to be guided? Attach [deplex-assistant.md](https://github.com/nrahkko/deplex/releases/latest/download/deplex-assistant.md)
to a conversation with your own AI tool and ask it to help ([docs/assistant.md](docs/assistant.md)).

Run the same command again later to update. You can also download the script, read it, and run it with
`sh install.sh --media /path/to/media`.

**With Portainer:** *Stacks → Add stack → Repository*, URL `https://github.com/nrahkko/deplex`, compose path
`deploy/compose.yaml`, then add the environment variables below. The [App Template](deploy/portainer-template.json)
does the same with a form.

**With Docker Compose:**

```sh
git clone https://github.com/nrahkko/deplex && cd deplex/deploy
cp .env.example .env        # set DEPLEX_MEDIA_PATH and POSTGRES_PASSWORD
docker compose up -d
docker logs deplex 2>&1 | grep "Setup token"
```

Open `http://<server-ip>:8080`, choose **Get started** and enter the setup token. The wizard asks for your media
folders, optionally [Sonarr](https://wiki.servarr.com/sonarr/quick-start-guide),
[Radarr](https://wiki.servarr.com/radarr/quick-start-guide) and [Seerr](https://docs.seerr.dev/getting-started/)
(links: their getting started guides), and the server address (with a short guide to domains, certificates
and reverse proxies). Everything else is in **Administration → Server settings**. The full guide,
including HTTPS, hardware transcoding and backups, is in [docs/install.md](docs/install.md).

| Required variable | Example |
|---|---|
| `DEPLEX_MEDIA_PATH` | `/srv/media` (mounted read-only) |
| `POSTGRES_PASSWORD` | a long random string, e.g. from `openssl rand -hex 24` |

## Documentation

| | |
|---|---|
| [Installation](docs/install.md) | Portainer, Docker Compose, the setup wizard, HTTPS, GPUs, updates, backups |
| [Away from home](docs/remote-access.md) | Three levels (at home, VPN, your own domain) with diagrams; why never to forward port 8080 |
| [Configuration](docs/configuration.md) | Every environment variable, single sign-on, integrations |
| [AI](docs/ai.md) | Search by meaning and the optional language model: adding, removing, turning off; privacy; your own model server |
| [AI assistant](docs/assistant.md) | Installing and looking after Deplex with your own AI tool: the guide, the skill, the troubleshooting script, the read-only connection |
| [Looks](docs/skins.md) | Choosing a look, one look for everyone, making and adding your own |
| [Libraries](docs/libraries.md) | Adding and sharing libraries, extra disks, home videos, private libraries |
| [Mac and Windows](docs/mac-windows.md) | Running the server on a Mac or a Windows PC, installing Deplex as an app (also on Linux) |
| [Live TV](docs/live-tv.md) | Tuners, guides, recordings, subtitles, commercial breaks, users' own channels, Chromecast |
| [Radiopaja](docs/radio.md) | Live radio, podcasts, recording wished songs (and turning it off), your responsibility |
| [Android TV app](docs/tv-app.md) | Installing, pairing, kiosk mode, Samsung TVs, building your own copy, updates |
| [Phone app](docs/mobile-app.md) | Installing, pairing, App Links, building your own signed copy |
| [Offline viewing](docs/offline.md) | Downloads for travel: how they work, iPhone tips, the travel-version container |
| [Desktop app (Linux, macOS, Windows)](docs/desktop-app.md) | Installing, playback with mpv, security, building |
| [Sailfish OS app](docs/sailfish-app.md) | Installing, pairing, video formats, building |
| [Development](docs/development.md) | Repository layout, building, tests |

## How it fits together

```
 browser / Android TV ──► deplex (Rust core + web UI) ──► deplex-jellyfin (engine, no published port)
                               │
                               └──► deplex-db (PostgreSQL, internal network only)
 optional: deplex-epg (own-channel guide), deplex-epg-fi (Finnish guide), your reverse proxy, OIDC, Seerr, Matrix
```

Only the core talks to Jellyfin: its port is not published and it sits on an internal Docker network, so the family
never needs a Jellyfin account. Container images are built by GitHub Actions, signed with cosign and come
with an SBOM: `ghcr.io/nrahkko/deplex`, `deplex-epg`, `deplex-epg-fi`.

## License

[GNU Affero General Public License v3.0 only](LICENSE) (`AGPL-3.0-only`). If you run a modified Deplex for other people over a network,
offer them the source of your version. Third-party notices: [NOTICE](NOTICE).
