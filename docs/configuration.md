# Configuration

Most integrations can be set in the browser: the setup wizard asks for the address and optionally Sonarr, Radarr and
Seerr, and **Administration → Server settings** covers the address, Sonarr/Radarr/Seerr, OpenSubtitles,
live TV channel sources (M3U lists or tuners), hardware transcoding, OpenID Connect and the feature switches (casting, downloads, TV/mobile app
links). They are stored in the database, API keys and passwords encrypted with the core's own key, and take effect
immediately (tuners after a restart the page offers). A group that is also set as environment variables is shown
locked: **the environment always wins**, so existing installations keep working unchanged.

Everything can also be configured with environment variables. There are two kinds:

- **Stack variables** go into Portainer's *Environment variables* or `deploy/.env`. `deploy/compose.yaml` passes
  them on to the containers. Everything in the tables below marked *stack* works this way.
- **Advanced variables** are read by the core but not passed by the default compose file. Add them to the `deplex`
  service's `environment:` section (Portainer: edit the stack; Compose: an override file).

Values are trimmed; an empty value counts as unset. An invalid value stops the core at start-up with an error that
names the variable (`docker logs deplex`).

## Basics

| Variable | Default | |
|---|---|---|
| `DEPLEX_PUBLIC_URL` *stack* | empty | The address people open, e.g. `https://media.example.org`. Usually set in the setup wizard or **Administration → Server settings**; set here to lock it. With `https://` the session cookies are `Secure`. |
| `DEPLEX_MEDIA_PATH` *stack, required* | — | Host folder with your media, mounted read-only as `/media` in Jellyfin. |
| `DEPLEX_MEDIA_PATH_2`, `_3`, `_4` *stack* | empty | More media folders or disks, mounted read-only as `/media2` … `/media4`. Pick their folders in **Administration → Libraries** ([libraries.md](libraries.md)). Empty = an empty volume. |
| `POSTGRES_PASSWORD` *stack, required* | — | Database password, used by `deplex-db` and the core. |
| `TZ` *stack* | `UTC` | Time zone (e.g. `Europe/Helsinki`), used for the guide and statistics. |
| `DEPLEX_LANG` *stack* | `en` | Default language: `en`, `fi`, `se` (North Sámi), `sv`, `nb`, `de`, `zh`. Also Jellyfin's metadata language. Each browser and TV can pick its own. |
| `DEPLEX_METADATA_COUNTRY` | from the language | Country for metadata and age ratings (`FI`, `US`, `DE`, …). |
| `DEPLEX_APP_NAME` *stack* | `Deplex` | Name shown in the interface. |
| `DEPLEX_FEEDBACK_REPO` | `https://github.com/nrahkko/deplex` | Where **Administration → Tasks → Send to the developers** opens a ready-made issue. A fork sets its own `https://github.com/<owner>/<repo>`; empty hides the button. Nothing is sent by Deplex itself. |
| `DEPLEX_PORT` *stack* | `8080` | Host port. Not used with the Traefik overlay. Never forward it to the internet: [remote-access.md](remote-access.md). |
| `DEPLEX_BIND` *stack* | `0.0.0.0` | The host address the port listens on. `0.0.0.0` = every IPv4 address (home network, VPN); `127.0.0.1` = only this computer, for a reverse proxy on the same machine. |
| `DEPLEX_ACCESS` *stack* | empty | How Deplex is reached: `home`, `vpn` or `domain` ([remote-access.md](remote-access.md)). Written by the installer; the setup wizard shows the matching guide. Changes nothing else. |
| `DEPLEX_LAN_URL` *stack* | empty | This computer's address in the home network, e.g. `http://192.168.1.20:8080`. Written by the installer (not with `DEPLEX_ACCESS=domain`); the setup wizard suggests it instead of `localhost`, which other devices cannot reach. Changes nothing else. |
| `DEPLEX_UPDATE_CHECK` *stack* | `on` | *Administration → Status → Check for updates*: asks github.com for the newest release only when pressed. `off` hides it. |
| `DEPLEX_INSTALL_METHOD`, `DEPLEX_INSTALL_DIR` *stack* | empty | Written by the installer (`sh` or `ps1`, and the folder), so the update check shows the command for your installation first. |
| `DEPLEX_PROXY` *stack* | empty | With `DEPLEX_ACCESS=domain`: `edge`, `traefik` or `other`. Written by the installer; changes nothing by itself. |
| `DEPLEX_EDGE_EMAIL` *stack* | empty | Bundled reverse proxy (`compose.edge.yaml`): Let's Encrypt's renewal warnings go here. |
| `DEPLEX_EDGE_BOUNCER_KEY`, `DEPLEX_EDGE_READ_KEY` *stack* | — | Bundled reverse proxy: two different random keys (`openssl rand -hex 24`). Traefik's bouncer bans with the first; Deplex only reads the ban list with the second. |
| `DEPLEX_CROWDSEC_OFFLINE` *stack* | `false` | Bundled reverse proxy: `true` keeps CrowdSec fully local (no community blocklist, nothing shared). |
| `DEPLEX_EDGE_HTTP_PORT`, `DEPLEX_EDGE_HTTPS_PORT` *stack* | `80`, `443` | Bundled reverse proxy: host ports. Let's Encrypt needs 80, unless `DEPLEX_EDGE_CHALLENGE=tlschallenge=true`. |
| `DEPLEX_EDGE_PROXY_PROTOCOL` *stack* | empty | Bundled reverse proxy behind another one (0.42.1): the IPv4 address (or CIDR) of the proxy in front. The visitor's address is read from the PROXY protocol header it sends; the header is ignored from everyone else. |
| `DEPLEX_EDGE_CHALLENGE` *stack* | empty | Bundled reverse proxy: how Let's Encrypt checks the domain. Empty = port 80, `tlschallenge=true` = port 443 only (0.42.1). |
| `DEPLEX_EDGE_ACME_CA` *stack* | Let's Encrypt | Bundled reverse proxy: ACME directory, e.g. Let's Encrypt's staging server for testing. |
| `DEPLEX_HOME_NETWORKS` *stack* | empty | Networks that count as *home*, comma separated CIDR (`192.168.1.0/24,10.8.0.0/24`). Used for home-only plugin cards, Chromecast and quality limits away from home. When empty, private addresses (outside Deplex's own container networks) count as home for quality only (0.41.0). Behind a reverse proxy, also set `DEPLEX_PROXY_HOST`. |
| `DEPLEX_PROXY_HOST` *stack* | empty (`traefik` with `compose.traefik.yaml`, `deplex-edge` with the bundled proxy) | The reverse proxy whose `X-Real-Ip` header is trusted: a container name, an IP address, or `gateway` (0.21.1) for a proxy on the same computer while Deplex listens only on `127.0.0.1` (the gateway of Deplex's network, read from the routing table). From 0.21.2 the core ignores `gateway`, with an error in the log, unless `DEPLEX_BIND` is `127.0.0.1` or `::1`. The installer sets it with `--proxy`. Requests from any other address get their `X-Real-Ip` and `X-Forwarded-For` replaced with the connection's own address, so another container in the same network cannot pretend to be a device at home. Empty = no proxy is trusted. |
| `DEPLEX_LIBRARIES` *stack* | empty | Libraries as `Name\|type\|/media/folder;…`, types `movies`, `tvshows`, `music`; several folders per library with `,`. Empty = choose in the setup wizard and **Administration → Libraries**. Libraries set here are locked there. Example: `Movies\|movies\|/media/movies;Shows\|tvshows\|/media/shows`. |
| `DEPLEX_LOG` *stack* | `info` | Log level (`warn`, `info`, `debug`, or a filter such as `info,sqlx=warn`). |
| `DEPLEX_LOG_FORMAT` | `json` | `text` for human-readable logs. |
| `DEPLEX_LOG_DIR` | empty | Also write the log to this folder (`deplex.log.YYYY-MM-DD`, 14 days kept). Survives re-creating the container. The administrator's log view (Administration → Status → Log) shows the same events, the latest 3000 from memory. |
| `DEPLEX_TRICKPLAY` *stack* | `1` | Timeline preview images: Jellyfin generates them nightly at 02:00 (at most 5 hours) for video and series libraries. `0` turns them off in Jellyfin as well. |
| `DEPLEX_MATKA` *stack* | `/matka` | Offline downloads (0.28.0): `off` turns them off. Size limit, days, folder and encoder: [offline.md](offline.md#the-server-side). |
| `DEPLEX_ALKUTEEMAT` | `/data/alkuteemat` | Folder for intro videos uploaded under **Administration → Content → Intro**. Empty = only the built-in Deplex ident and notice cards. |

## Containers and versions

| Variable | Default | |
|---|---|---|
| `COMPOSE_FILE` | `compose.yaml` | Compose CLI only: the base file and overlays, `:`-separated (`compose.yaml:compose.nvidia.yaml`). Portainer uses *Additional paths* instead. |
| `DEPLEX_HWACCEL` *stack* | `none`, or the overlay's | Jellyfin transcoding: `none`, `nvenc`, `qsv`, `vaapi`. The GPU overlays set `nvenc` or `qsv`; set `vaapi` for AMD. |
| `DEPLEX_VERSION` *stack* | `latest` | Image tag for every Deplex image (`deplex`, `deplex-matka`, `deplex-epg`, `deplex-epg-fi`, `deplex-arr-bridge`, `deplex-adbreaks`, `deplex-teksti`): a release (`0.3.0`), `latest` or `main`. |
| `DEPLEX_IMAGE_BASE` *stack* | `ghcr.io/nrahkko` | Registry and owner of the images (for forks and local builds). |
| `JELLYFIN_VERSION` *stack* | pinned in compose | Jellyfin image tag. Deplex is tested with the pinned version. |
| `POSTGRES_VERSION` *stack* | `17-alpine` | PostgreSQL image tag. Do not change the major version of an existing database without a dump and restore. |
| `DEPLEX_JELLYFIN_MEM`, `DEPLEX_JELLYFIN_CPUS` *stack* | `3g`, `4.0` / `2.0` | Limits for Jellyfin. On a machine (or Docker Desktop) with fewer than 4 CPUs, set `DEPLEX_JELLYFIN_CPUS` to at most that number, or Docker refuses to start Jellyfin; the install scripts do this for you. |
| `DEPLEX_RENDER_GID` *stack* | `video` | Group with access to `/dev/dri` (`compose.intel.yaml`). |
| `DEPLEX_RECORDINGS_PATH` *stack* | a Docker volume | Host folder for live TV recordings; must be writable by user 10002 (`sudo chown 10002:10002 <folder>`). |
| `DEPLEX_LIVETV_PATH` *stack* | a Docker volume | Host folder for channel lists and guide files, mounted as `/livetv`. |

## Accounts and sign-in

Local accounts are always available: the setup wizard creates the first one, and the administrator invites the
rest (**Settings → Family**). Passwords are stored with Argon2id; two-factor sign-in (TOTP) is
under **Settings → Sign-in and security**. Ten wrong passwords per minute from one address are refused.

### Single sign-on (OpenID Connect)

Sign-in through an identity provider is optional: local accounts keep working next to it. When
`DEPLEX_OIDC_ISSUER` is set, the sign-in page offers your provider as well. Any provider with OIDC discovery works.
The test suite covers a plain `groups` claim, nested roles (Keycloak style), providers without groups and
`client_secret_post`.

| Variable | Default | |
|---|---|---|
| `DEPLEX_OIDC_ISSUER` *stack* | empty | Issuer URL (see the table below). Empty = local accounts only. |
| `DEPLEX_OIDC_CLIENT_ID` *stack* | — | Client id. |
| `DEPLEX_OIDC_CLIENT_SECRET` *stack* | — | Client secret (confidential client). |
| `DEPLEX_OIDC_SCOPES` *stack* | `openid profile email` | Add a scope if your provider needs one for the groups. |
| `DEPLEX_OIDC_GROUPS_CLAIM` *stack* | `groups` | Claim that holds the groups. Dots go into nested objects (`realm_access.roles`). A list, a single string or an object (its keys) all work. |
| `DEPLEX_ALLOWED_GROUPS` *stack* | `role-admin,role-user` | Groups that may sign in. `*` = every account the provider accepts signs in as a user (for providers without groups). |
| `DEPLEX_ADMIN_GROUP` *stack* | `role-admin` | Group whose members are administrators. |

In the provider, create a confidential client with the redirect URI **`<DEPLEX_PUBLIC_URL>/auth/callback`**.
Deplex uses the authorization code flow with PKCE, verifies the ID token (RS256/384/512, PS256/384/512, ES256/384 or
EdDSA; never HS* or `none`) and sends the client secret the way the provider's discovery says
(`client_secret_basic`, or `client_secret_post` when that is the only one offered). Back-channel logout is supported
at `<DEPLEX_PUBLIC_URL>/auth/backchannel-logout`. Password and two-factor settings for these accounts live in the
provider.

| Provider | `DEPLEX_OIDC_ISSUER` | Groups |
|---|---|---|
| Authentik | `https://auth.example.org/application/o/<slug>/` | `groups` (default) |
| Keycloak | `https://auth.example.org/realms/<realm>` | realm roles: `DEPLEX_OIDC_GROUPS_CLAIM=realm_access.roles`; or a *Group Membership* mapper named `groups` |
| Authelia | `https://auth.example.org` | `groups` (scope `groups`: `DEPLEX_OIDC_SCOPES=openid profile email groups`) |
| Pocket ID | `https://id.example.org` | `groups` (scope `groups`) |
| Zitadel | `https://<instance>.zitadel.cloud` | `DEPLEX_OIDC_GROUPS_CLAIM=urn:zitadel:iam:org:project:roles` |
| Microsoft Entra ID | `https://login.microsoftonline.com/<tenant>/v2.0` | app roles: `DEPLEX_OIDC_GROUPS_CLAIM=roles` |
| Google | `https://accounts.google.com` | none: `DEPLEX_ALLOWED_GROUPS=*` and limit who may sign in in Google's consent screen (test users / internal app); make administrators local accounts |

The first administrator is always the local account from the setup wizard, so a wrong group setting never locks you
out.

### Sessions

*Advanced variables.*

| Variable | Default | |
|---|---|---|
| `DEPLEX_SESSION_TTL_MINUTES` | 43200 (30 days) | A browser session ends at the latest after this. |
| `DEPLEX_SESSION_IDLE_MINUTES` | 20160 (14 days) | …or after this long without use. |
| `DEPLEX_OWNER_IDLE_MINUTES` | 240 | The main profile asks for its PIN again after this long without use. |
| `DEPLEX_DEVICE_IDLE_DAYS`, `DEPLEX_DEVICE_MAX_DAYS` | 30, 180 | Paired TVs: unused limit and maximum age. |

## Plugins: your other services

Deplex is a core that you build your own set of services around. `DEPLEX_MODULES` *stack* adds a card for each of
your other self-hosted services (photos, cloud, games, Sonarr, Radarr, …). Deplex checks each service's health
address every 30 seconds — with the service's API key, when you give one — and shows on the card and under
**Administration → Status** whether it is up and whether the key is accepted. Nothing is built in: every
installer lists their own services.

Entries are separated by `;`, fields by `|`:

```
id|Label|https://public-url|http://health-url|visibility[|koti[:message]][|tyyppi=kind][|avain_file=/path]
```

| Field | |
|---|---|
| `id` | Lower-case letters, digits and dashes. Also names the key variable (below). |
| `public-url` | Where the card takes the browser. |
| `health-url` | What the core checks (an internal address is fine, e.g. `http://sonarr:8989/api/v3/system/status`). 2xx = up. |
| visibility | `kaikki` (every profile, also kids), `aikuiset` (every profile except kids' profiles) or `paaprofiili` (only main profiles). |
| `koti` | Optional: the link works only from `DEPLEX_HOME_NETWORKS`; elsewhere the card shows the message. |
| `tyyppi=` | Optional kind: sets the icon and how the API key is sent (table below). Default `linkki`. |
| `avain_file=` | Optional: the API key from a file inside the container. |

| Kind | Icon | API key is sent as |
|---|---|---|
| `sonarr`, `radarr`, `arr` (Lidarr, Prowlarr, Bazarr, Readarr …) | series / film / grid | `X-Api-Key` header |
| `immich`, `kuvat` (photos) | photos | `X-Api-Key` header |
| `romm` | games | `Authorization: Bearer` |
| `nextcloud`, `pilvi` (cloud) | cloud | `Bearer` (`nextcloud`), `X-Api-Key` (`pilvi`) |
| `ai`, `tekoaly` (AI) | AI | `Bearer` (`ai`), `X-Api-Key` (`tekoaly`) |
| `pelit` (games), `muu` (other), `linkki` (link) | games / grid | `X-Api-Key` header |

**API keys.** Give a plugin's key in the variable `DEPLEX_MODULE_KEY_<ID>` (the id in capitals, dashes as
underscores: `sonarr` → `DEPLEX_MODULE_KEY_SONARR`), its `_FILE` form, or `avain_file=`. The compose file passes
`DEPLEX_MODULE_KEY_SONARR`, `…_RADARR` and `…_ROMM` from the stack; add others to the `deplex` service's
`environment:` the same way. Keys are never shown in the interface, the API or the log. A rejected key (401/403)
shows as *API key rejected*.

**Link cards from the interface (0.36.0).** Simple links don't need the stack at all: add them under
**Administration → Server settings → Link cards**. Each card has a name, address, optional description, icon,
colour and who may use it — all profiles, adults (not kids' profiles), main profiles only, or chosen profiles.
A card can be home-network-only with its own away message, and can have a health address; without one it is
always shown. Cards are stored in the database and appear on the home page under *Services* and in the apps
menu at the top. Only a main profile of an administrator account can change them. Cards from `DEPLEX_MODULES` and
from Download services are listed there as locked; change those where they are set.

Example with Sonarr, Radarr and RomM as plugins:

```
DEPLEX_MODULES=sonarr|Series|https://sonarr.example.org|http://sonarr:8989/api/v3/system/status|paaprofiili|tyyppi=sonarr;radarr|Films|https://radarr.example.org|http://radarr:7878/api/v3/system/status|paaprofiili|tyyppi=radarr;games|Games|https://games.example.org|http://romm:8080/api/heartbeat|kaikki|tyyppi=romm
DEPLEX_MODULE_KEY_SONARR=<Sonarr: Settings → General → API Key>
DEPLEX_MODULE_KEY_RADARR=<Radarr: Settings → General → API Key>
```

The core must reach the health addresses: put the `deplex` container in the same Docker network as the services
(or use addresses it can reach). The keywords are Finnish for historical reasons; English aliases are planned.

New to Sonarr and Radarr? Start with their official quick start guides:
[Sonarr](https://wiki.servarr.com/sonarr/quick-start-guide) and
[Radarr](https://wiki.servarr.com/radarr/quick-start-guide) (Servarr wiki). [TRaSH Guides](https://trash-guides.info)
explain a folder layout where downloads and the library live on the same disk, so files are not copied twice.

### Sonarr and Radarr: new files appear right away

Jellyfin's own folder watching is off in Deplex, so new downloads show up
after the nightly library scan — unless Sonarr and Radarr tell Jellyfin about them. They do that with their
*Emby / Jellyfin* connection, through a small bridge container (`compose.arr.yaml`, image `deplex-arr-bridge`):
Sonarr 4 and Radarr 6 send the key in a header that Jellyfin 12 no longer accepts, and the bridge translates it and
lets through only the three calls a library update needs; the calls Sonarr's *Test* button makes are answered by
the bridge itself, so Jellyfin's settings never leave it. Sonarr and Radarr never reach Jellyfin itself.

1. Create a Docker network for the bridge and your *arr containers: `docker network create deplex-arr`, and attach
   Sonarr and Radarr to it (their compose: `networks: [deplex-arr]` with `deplex-arr: {external: true}`).
   Another name: set `DEPLEX_ARR_NETWORK`.
2. Add `deploy/compose.arr.yaml` to the stack (Portainer: *Additional paths*; Compose: `-f`).
3. In Deplex: **Administration → Status → Jellyfin keys**, application `Sonarr` → *Create key*. Copy the
   key (shown once). Repeat for `Radarr`.
4. In Sonarr: **Settings → Connect → + → Emby / Jellyfin**: host `deplex-arr-bridge`, port `8096`, *Use SSL* off,
   API key from step 3, *Update Library* on. *Test* should succeed. Same in Radarr.

The Sonarr/Radarr cards on the home screen (above) are separate from this and optional.

### Missing episodes (Sonarr)

With `deploy/compose.sonarr.yaml` added as well, a series page shows *N episodes missing*: aired, monitored episodes
that Sonarr has no file for **and** that are not in the library. They appear dimmed in the episode list (*Downloading*
when Sonarr already has them in the queue), and **Request missing episodes** starts Sonarr's search for them (at most
60 episodes at a time, the same series again after 30 minutes at the earliest). Kids' profiles see the list but cannot
request. Nothing is deleted and monitoring is not changed.

The core does not get Sonarr's API key: the bridge adds it and passes only four calls (series list, episodes,
download queue, episode search), and builds the search body itself from episode numbers. Port 8989 of the bridge
answers only the core's own network `deplex-arr-core` (10.89.89.0/29); Sonarr, Radarr and Jellyfin get 403.

1. Your Sonarr must be reachable as `sonarr` on the `deplex-arr` network (container name or network alias).
2. Next to `compose.yaml`: `mkdir -p secrets && printf 'set $sonarr_avain "%s";\n' 'SONARR-API-KEY' > secrets/sonarr_bridge.conf && chmod 0444 secrets/sonarr_bridge.conf`
   (Sonarr → Settings → General → API Key). Another path: `DEPLEX_SONARR_KEY_FILE`.
3. Add `deploy/compose.sonarr.yaml` to the stack after `compose.arr.yaml`.

Check: a series with a missing episode shows the count; `docker logs deplex-arr-bridge` shows `GET /api/v3/series 200`.
Without the key file the bridge answers 503 on port 8989 and the series pages simply show no count.

### Games rows: RomM

With RomM connected, the home page gets the rows *Latest games* and *Favourite games* (the key owner's ♡ marks in
RomM). Profiles choose the rows under **Settings → Profile and appearance → Home rows**. Kids' profiles get games by age rating by default (the
strictest rating from RomM's metadata decides; games without a rating are left out), or always / never per profile.
The core fetches the lists and covers; a game opens in RomM in a new tab, where RomM's own sign-in applies. TVs do
not show game rows.

Connect RomM like Sonarr, Radarr and Seerr: in the setup wizard's *Connect your services* step, or later under
**Administration → Server settings → Services → RomM**. You need three things:

1. **Address the server can reach**, e.g. `http://romm:8080` in the same Docker network, or
   `http://192.168.1.10:8080` (any address the `deplex` container reaches works; no compose changes needed).
2. **Address games open from**, an https address. Needed when the first address is not https: a game opens in
   RomM in a new tab, where RomM's own sign-in applies.
3. **API token** created in RomM under your user settings → API tokens, with only `roms.read`,
   `platforms.read`, `collections.read` and `assets.read`. Deplex never shows a saved token again.

*Connect* checks the token by reading the latest games, saves, and turns the games rows on at once (no restart).
The token is stored encrypted in the database, like the other services' keys.

The same settings as stack variables lock the card (the variables win):

| Variable | |
|---|---|
| `DEPLEX_ROMM_URL` *stack* | Address the core uses, e.g. `http://romm:8080`. Empty = set in the card (or off). |
| `DEPLEX_ROMM_PUBLIC_URL` *stack* | https address the browser opens games from. Required when `DEPLEX_ROMM_URL` is not https. |
| `DEPLEX_ROMM_TOKEN` *stack* | The API token (read-only scopes as above). |

The RomM status (reachable, games read) is under **Administration → Status**.

### Photos: Immich

Deplex can show your [Immich](https://immich.app) photos and videos in a **Photos** section and as a row on the
home page: *Memories from this day*, a timeline by month, albums and people, with a viewer and a slideshow. Deplex
only reads: it never changes, uploads, shares or deletes anything in Immich, and the original files are not fetched
(previews and videos are streamed through the core, so the browser never talks to Immich).

In **Administration → Server settings → Download and request services → Immich** give:

1. **Immich address** the core reaches, e.g. `http://immich-server:2283` in the same Docker network or
   `http://192.168.1.10:2283`.
2. **Address Immich opens from in the browser** (optional): used for *Open in Immich* and in the help for creating
   a key. Defaults to the first address.

There is no key in the administration, because photos are private to each person (an Immich administrator cannot
see other users' photos either). Each account's main profile adds its **own Immich API key** under
**Settings → Family → Photos**. Create it in Immich under your picture → *Account settings → API keys* with only
`user.read`, `asset.read`, `asset.view`, `album.read`, `memory.read` and `person.read`; Deplex refuses a key with
all permissions or any permission that can change, delete, download or share. The key is stored encrypted and is
never shown again.

The main profile sees its own timeline, memories, albums (also albums shared with it) and named people. Other
profiles of the account see only the albums the main profile allows them (PIN). Locked, hidden and deleted photos
never appear. The TV and phone apps do not show photos yet; the phone's browser does.

The same addresses as stack variables lock the card:

| Variable | |
|---|---|
| `DEPLEX_IMMICH_URL` *stack* | Address the core uses, e.g. `http://immich-server:2283`. Empty = set in the card (or off). |
| `DEPLEX_IMMICH_PUBLIC_URL` *stack* | Address the browser opens Immich from. Defaults to `DEPLEX_IMMICH_URL`. |

## AI search by meaning

Optional and never added by itself: `--ai on` in the installer, or `compose.ai.yaml`. `DEPLEX_AI_URL` (the model
server; without it there is no AI), `DEPLEX_AI_MODEL` (default `bge-m3`) and `DEPLEX_AI_INDEX_S` (index update
interval, default 900 s). See [ai.md](ai.md).

The optional language model (background on titles and tips; 0.39.0) is set on the settings page, or with
`DEPLEX_AI_CHAT_URL`, `DEPLEX_AI_CHAT_MODEL` and `DEPLEX_AI_CHAT_KEY` / `DEPLEX_AI_CHAT_KEY_FILE`, which lock the
address and key. A cloud service also needs the administrator’s confirmation and each profile’s consent.

## Looks

Each profile chooses a look (colours and layout) under Settings → Profile and appearance; the administrator can choose one for
everyone and add looks of their own under Administration → Server settings → Looks. Added looks are stored in
`<DEPLEX_DATA_DIR>/ulkoasut/`. How to make one: [skins.md](skins.md).

## Integrations

### Requests and trailers: Jellyseerr / Overseerr

[Seerr](https://docs.seerr.dev/getting-started/) (the joint successor of Overseerr and Jellyseerr) is where requests
go to Sonarr and Radarr. Its getting started guide covers installing it and connecting it to them.

| Variable | |
|---|---|
| `DEPLEX_SEERR_URL` *stack* | Internal address, e.g. `http://jellyseerr:5055`. Empty = off. |
| `DEPLEX_SEERR_API_KEY` *stack* | API key (Seerr: Settings → General). |
| `DEPLEX_SEERR_WISH_USER` *stack* | Id of a Seerr user with only the *Request* permission. Requests from family profiles are sent as this user and wait for approval in Deplex (**Settings → Administration**). |
| `DEPLEX_SEERR_ADMIN_USER` *stack* | Optional id of a Seerr user whose requests are approved automatically; used for administrators' main profiles. |
| `DEPLEX_SEERR_PUBLIC_URL` *stack* | Optional https address of Seerr, for the *Open in Seerr* link. |
| `DEPLEX_SEERR_IMAGES` | Poster source, default `https://image.tmdb.org/t/p`. The core fetches posters; browsers do not contact TMDb. |

Kids' profiles do not see trailers or the request page.

### Subtitle search: OpenSubtitles.com

Adult profiles can search subtitles for a film or an episode and upload their own `.srt` or `.vtt` files (2 MB at
most). Deplex converts them to UTF-8 SRT and stores them with Jellyfin; your media folder stays read-only.

| Variable | Default | |
|---|---|---|
| `DEPLEX_OPENSUBTITLES_USERNAME`, `…_PASSWORD` *stack* | empty = off | An opensubtitles.com account. A free account allows 20 downloads a day for the whole server. |
| `DEPLEX_OPENSUBTITLES_API_KEY` *stack* | — | API key from opensubtitles.com → API consumers. |
| `DEPLEX_SUBTITLES_PER_PROFILE` | 5 | Additions per profile per day. |
| `DEPLEX_SUBTITLES_PER_DAY` | 15 | Downloads per server per day. |
| `DEPLEX_SUBTITLES_AUTO` | `off` | Background filling: `dry` logs what it would do, `on` downloads. Only results whose hash matches the file, and currently only Finnish subtitles for films without them. |
| `DEPLEX_SUBTITLES_AUTO_PER_DAY`, `…_RESERVE`, `…_PACE_MS` | 100, 200, 700 | Limits for the background work; it stops while the provider's remaining daily quota is under the reserve. |

### Notifications: Matrix

A bot account tells people when their request was declined or has arrived, and tells administrators about channels
waiting for approval.

| Variable | |
|---|---|
| `DEPLEX_MATRIX_URL` *stack* | Client API address of the homeserver (https). Empty = off. |
| `DEPLEX_MATRIX_SERVER_NAME` *stack* | Server name in user ids (`@name:<server_name>`). |
| `DEPLEX_MATRIX_TOKEN` *stack* | Access token of the bot account. |

A person's Matrix id comes from the `matrix_localpart` claim of the OIDC ID token, so notifications currently reach
only accounts that sign in through OIDC.

## Live TV, Chromecast and the TV app

See [live-tv.md](live-tv.md) (`DEPLEX_LIVETV_*` including `DEPLEX_LIVETV_TEKSTITYS` and `DEPLEX_LIVETV_AUTOKATKO`,
`DEPLEX_INTERNAL_URL`,
`DEPLEX_CAST_DEVICES`, `DEPLEX_TV_CAST_ACCESS`), [tv-app.md](tv-app.md) (`DEPLEX_TV_JAKELU`, kiosk mode:
`DEPLEX_KIOSKI_VIRITTIMET`, `DEPLEX_KIOSKI_VIERAS_IDLE_MINUTES`) and [mobile-app.md](mobile-app.md)
(`DEPLEX_ANDROID_CERT_SHA256`, `DEPLEX_ANDROID_APP_ID`).

## Secrets from files

Every secret (`DEPLEX_DB_PASSWORD`, `DEPLEX_OIDC_CLIENT_SECRET`, `DEPLEX_SEERR_API_KEY`, `DEPLEX_MATRIX_TOKEN`,
`DEPLEX_OPENSUBTITLES_*`, …) can be given as a file instead: set `<NAME>_FILE` to a path inside the container, e.g.
a Docker secret under `/run/secrets/`. The file wins over the plain variable.

The core generates its own keys on first start and keeps them in `/data/secrets/` (the `deplex-data` volume):
`session_key`, `pin_pepper` and `jellyfin_admin_password`. To manage them yourself, set `DEPLEX_SESSION_KEY`,
`DEPLEX_PIN_PEPPER` (64 hex characters each) and `DEPLEX_JELLYFIN_ADMIN_PASSWORD`, or their `_FILE` forms.
Changing the PIN pepper invalidates every profile PIN; changing the session key signs everyone out.

## Internal variables

Set by the compose file; change only for a custom setup: `DEPLEX_DB_HOST`, `DEPLEX_DB_PORT`, `DEPLEX_DB_NAME`,
`DEPLEX_DB_USER`, `DEPLEX_DB_PASSWORD`, `DEPLEX_JELLYFIN_URL`, `DEPLEX_JELLYFIN_ADMIN_USER`, `DEPLEX_DATA_DIR`
(`/data`), `DEPLEX_LISTEN` (`0.0.0.0:8080`), `DEPLEX_STATIC_DIR` (`/app/web`), `DEPLEX_JELLYFIN_LIBRARIES`,
`DEPLEX_JELLYFIN_HWACCEL`, `DEPLEX_JELLYFIN_METADATA_PATH`, `DEPLEX_LIVETV_RECORDINGS`, `DEPLEX_LIVETV_OMAT_OPAS_KANAVAT`
and, from the overlays, `DEPLEX_MAINOKSET`.

**Development and tests only** (shorter timers and test servers; leave unset in production): `DEPLEX_DEV`,
`DEPLEX_OPENSUBTITLES_URL`, `DEPLEX_TV_PRESENT_S`, `DEPLEX_TV_LUPA_S`, `DEPLEX_ALKUTEEMA_IKKUNA_S`,
`DEPLEX_STATS_CLEANUP_DELAY_S`, `DEPLEX_SUBTITLES_AUTO_PACE_MS`, `DEPLEX_SUBTITLES_AUTO_RESERVE`,
`DEPLEX_WISH_FIRST_SYNC_S`, `DEPLEX_WISH_RECHECK_S`, `DEPLEX_LIVETV_OMAT_OPAS_HAKEMISTO`,
`DEPLEX_LIVETV_OMAT_OPAS_JELLYFIN`, `DEPLEX_LIVETV_OMAT_OPAS_KIINTEAT`, `DEPLEX_LIVETV_OMAT_OPAS_VIIVE`.
`DEPLEX_OSOITEPALVELU` and `DEPLEX_OSOITE_AVAIN` belong to an external address service that is not part of Deplex;
leave them unset.

**Older names.** Variables from the project's pre-release, `MEDIA_*`, are still accepted for `DEPLEX_*` and log a
warning once. They will be removed in a later major version.
