# Installing and updating

## 1. Ask at most five things

1. Which computer will run it, and with which system? (Linux, Mac with OrbStack or Docker Desktop, Windows with Docker
   Desktop, a NAS, a rented server)
2. Where is the media? One main folder with subfolders such as `movies/`, `shows/`, `music/`; up to three more folders.
3. Where will it be used? **home** (default), **vpn** (own devices also away from home) or **domain** (own https address).
4. Which optional parts now? None is a good answer; every part can be added later.
5. What already runs there: Traefik or another reverse proxy, Portainer, Sonarr, Radarr?

Needs: Docker 24+ with Compose v2, amd64 or arm64, about 2–4 GB of memory, 10 GB of free disk for images and metadata.

## 2. Download and check the installer

Linux and macOS:

```sh
curl -fsSLO https://github.com/nrahkko/deplex/releases/latest/download/install.sh
curl -fsSLO https://github.com/nrahkko/deplex/releases/latest/download/SHA256SUMS
grep ' install.sh$' SHA256SUMS | sha256sum -c      # macOS: shasum -a 256 -c
```

The answer must be `install.sh: OK`. Otherwise stop.

Then a check that changes nothing (add the options you plan to use):

```sh
sh install.sh --check --media /srv/media --access home
```

Windows (PowerShell): download `install.ps1` the same way, compare `Get-FileHash install.ps1` with `SHA256SUMS`, and run
`.\install.ps1 -Check -Media D:\Media -Access home`.

`FAIL` lines must be fixed first. Explain `WARN` lines to the user.

## 3. Show the plan, then install

Show the user: the folder (`~/deplex` by default), the access level, what opens to the network, the parts, the full command
and how to undo it. After a yes, run **one** command:

| Level | Command |
|---|---|
| Home | `sh install.sh --yes --no-browser --media /srv/media --access home` |
| VPN | `… --access vpn --home-network 192.168.1.0/24,100.64.0.0/10` |
| Own address, another proxy already has port 443 and passes the name on (SNI, PROXY protocol) | `… --access domain --proxy edge --domain media.example.org --edge-behind 192.168.1.1` |
| Own address, nothing there yet | `… --access domain --proxy edge --domain media.example.org --email you@example.org` |
| Own address, Traefik already runs | `… --access domain --proxy traefik --domain media.example.org` |
| Own address, another proxy on this computer | `… --access domain --proxy other --proxy-host gateway --domain media.example.org` |
| … on another computer | `… --proxy other --proxy-host 192.168.1.5 --domain media.example.org` |

Other options: `--media-extra PATH` (up to three), `--port N`, `--dir DIR`, `--radio on`, `--ai on`, `--version vX.Y.Z`.
PowerShell uses the same names as `-Media`, `-Access`, `-Proxy`, `-ProxyHost`, `-Domain`, `-HomeNetwork`, `-MediaExtra`,
`-Port`, `-Dir`, `-Radio`, `-AI`, `-Yes`, `-NoBrowser`.

- `edge` needs ports 80 and 443 forwarded from the router to this computer and a DNS name that points to the home's public
  address. If another service already uses those ports, choose `traefik` or `other`.
- Behind carrier-grade NAT (no public address) `domain` does not work from outside; use `vpn`.
- Do not put a sign-in wall (forward-auth) in front of Deplex: the TV and phone apps cannot pass it.
- With Portainer or plain Compose instead of the installer: `docs/install.md`, options A and B.

## 4. The user's part

The installer prints a one-time **setup token**. The user opens the address it shows, pastes the token there and creates the
owner account. Ask them **not** to paste the token or the password into this chat. Agents: the token is in the
installer's output, so do not quote that line; tell the user to run `docker logs deplex 2>&1 | grep "Setup token"`
themselves.

The wizard asks for the language, name, sign-in, libraries, optional services and the address.

## 5. Verify

1. `docker compose ps` in the folder: `deplex`, `deplex-db` and `deplex-jellyfin` are up; `deplex` and `deplex-db` healthy.
2. The page opens and the owner can sign in.
3. The libraries show titles (the first scan of a large library takes hours; that is normal).
4. One film plays.

Then add parts one at a time (`addons.md`), and fill in `my-deplex.md`.

## Updating

1. See what changes: **Administration → Status → Updates → Check for updates**, or `releases.json` in the latest release.
   Tell the user every entry marked `warning` between their version and the newest, and whether it touches their parts.
2. Run the installer again in the same way (`sh install.sh --yes --no-browser`, with `--dir` if the folder is not
   `~/deplex`). It keeps the settings, and saves a database backup in `backups/` before the version changes.
3. Verify as above.

**Going back:** `sh install.sh --version vOLD`, then restore the database backup (`docs/install.md` → Backups). An older
version cannot read a newer database.

## Removing

`docker compose down` in the folder stops and removes the containers and keeps all data. Deleting the volumes deletes
accounts, profiles and history for good: only after a separate yes. The media folders are read-only and stay untouched.
