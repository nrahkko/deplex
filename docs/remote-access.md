# Using Deplex away from home

> [!WARNING]
> **Never forward Deplex's port (8080) from your router to the internet**, and never run Deplex on a rented server
> with the port open. Deplex holds your family's accounts and decides what children may watch. Automated scanners
> find an open port within hours, and plain `http://` sends passwords unencrypted. Every level below keeps port 8080
> closed to the internet.

Choose the level that fits your family. You can move to another level later; nothing in Deplex's data changes.

| Level | Who can reach Deplex | What you open in the router | Effort |
|---|---|---|---|
| [1. At home](#level-1-at-home) | Devices on your home network | Nothing | None |
| [2. VPN](#level-2-vpn) | Also your own phones and laptops away from home | Nothing (or one UDP port for plain WireGuard) | An app on each travelling device |
| [3. Your own domain](#level-3-your-own-domain) | Anyone you give an account, at `https://media.example.org` | 443 (and 80 for the certificate), only to the reverse proxy | A domain, a reverse proxy, protection |

**Recommendation:** start at level 1. Add a VPN (level 2) when you want Deplex on the road; it is the safest way to
use Deplex away from home. Choose level 3 only for family members who cannot use a VPN, and only with everything in
its checklist.

The installer asks which level you want and writes it to `.env`:

| Variable | Level 1 | Level 2 | Level 3 |
|---|---|---|---|
| `DEPLEX_ACCESS` | `home` | `vpn` | `domain` |
| `DEPLEX_BIND` (the address Deplex listens on) | `0.0.0.0` | `0.0.0.0` | `127.0.0.1` |
| `DEPLEX_HOME_NETWORKS` | (optional) | your VPN network, e.g. `100.64.0.0/10` | (optional) |

To change the level later, run the installer again with `--access home|vpn|domain` (PowerShell: `-Access`), or
edit `.env` and run `docker compose up -d`. `DEPLEX_ACCESS` only chooses which guide the setup wizard shows;
`DEPLEX_BIND` is what changes who can connect.

## Level 1: at home

```mermaid
flowchart LR
  subgraph home["Your home network"]
    tv["TV, phone, laptop"] --> deplex["Deplex :8080"]
  end
  internet(("Internet")) -. "router forwards nothing" .-x home
```

This is what a fresh install gives you. Devices at home open `http://<this computer's address>:8080`.

- **Check your router:** no port forwarding to this computer, and UPnP off (UPnP lets programs open ports
  themselves).
- **Full quality at home:** add your home network to `DEPLEX_HOME_NETWORKS`, for example `192.168.1.0/24`. Devices
  in it count as *home*: no quality limit for away from home, and home-only link cards work.
- **On a Mac or Windows PC,** allow Docker through the firewall when the system asks; see
  [mac-windows.md](mac-windows.md).

## Level 2: VPN

```mermaid
flowchart LR
  phone["Your phone away from home"] -- "encrypted tunnel" --> vpn["VPN"]
  subgraph home["Your home network"]
    vpn --> deplex["Deplex :8080"]
    tv["TV at home"] --> deplex
  end
```

A VPN joins your travelling devices to your home network through an encrypted tunnel. Nothing new is reachable
from the internet: only devices you have added to the VPN can open Deplex.

| VPN | Good to know |
|---|---|
| [Tailscale](https://tailscale.com) | Easiest. Hosted coordination; the free Personal plan covers up to six people for non-commercial use, with any number of devices. Apps for every platform, including Android TV. |
| [NetBird](https://netbird.io) | Hosted (free for up to five people) or self-hosted. Access rules per device group. |
| [Headscale](https://headscale.net) | A self-hosted coordination server for the Tailscale apps. Needs a small server reachable from the internet. |
| [WireGuard](https://www.wireguard.com) | No coordination server. Needs one UDP port forwarded to the WireGuard server (not to Deplex) and a little more setup per device. |

1. Install the VPN on the computer that runs Deplex (or on a router or another machine at home that can route to it)
   and on every device that travels.
2. Open `http://<this computer's VPN address>:8080` on a travelling device, for example `http://100.101.5.6:8080`.
   Most VPNs also give the computer a name (Tailscale: MagicDNS) that you can use instead. Set that address in
   **Administration → Status** if family members mostly use Deplex through the VPN.
3. **Home networks.** `DEPLEX_HOME_NETWORKS` decides which devices count as *home* (full quality, home-only link
   cards). The installer puts the VPN's network there (Tailscale, Headscale and NetBird use `100.64.0.0/10`); add
   your home network too, separated by a comma: `192.168.1.0/24,100.64.0.0/10`. Leave the VPN out if you would
   rather keep the lower *away* quality on mobile data.
4. Pair the TV and phone apps as usual; they reach Deplex through the VPN like any other device.

## Level 3: your own domain

```mermaid
flowchart LR
  user["Browser or app"] -- "https:// (443)" --> router["Router"]
  subgraph server["Your server"]
    router -- "443 and 80 only" --> proxy["Reverse proxy<br/>(Traefik, Caddy)<br/>+ CrowdSec"]
    proxy -- "127.0.0.1:8080 or Docker network" --> deplex["Deplex"]
  end
  router -. "8080 never" .-x deplex
```

Family members open `https://media.example.org` without a VPN. This publishes a sign-in page to the whole internet,
so every item below matters.

**Checklist**

- [ ] **Domain and DNS.** Point a name (an A record, and AAAA for IPv6) at your home connection. If your provider
  changes your address, use a dynamic DNS service. Behind carrier-grade NAT (no public address) this level does not
  work; use a VPN, or a tunnel such as Cloudflare Tunnel, and read its terms on video streaming first.
- [ ] **Reverse proxy with https.** It receives the connection, gets a free certificate from Let's Encrypt and passes
  the request to Deplex. Deplex listens only on this computer (`DEPLEX_BIND=127.0.0.1`), or with the Traefik overlay
  has no published port at all.
- [ ] **Port forwarding:** only 443 (and 80, which Let's Encrypt uses to check the domain) to the reverse proxy.
  Never 8080.
- [ ] **Address in Deplex:** `https://media.example.org` in the setup wizard, **Administration → Status**, or
  `DEPLEX_PUBLIC_URL`. With https, session cookies get the `Secure` flag.
- [ ] **Trusted proxy:** `DEPLEX_PROXY_HOST` names the proxy whose `X-Real-Ip` header Deplex believes (the Traefik
  overlay sets `traefik`). For a proxy running on the host itself, use the gateway address of Deplex's network
  (`docker network inspect deplex_default`, *Gateway*). Without it Deplex cannot tell home devices from outside ones.
- [ ] **CrowdSec** (or fail2ban) at the proxy: blocks known attackers and repeated failed sign-ins before they
  reach Deplex.
- [ ] **Two-factor sign-in** (TOTP) on every account, at least the administrators: **Settings → Account**.
- [ ] **Administration only from home:** restrict `/api/admin` to your home network or VPN at the proxy if you can.
- [ ] **Updates:** run the installer again when a new release comes out; the release notes say when an update fixes
  a security issue. See also [SECURITY.md](../SECURITY.md).

### Traefik

If you already run Traefik with a Let's Encrypt resolver, add the overlay `deploy/compose.traefik.yaml`: it
connects Deplex to Traefik's network, removes the published port and adds a rate limit. The variables are in
[install.md → HTTPS and reverse proxies](install.md#https-and-reverse-proxies). In `.env`:

```sh
COMPOSE_FILE=compose.yaml:compose.traefik.yaml
DEPLEX_HOST=media.example.org
DEPLEX_PUBLIC_URL=https://media.example.org
```

### Caddy on the same computer

```
media.example.org {
	reverse_proxy 127.0.0.1:8080 {
		header_up X-Real-Ip {remote_host}
	}
}
```

Caddy gets the certificate itself. Set `DEPLEX_PROXY_HOST` to the gateway address of Deplex's network as above.

### CrowdSec

Install the [CrowdSec](https://www.crowdsec.net) agent with the collection for your proxy (`crowdsecurity/traefik`
or `crowdsecurity/caddy`) and the matching *bouncer*, which blocks the addresses CrowdSec flags. The agent reads the
proxy's access log; the bouncer runs in the proxy (a Traefik plugin or a Caddy module).

### Single sign-on (Authentik, Pocket ID and others)

An identity provider gives the family one sign-in with two-factor and passkeys for all your services. Connect it
**to Deplex through OpenID Connect** ([configuration.md → Single sign-on](configuration.md#single-sign-on-openid-connect));
local accounts keep working beside it.

Do **not** put the provider in front of Deplex as forward-auth (a sign-in wall in the proxy). The Android TV and
phone apps and Chromecast talk to Deplex directly and cannot pass a sign-in page; with forward-auth they stop
working.

### Running Deplex on a rented server (VPS)

A VPS has a public address on the machine itself, so any port Docker publishes is open to the internet unless a
firewall blocks it, and Docker's published ports bypass `ufw`. Use level 3 with `DEPLEX_BIND=127.0.0.1` or the
Traefik overlay, or level 2 with Deplex reachable only through the VPN. The installer warns when it sees a public
address and then suggests level 3.
