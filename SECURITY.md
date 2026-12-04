# Security

Deplex holds your family's accounts and decides what children can watch, so security reports are welcome and
taken seriously.

## Reporting a vulnerability

Please **do not open a public issue.** Use GitHub's private reporting instead: **Security → Report a vulnerability**
on this repository. Include the version (`/api/setup/status` shows it), what an attacker can do, and the steps or a
proof of concept. The aim is to answer within 14 days. Fixes are released as soon as they are ready, and the
reporter is credited in the changelog unless they prefer otherwise.

## Supported versions

Deplex is pre-1.0. Only the newest release receives security fixes; update with
`docker compose pull && docker compose up -d` or Portainer's *Pull and redeploy*.

## How Deplex protects you

| Area | What it does |
|---|---|
| Accounts | Passwords hashed with Argon2id (at least 10 characters), optional TOTP two-factor sign-in, sign-in attempts rate limited, invite links valid once and for 7 days. Optional OpenID Connect with group-based access. |
| Profiles | PIN codes hashed with a server-side pepper; the main profile locks again after 4 hours idle; kids' profiles get age limits and per-profile libraries, enforced on the server and in Jellyfin's user policies. Private libraries (0.9.0) are left out of every profile's normal Jellyfin user and open only through a separate hidden user after the account's private PIN, for 30 minutes per device; they are hidden, not encrypted. |
| Sessions | Server-side sessions, CSRF tokens on every change, `Secure` + `__Host-` cookies under https. Paired TVs get their own revocable device tokens. |
| Setup | The wizard needs a one-time token from the server log, so nobody else on the network can claim a fresh install. |
| Containers | The core runs as an unprivileged user on a distroless image with a read-only root, no capabilities and `no-new-privileges`. Jellyfin and PostgreSQL have no published ports; the database network is internal. Media is mounted read-only. |
| Own channels | Users' M3U lists may only point to public addresses; new streaming servers need an administrator's approval, so the server cannot be used to reach your home network. |
| Supply chain | Images are built in GitHub Actions from this repository, signed with cosign (keyless) and published with an SBOM and provenance. |

Verify an image signature:

```sh
cosign verify ghcr.io/nrahkko/deplex:latest \
  --certificate-identity-regexp 'https://github.com/nrahkko/deplex/' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

## Known limitations

- **Client address.** The core uses the `X-Real-Ip` header only from the reverse proxy named in
  `DEPLEX_PROXY_HOST` (the overlay `compose.traefik.yaml` sets it to `traefik`); from any other address the header is
  replaced with the connection's own address. Without the setting no proxy is trusted, so home-network features
  (home-only link cards, quality limits) see the proxy's address. **Do not publish port 8080 to the internet**; use a VPN, or put
  Deplex behind a reverse proxy with https ([docs/remote-access.md](docs/remote-access.md)). The installer can set up
  a bundled one (Traefik and CrowdSec, `deploy/compose.edge.yaml`).
- **Plain http** is for home networks only: cookies are then not `Secure`, and passwords travel unencrypted.
- **Logs** are mostly in Finnish for now. They do not contain passwords or session tokens; the one-time setup token
  is printed on purpose. Watch statistics store shortened client addresses (`198.51.x.x`) for 90 days.
- **Jellyfin** is a separate project with its own security record. Deplex keeps it unreachable from outside the
  stack (it still fetches metadata from the internet), but keep its image up to date.

## Scope

In scope: the core, the web UI, the Android TV and phone apps, the Samsung (Tizen) app, the container images and the
compose files in this repository.
Out of scope: Jellyfin, PostgreSQL, your reverse proxy and identity provider (report those upstream), and findings
that need a compromised host or administrator account.
