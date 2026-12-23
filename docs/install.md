# Installing Deplex

This guide installs Deplex with Portainer or Docker Compose, runs the setup wizard and covers HTTPS, hardware
transcoding, updates and backups. Every setting is listed in [configuration.md](configuration.md).

## What you need

| | |
|---|---|
| A server | Linux with Docker 24+ (or Portainer on top of it). The published images run on **x86-64 (amd64) and ARM64** (e.g. Raspberry Pi 4/5). A Mac or a Windows PC works too: [mac-windows.md](mac-windows.md). |
| Memory | About 1 GB for Deplex and its database, plus 1–3 GB for Jellyfin while transcoding. |
| Your media | One host folder with subfolders, e.g. `/srv/media/movies`, `/srv/media/shows`, `/srv/media/music`. Deplex mounts it **read-only**. |
| An address | `https://media.example.org` behind a reverse proxy (recommended), or `http://<server-ip>:8080` for a home-network-only install. |

The stack has three containers: `deplex` (core and web UI, port 8080), `deplex-db` (PostgreSQL) and
`deplex-jellyfin` (the engine, no published port). Optional parts are **overlay files** next to
`deploy/compose.yaml`: GPU transcoding, live TV guides and Traefik. In Portainer you add them as
*Additional paths*; with Compose, as extra `-f` files or in `COMPOSE_FILE`.

## Quick install: one command

For a single machine with Docker (Linux, a Mac with OrbStack or Docker Desktop, Windows with Docker Desktop). The
script downloads the release's `compose.yaml`, checks it against the release's `SHA256SUMS`, asks for your media
folder, writes `.env` with a random database password, starts Deplex, and opens the setup page with the setup
token on your clipboard.

> [!WARNING]
> Never forward Deplex's port (8080) from your router to the internet. The installer asks how you will use Deplex
> (at home, through a VPN, or at your own https address) and sets it up for that; the guide for each level, with
> diagrams, is [remote-access.md](remote-access.md).

```sh
curl -fsSL https://github.com/nrahkko/deplex/releases/latest/download/install.sh | sh                  # macOS, Linux
```

```powershell
& ([scriptblock]::Create((irm https://github.com/nrahkko/deplex/releases/latest/download/install.ps1)))  # Windows
```

| Option (sh / PowerShell) | |
|---|---|
| `--media PATH` / `-Media PATH` | Your media folder; asked if not given |
| `--media-extra PATH` / `-MediaExtra PATH` | Another folder or disk for media (up to three; comma separated), seen as an extra disk in **Administration → Libraries** ([libraries.md](libraries.md#more-disks-or-folders)). Asked on a first install; on an update, adds it |
| `--dir DIR` / `-Dir DIR` | Install folder, default `~/deplex` (`%USERPROFILE%\deplex`) |
| `--port N` / `-Port N` | Web port, default 8080 |
| `--version vX.Y.Z` / `-Version vX.Y.Z` | A specific release instead of the latest |
| `--check` / `-Check` | Only check that this computer is ready (Docker, port, folders, disk); changes nothing (0.42.0) |
| `--yes` / `-Yes` | No questions (a first install then needs the media folder option) |
| `--access LEVEL` / `-Access LEVEL` | `home`, `vpn` or `domain` ([remote-access.md](remote-access.md)); asked on a first install, default `home`. On an update, changes the level |
| `--bind ADDR` / `-Bind ADDR` | The address Deplex listens on: `0.0.0.0` (default), `127.0.0.1` with `domain` |
| `--vpn-network CIDR` / `-VpnNetwork CIDR` | With `vpn`: networks that count as home, default `100.64.0.0/10` |
| `--proxy KIND` / `-Proxy KIND` | With `domain`: `edge` (install the bundled Traefik + CrowdSec), `traefik` (your own Traefik) or `other` ([remote-access.md](remote-access.md#level-3-your-own-domain)) |
| `--domain NAME` / `-Domain NAME` | With `domain`: your address, e.g. `media.example.org` |
| `--email ADDR` / `-Email ADDR` | With `edge`: Let's Encrypt's renewal warnings (optional, `-` for none) |
| `--edge-behind ADDR` / `-EdgeBehind ADDR` | With `edge`: another proxy at this address already has port 443 ([remote-access.md](remote-access.md#behind-another-proxy)); `none` turns it off |
| `--traefik-network`, `--traefik-resolver`, `--traefik-entrypoint` | With `traefik`: defaults `traefik`, `letsencrypt`, `websecure` (PowerShell `-TraefikNetwork`, …) |

**Updating:** run the same command again. It keeps your `.env` (password, media folder, port), moves
`DEPLEX_VERSION` to the new release, keeps the previous `compose.yaml` as `compose.yaml.previous`, and restarts
Deplex. Overlays (GPU transcoding, live TV, Traefik) are added the same way as below, with `COMPOSE_FILE` in `.env`.

If you prefer to read a script before running it: download `install.sh` (or `install.ps1`) from the release page,
check it against `SHA256SUMS`, and run it with `sh install.sh`.

## Option A: Portainer

1. **Stacks → Add stack.** Name: `deplex`.
2. **Build method: Repository.** Repository URL `https://github.com/nrahkko/deplex`, reference `refs/heads/main`
   (or a release tag), compose path `deploy/compose.yaml`.
3. **Environment variables → Advanced mode**, paste and edit:

   ```
   DEPLEX_MEDIA_PATH=/srv/media
   POSTGRES_PASSWORD=<a long random string>
   TZ=Europe/Helsinki
   DEPLEX_HOME_NETWORKS=192.168.1.0/24
   ```

   The full list with comments is [deploy/.env.example](../deploy/.env.example).
4. **Deploy the stack.** The first start downloads the images and takes a minute or two.
5. **Containers → deplex → Logs** and look for the line `Setup token: …`. Continue with
   [The setup wizard](#the-setup-wizard).

**App Template.** Instead of steps 1–3, add
`https://raw.githubusercontent.com/nrahkko/deplex/main/deploy/portainer-template.json` in
**Settings → App Templates → URL**. Deplex then appears under **App Templates** with a form for the same variables.

## Option B: Docker Compose

```sh
git clone https://github.com/nrahkko/deplex
cd deplex/deploy
cp .env.example .env
nano .env                       # DEPLEX_MEDIA_PATH and POSTGRES_PASSWORD at least
docker compose up -d
docker compose ps               # deplex and deplex-db should become "healthy"
docker logs deplex 2>&1 | grep "Setup token"
```

`docker compose` reads `.env` from the same folder as `compose.yaml`. Keep `.env` private: it contains the database
password.

## The setup wizard

Open `http://<server-ip>:8080` in a browser. A new installation shows **Hello → Get started**.

1. **Setup token.** Paste the token from the log. It proves that you are the person who started the server, and it
   stops working when the wizard is done. The same token is in the `deplex-data` volume as `secrets/setup-token`.
2. **Language** for the interface and for Jellyfin's metadata (each device can still choose its own language).
3. **Your name.** It becomes the administrator's main profile.
4. **Your sign-in:** a username and a password of at least 10 characters; email is optional.
5. **Media engine:** Deplex checks that Jellyfin is up. On a first start this can take half a minute.
6. **Your media:** the folders found under your media folder. Include or leave out each one, rename it and pick its
   type (movies, shows, music). Jellyfin starts scanning right away; large libraries take a while. Later you add,
   rename, share and remove libraries in **Administration → Libraries** ([libraries.md](libraries.md)).
7. **Your download services** (optional): connect Sonarr, Radarr and Seerr with their address and API key. Each is
   checked before it is saved. Seerr also asks which Seerr user family requests are sent as (pick one with only the
   *Request* permission). Skip this and do it later in **Administration → Server settings**.
8. **Server address.** The address you are using is filled in; an IP address and port work at home as they are. If
   you type a domain name, the wizard explains what else is needed: a DNS record, a reverse proxy that gets a free
   Let's Encrypt certificate (Traefik, Caddy, Nginx Proxy Manager), CrowdSec, and forwarding only ports 443/80 to the
   proxy. You can change the address later.
9. **All set**, then the home screen asks you to choose a PIN for your main profile.

Next steps in **Settings**:

- **Integrations → Server settings** (administrators): the address; Sonarr, Radarr and Seerr; subtitle search
  (OpenSubtitles.com); live TV tuners (HDHomeRun or M3U); hardware transcoding (Deplex shows which GPU the media engine
  sees and which overlay to add if none); sign-in through an OpenID Connect provider; and switches for casting,
  downloads and the TV/mobile app links. Saved settings take effect immediately; tuners also need a restart, which
  the page offers. Anything you set as a stack variable instead is shown locked and wins.

- **Profiles and devices:** add family profiles (kids' profiles get an age limit), set a PIN for the main profile,
  and under **Sign-in and security** turn on two-factor sign-in.
- **Settings → Family → Invites and accounts:** create invite links. Each invited person gets their own account and main profile.
  A link works once and for 7 days; send it privately.
- **A forgotten password (0.33.0):** in the same list of accounts, *Password reset link* gives a link for that
  account. The person opens it and chooses a new password; two-factor sign-in is switched off for the account and
  its sessions end. A link works once and for 24 hours. If the only administrator is locked out, make the link on
  the server instead: `docker exec deplex /deplex reset-link <username or email>`. Accounts that sign in through
  an OpenID Connect provider change their password there.

## HTTPS and reverse proxies

This section is the technical reference. Which level to choose (home, VPN or your own domain), with diagrams and a
checklist for publishing Deplex: [remote-access.md](remote-access.md).

Run Deplex behind a reverse proxy that terminates TLS and set the address to the https address (setup wizard,
**Administration → Server settings**, or `DEPLEX_PUBLIC_URL`). With
https, session cookies get the `Secure` flag and the `__Host-` prefix. A plain `http://` address works, but only use
it inside your home network.

The proxy must pass the client's address in the **`X-Real-Ip`** header and must overwrite any value the client sends.
Deplex uses it to tell home-network devices from outside ones (`DEPLEX_HOME_NETWORKS`). Traefik and the nginx
`proxy_set_header X-Real-IP $remote_addr;` line both do this; in Caddy use `header_up X-Real-Ip {client_ip}`.

Deplex trusts the header only from the proxy named in **`DEPLEX_PROXY_HOST`**: a container name in a shared Docker
network (the Traefik overlay sets `traefik`), an IP address, or `gateway` for a proxy running on the same computer
while Deplex listens only on `127.0.0.1` (the installer sets this with `--proxy other`). From any other address the
header is replaced with the connection's own address, so nobody can pretend to be at home. Examples for Caddy,
nginx, Nginx Proxy Manager and a proxy in front of another proxy:
[remote-access.md → Your own reverse proxy](remote-access.md#your-own-reverse-proxy).

**Traefik.** Add the overlay `deploy/compose.traefik.yaml` (Portainer: **Additional paths**;
Compose: `docker compose -f compose.yaml -f compose.traefik.yaml up -d`) and set:

| Variable | Example |
|---|---|
| `DEPLEX_HOST` | `media.example.org` |
| `DEPLEX_TRAEFIK_NETWORK` | `traefik` (the external network your Traefik is on) |
| `DEPLEX_TRAEFIK_ENTRYPOINT` | `websecure` |
| `DEPLEX_TRAEFIK_RESOLVER` | `letsencrypt` |
| `DEPLEX_PROXY_HOST` | `traefik` (default in the overlay: Traefik's container name) |

The overlay removes the published port 8080 and adds a rate limit (100 requests/s, bursts of 400).

**Caddy**, for example:

```
media.example.org {
	reverse_proxy 127.0.0.1:8080 {
		header_up X-Real-Ip {client_ip}
	}
}
```

If you publish Deplex to the internet, read [SECURITY.md](../SECURITY.md) first. Restricting `/api/admin` to your
home network at the proxy is a good extra layer.

## Hardware transcoding

Jellyfin transcodes on the CPU by default. For a GPU, add one overlay:

| GPU | Overlay | Acceleration | Notes |
|---|---|---|---|
| NVIDIA | `deploy/compose.nvidia.yaml` | `nvenc` | Needs the NVIDIA Container Toolkit on the host. |
| Intel | `deploy/compose.intel.yaml` | `qsv` | Passes `/dev/dri`. Set `DEPLEX_RENDER_GID` to the host's `render` group id if `video` is not enough (`getent group render`). |
| AMD, older Intel | `deploy/compose.intel.yaml` + `DEPLEX_HWACCEL=vaapi` | `vaapi` | As above. |

- **Portainer:** in the stack's repository settings, **Additional paths → Add file** → `deploy/compose.nvidia.yaml`.
- **Compose:** `COMPOSE_FILE=compose.yaml:compose.nvidia.yaml` in `.env`, then `docker compose up -d`.
- **Installer:** run it again with `--add-overlay nvidia` (Windows: `-AddOverlay nvidia`); see *Turning parts on later*.

The overlay also tells Deplex which acceleration to configure in Jellyfin. From 0.28.0 it also gives the GPU to
`deplex-matka`, which makes the travel versions for offline viewing ([offline.md](offline.md)).

### 4K HDR and Dolby Vision in the browser

UHD remuxes (4K HEVC, 50–80 Mbit/s, TrueHD or DTS-HD audio, often Dolby Vision) play best when the picture is
copied and only the audio is converted. Deplex tells Jellyfin what the browser can show, so:

| Browser | What happens to a 4K HDR10 or Dolby Vision file |
|---|---|
| Chrome or Edge 121+ on a computer, Safari | The picture is copied as HDR10 (Dolby Vision layers are removed, profile 7 included); TrueHD/DTS becomes stereo AAC. Light on the server. Chrome needs HEVC support from the GPU (most GPUs since about 2016). |
| Firefox (except on macOS), Chrome on a phone | The browser can't show HDR, so the picture is converted to SDR. 4K needs a GPU for this (see the table above); on the CPU it often stutters. |

Away from home the default quality is 1080p at 8 Mbit/s, so the picture is always converted. Without a GPU, choose
**720p** in the player, or watch at home.

## Other optional parts

| Overlay | What it adds | Read |
|---|---|---|
| `deploy/compose.arr.yaml` | `deplex-arr-bridge`: Sonarr and Radarr update the library right after a download | [configuration.md → Sonarr and Radarr](configuration.md#sonarr-and-radarr-new-files-appear-right-away); new to them: [Sonarr](https://wiki.servarr.com/sonarr/quick-start-guide), [Radarr](https://wiki.servarr.com/radarr/quick-start-guide) |
| `deploy/compose.sonarr.yaml` | Missing episodes on series pages and requesting them from Sonarr (with `compose.arr.yaml`) | [configuration.md → Missing episodes](configuration.md#missing-episodes-sonarr) |
| `deploy/compose.ai.yaml` | AI search by meaning: a local model server and model (`--ai on`; never added by itself) | [ai.md](ai.md) |
| `deploy/compose.radio.yaml` | Radiopaja: live radio with a guide, podcasts and (optionally) the song recorder | [radio.md](radio.md) |
| `deploy/compose.adbreaks.yaml` | `deplex-adbreaks`: commercial breaks in live TV recordings, with *Skip ad* in the players | [live-tv.md → Commercial breaks](live-tv.md#commercial-breaks-composeadbreaksyaml) |
| `deploy/compose.livetv-teksti.yaml` | `deplex-teksti`: subtitles (and an audio fix) for antenna channels from a network tuner | [live-tv.md → Subtitles](live-tv.md#subtitles-for-antenna-channels-composelivetv-tekstiyaml) |
| `deploy/compose.livetv.yaml`, `deploy/compose.livetv-fi.yaml` | guide containers | [live-tv.md](live-tv.md) |

### Turning parts on later

Everything you skipped on the first install can be turned on later by running the installer again with an
option. Your settings, database and media stay as they are.

| To turn on | macOS and Linux (`install.sh`) | Windows (`install.ps1`) |
|---|---|---|
| Away from home: VPN or your own address | `--access vpn` / `--access domain --proxy edge --domain NAME` | `-Access vpn` / `-Access domain -Proxy edge -Domain NAME` |
| Another media folder or disk | `--media-extra PATH` | `-MediaExtra PATH` |
| Radiopaja | `--radio on` (reminder, then the three parts) | `-Radio on` |
| One Radiopaja part | `--radio-recording on`, `--radio-live on`, `--radio-podcasts on` | `-RadioRecording on`, `-RadioLive on`, `-RadioPodcasts on` |
| GPU, live TV, Sonarr and Radarr | `--add-overlay nvidia` (also `intel`, `livetv`, `livetv-fi`, `livetv-teksti`, `adbreaks`, `arr`, `sonarr`; comma-separated for several) | `-AddOverlay nvidia` |
| Turn one off | `--remove-overlay NAME`, `--radio off`, `--radio-live off` … | `-RemoveOverlay NAME`, `-Radio off` … |

Download the installer and run it, e.g. `curl -fsSL https://github.com/nrahkko/deplex/releases/latest/download/install.sh | sh -s -- --add-overlay nvidia`.

- `--add-overlay sonarr` brings `arr` with it. Some parts need settings first (the tuner address for
  `livetv-teksti`, Sonarr's key file for `sonarr`): see the guide in the table above. If Docker Compose finds a
  missing setting, the installer stops before anything restarts and `COMPOSE_FILE` stays as it was.
- Overlays already in `COMPOSE_FILE`, also ones you added by hand, are kept on every update and refreshed from
  the release, so they always match `compose.yaml`. A file of your own that is not part of the release is kept as
  it is.

Plugins (cards and API keys for your other services) and single sign-on need no overlay, only stack variables;
RomM games rows are connected in the setup wizard or in Administration → Server settings: [configuration.md](configuration.md).

## Updating

**Check for updates:** *Administration → Status → Updates → Check for updates* shows the installed and the newest
release, the kind of update (fix, new features, new major version) and its size (small, or big when a release in
between changes the database, removes something, changes how media is handled or needs you to do something), what
changes in each release, and the command that updates your installation. Deplex asks github.com only when you press
the button and never updates itself: it has no access to Docker. `DEPLEX_UPDATE_CHECK=off` hides the check.

**With the installer** (`install.sh`, `install.ps1`), run it again, or copy the command from the update check. Before
it changes the version it saves a database backup in `backups/` next to `.env` (the five newest are kept;
`--no-backup` / `-NoBackup` skips it). To go back: run the installer with `--version` of the earlier release and
restore that backup (*Restore* below).

Images are tagged `latest` (newest release), `X.Y.Z` / `X.Y` / `X` (releases) and `main` (newest build). Set
`DEPLEX_VERSION` to pin one.

- **Portainer:** open the stack, **Pull and redeploy** (tick *Re-pull image*).
- **Compose:** `docker compose pull && docker compose up -d`.

Deplex migrates its database on start. With Compose or Portainer, read the update check or
[CHANGELOG.md](../CHANGELOG.md) before upgrading across versions and take a backup first.

## Backups

| Volume | Contains | Back up? |
|---|---|---|
| `deplex-db` | Accounts, profiles, watch history, settings | **Yes** — use `pg_dump` (below) |
| `deplex-data` | Generated keys (session key, PIN pepper, Jellyfin admin password), setup state | **Yes** — without it, sessions and PIN codes stop working |
| `deplex-jellyfin-config` | Jellyfin's library database and metadata | Recommended (a rescan can rebuild it, slowly) |
| `deplex-livetv`, `deplex-livetv-epg` | Channel lists and guides | If you use live TV |
| `deplex-jellyfin-cache`, `deplex-recordings` | Transcoding cache; recordings | Cache no; recordings as you like |

**The simple way (0.33.0):** *Administration → Status → Backup → Download backup* gives one file,
`deplex-backup-<date>.tar.gz`, with the database and the keys from `deplex-data` (the two rows marked **Yes**).
The same file from the server, for a scheduled task:

```sh
docker exec deplex /deplex backup > deplex-backup-$(date +%F).tar.gz
```

Keep the file as private as a password: it holds the keys and the password hashes of the accounts. To restore it,
on the same server or a new one with the stack deployed:

```sh
docker exec -i deplex /deplex restore-backup - --yes < deplex-backup-2026-12-13.tar.gz
docker restart deplex
```

Restoring replaces the accounts, profiles, settings and keys that are there. A backup from an older version can be
restored into a newer Deplex (the database is upgraded afterwards); a backup from a newer version cannot be restored
into an older one. Without `--yes` the command only tells what the file contains. Keys that you set as stack
variables are not in the file; keep those with your stack. Then test one login, one profile PIN and one playback.

**By hand**, with PostgreSQL's own tools and the volume:

```sh
docker exec deplex-db pg_dump -U deplex -Fc deplex > deplex-$(date +%F).dump
docker run --rm -v deplex_deplex-data:/data -v "$PWD":/backup alpine tar czf /backup/deplex-data-$(date +%F).tgz -C /data .
```

Volume names get the stack name as a prefix (`deplex_…` with Compose; Portainer uses the stack name you chose).
Keep the `deplex-data` archive as private as a password: it holds the keys.

**Restore** onto a new server: deploy the stack with the same variables, stop `deplex`, restore the volume archive
into `deplex-data`, restore the database with `docker exec -i deplex-db pg_restore -U deplex -d deplex --clean <
deplex-….dump`, start `deplex`. Then test one login, one profile PIN and one playback.

## Uninstalling

Remove the stack. Docker keeps the volumes until you delete them (`docker volume ls | grep deplex`). Your media
folder is never written to.

**Installing again from scratch** on the same computer: the old volumes would be found with the new installation's
new database password, so the installer stops and tells you (0.10.1). Either run it with the old folder
(`--dir`, the one with the `.env` file) to keep the data, or delete the old data for good first:
`docker volume rm $(docker volume ls -q --filter label=com.docker.compose.project=deplex)`.

## Troubleshooting

| Symptom | Check |
|---|---|
| The stack does not start: "set DEPLEX_MEDIA_PATH" or similar | A required variable is missing. |
| `deplex` restarts in a loop | `docker logs deplex`. A configuration error names the variable. |
| Log says `password authentication failed for user "deplex"` | The database volume is from an earlier installation. See *Installing again from scratch* above. |
| Administrator forgot the password or lost the two-factor device | `docker exec deplex /deplex reset-link <username>` prints a one-time link (see *The setup wizard*). |
| Setup token not found | `docker logs deplex 2>&1 \| grep -i token`. The token is only printed while setup is pending. |
| "Engine" step waits | `docker logs deplex-jellyfin`. The first start can take a minute. |
| Libraries are empty | Is `DEPLEX_MEDIA_PATH` the folder that contains the subfolders? Inside Jellyfin it is `/media`. |

Once Deplex runs, an administrator can read the log in the browser: **Administration → Status → Log** shows Deplex's
own recent events (the latest 3000, kept in memory) and the media engine's (Jellyfin's) log files, including the
transcoding logs. Keys, passwords and stream signatures are hidden, and the log can be downloaded for a bug report.

Server log messages, configuration errors included, are mostly in Finnish for now; an error always names the
variable it is about. The setup token line is in English. Translating the logs is planned.

**A report for troubleshooting (0.42.0):** `deplex-doctor.sh` (Windows: `deplex-doctor.ps1`) from the release page prints the
state of the installation without secrets, names or addresses. Your own AI tool can read it and help:
[assistant.md](assistant.md).

## Bug reports and ideas

Everyone on your server can report a problem (profile menu → *Report a bug*, and the players' bug button) or
suggest an idea (profile menu → *Suggest an idea*). Both stay on your server: you see them in
**Administration → Tasks**, under *Bug reports* and *Ideas*. Deplex never sends them anywhere by itself.

To pass one on to Deplex's developers, open it and choose **Send to the developers**. Deplex shows what would be
sent — the text, the version and, for bugs, technical details without names, titles, addresses or identifiers — and
then opens a ready-made issue on GitHub in your browser. Read it, remove anything private, and submit it with your
own GitHub account. A fork can point the button to its own repository with `DEPLEX_FEEDBACK_REPO`
([configuration.md](configuration.md)). Security problems go privately through [SECURITY.md](../SECURITY.md), not as
issues.
