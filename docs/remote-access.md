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

Level 3 also covers an address that works **only at home and on your VPN**, such as
`https://media.home.example.org` with your own DNS and a certificate, and nothing opened in the router: see
[An address only for home and VPN](#an-address-only-for-home-and-vpn). Need a domain first? See
[Getting a domain](#getting-a-domain).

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
- **Full quality at home:** since 0.41.0, devices with a private address (`192.168.x.x`, `10.x.x.x`, `172.16–31.x.x`
  and IPv6 local addresses) get full quality even when `DEPLEX_HOME_NETWORKS` is empty. Addresses of Deplex's own
  container networks (for example a reverse proxy in the same Docker network) do not count. Home-only link cards and
  Chromecast still need `DEPLEX_HOME_NETWORKS`, for example `192.168.1.0/24`; once it is set, only those networks
  count as home for quality too.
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
   **Administration → Server settings** if family members mostly use Deplex through the VPN.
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

The installer asks how your address reaches Deplex:

| Choice | What happens |
|---|---|
| **1. First time** (`--proxy edge`) | The installer sets up the [bundled reverse proxy](#the-bundled-reverse-proxy): Traefik with a free certificate from Let's Encrypt, and CrowdSec. You only set up the DNS and forward ports 80 and 443. |
| **2. I already run Traefik** (`--proxy traefik`) | Deplex joins your Traefik's network ([Traefik](#traefik) below); it has no port of its own. |
| **3. Another reverse proxy** (`--proxy other`) | Caddy, nginx, Nginx Proxy Manager, HAProxy …, on this computer or on another one ([Your own reverse proxy](#your-own-reverse-proxy) below). |

**Checklist**

- [ ] **Domain and DNS.** Point a name (an A record, and AAAA for IPv6) at your home connection. If your provider
  changes your address, use a dynamic DNS service. Behind carrier-grade NAT (no public address) this level does not
  work; use a VPN, or a tunnel such as Cloudflare Tunnel, and read its terms on video streaming first.
- [ ] **Reverse proxy with https.** It receives the connection, gets a free certificate from Let's Encrypt and passes
  the request to Deplex. Deplex listens only on this computer (`DEPLEX_BIND=127.0.0.1`), or with the Traefik overlay
  has no published port at all.
- [ ] **Port forwarding:** only 443 (and 80, which Let's Encrypt uses to check the domain) to the reverse proxy.
  Never 8080.
- [ ] **Address in Deplex:** `https://media.example.org` in the setup wizard, **Administration → Server settings**, or
  `DEPLEX_PUBLIC_URL`. With https, session cookies get the `Secure` flag.
- [ ] **Trusted proxy:** `DEPLEX_PROXY_HOST` names the proxy whose `X-Real-Ip` header Deplex believes. The installer
  sets it for every choice: `deplex-edge`, `traefik`, `gateway` (your proxy on this computer) or your proxy's
  address. Without it Deplex sees every visitor as the proxy: it cannot tell home devices from outside ones, and the
  sign-in rate limit is shared by the whole family.
- [ ] **CrowdSec** (or fail2ban) at the proxy: blocks known attackers and repeated failed sign-ins before they
  reach Deplex.
- [ ] **Two-factor sign-in** (TOTP) on every account, at least the administrators: **Settings → Sign-in and security**.
- [ ] **Administration only from home:** restrict `/api/admin` to your home network or VPN at the proxy if you can.
- [ ] **Updates:** run the installer again when a new release comes out; the release notes say when an update fixes
  a security issue. See also [SECURITY.md](../SECURITY.md).

### The bundled reverse proxy

```mermaid
flowchart LR
  user["Browser or app"] -- "https:// (443)" --> router["Router: 80 and 443"]
  subgraph pc["This computer"]
    router --> edge["deplex-edge<br/>Traefik + bouncer"]
    edge -- "ban list every minute" --> cs["deplex-crowdsec"]
    edge -. "access log" .-> cs
    edge --> deplex["Deplex"]
  end
  le(("Let's Encrypt")) -. "certificate (port 80)" .-> edge
```

`deploy/compose.edge.yaml` adds two containers:

- **`deplex-edge`**: Traefik with the CrowdSec bouncer built into the image (`ghcr.io/nrahkko/deplex-edge`, versions
  pinned and updated with each Deplex release). It gets the certificate from Let's Encrypt through port 80, redirects
  http to https, sets HSTS and a rate limit, and passes requests to Deplex. It has **no access to Docker**: its routes
  come from a file in the image.
- **`deplex-crowdsec`**: reads Traefik's access log and bans addresses that scan, brute-force sign-in or try known
  attacks (collections `crowdsecurity/traefik` and `crowdsecurity/http-cve`). A banned address gets *403* for as long
  as the ban lasts. If CrowdSec is down, requests still pass, so a restart does not take the site down.

The installer writes these to `.env`:

| Variable | |
|---|---|
| `COMPOSE_FILE` | `compose.yaml:compose.edge.yaml` (Windows: `;` between the files) |
| `DEPLEX_HOST` | Your domain |
| `DEPLEX_EDGE_EMAIL` | Optional: Let's Encrypt warns this address about certificates that fail to renew |
| `DEPLEX_EDGE_BOUNCER_KEY`, `DEPLEX_EDGE_READ_KEY` | Random keys: Traefik's bouncer bans; Deplex's key can only read the ban list |
| `DEPLEX_CROWDSEC_OFFLINE` | `true` keeps CrowdSec fully local (see below); default `false` |

At home Deplex also stays reachable on the home network at `http://<this computer>:8080`, so TVs work even when the
router cannot reach your own domain from inside. On a machine with a public address (a rented server) the installer
makes Deplex listen only on the computer itself.

**Administration → Server settings → Security of your address** shows the certificate (issuer, expiry, whether browsers trust
it) and CrowdSec (running, number of banned addresses). It only reads; nothing there changes the edge.

**Privacy:** by default CrowdSec shares the addresses that attack you, and the scenario they triggered, with the
CrowdSec community, and receives the community blocklist in return. It does not see your family's traffic or
accounts. Set `DEPLEX_CROWDSEC_OFFLINE=true` in `.env` and run `docker compose up -d` to turn that off; local bans
still work.

#### Behind another proxy

If something else already answers on port 443 at home (HAProxy on your router, another Traefik), it can keep the port and
pass only Deplex's name on, **without decrypting it** (0.42.1). Deplex's own proxy still gets the certificate and
CrowdSec still protects it.

```
sh install.sh --access domain --proxy edge --domain media.example.org --edge-behind 192.168.1.1
```

`192.168.1.1` is the address of the proxy in front, as this computer sees it. In that proxy:

- route by the TLS server name (SNI) in TCP mode to `https` port 443 of this computer; HAProxy:
  `use_backend deplex if { req.ssl_sni -i media.example.org }`
- send the PROXY protocol, so that Deplex and CrowdSec see the visitor and not the proxy; HAProxy: `send-proxy-v2` on the
  `server` line, Traefik: `proxyProtocol` on the TCP service.

The installer sets `DEPLEX_EDGE_PROXY_PROTOCOL` (only this address is believed) and `DEPLEX_EDGE_CHALLENGE=tlschallenge=true`:
the certificate comes through port 443, so port 80 needs no change. **Without the PROXY protocol every visitor looks like
the proxy in front**, and one ban would shut out the whole family. `--edge-behind none` goes back to the default.

**If the certificate does not arrive**, check that the domain's A record points to your public address, that ports
80 and 443 reach this computer from outside (test from a phone on mobile data), and that your connection has a public
address (not CGNAT). Then `docker compose restart deplex-edge`; `docker logs deplex-edge` shows Let's Encrypt's
answer.

**Updating** works as before: run the installer again. It fetches the overlay of the new release, checked against
the release's `SHA256SUMS`, with the matching `deplex-edge` image.

### Traefik

If you already run Traefik with a Let's Encrypt resolver, add the overlay `deploy/compose.traefik.yaml`: it
connects Deplex to Traefik's network, removes the published port and adds a rate limit. The variables are in
[install.md → HTTPS and reverse proxies](install.md#https-and-reverse-proxies). In `.env`:

```sh
COMPOSE_FILE=compose.yaml:compose.traefik.yaml
DEPLEX_HOST=media.example.org
DEPLEX_PUBLIC_URL=https://media.example.org
```

### Your own reverse proxy

Choice 3 (`--proxy other`) is for any other reverse proxy. The installer asks where it runs:

| Where your proxy runs | Option | Deplex listens on | Deplex believes the client address from |
|---|---|---|---|
| **On this computer**, also inside the same container or VM (LXC, Proxmox, Unraid …) | `--proxy-host gateway` (the default) | `127.0.0.1:8080` only | connections from this computer (`DEPLEX_PROXY_HOST=gateway`) |
| **On another computer** | `--proxy-host 192.168.1.5` | the network (`0.0.0.0:8080`) | that address only |

With your proxy on another computer, port 8080 is open on your home network: allow only the proxy's address to it
in the computer's firewall. Either way, run the installer again with these options to change the setting later.

**Already installed at level 1 or 2?** Run the installer again with the same folder and the new choices; the
database, settings, accounts and media stay as they are (if the run also moves to a newer version, the installer
takes a database backup first):

```sh
curl -fsSL https://github.com/nrahkko/deplex/releases/latest/download/install.sh | sh -s -- --proxy other --domain media.home.example.org --home-network 192.168.1.0/24,100.64.0.0/10
```

Deplex then stops answering at `http://<this computer's address>:8080`. Set up your proxy first, then sign in again
at the new https address in browsers, and give the TV and phone apps the new address.

What Deplex needs from the proxy:

1. **https** with a certificate browsers trust (Let's Encrypt, or a wildcard certificate you already have).
2. Pass the client's address in **`X-Real-Ip`**, overwriting anything the client sent.
3. **WebSockets** and long responses (video) must pass; the examples below do that.
4. Set the https address in the setup wizard or **Administration → Server settings**.

Deplex itself publishes only port 8080. Its database and media engine (Jellyfin) have no published ports, so a
listener such as SSH on the same machine belongs to the machine, not to Deplex.

**Caddy:**

```
media.example.org {
	reverse_proxy 127.0.0.1:8080 {
		header_up X-Real-Ip {client_ip}
	}
}
```

**nginx:**

```nginx
location / {
    proxy_pass http://127.0.0.1:8080;
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
    proxy_buffering off;
    proxy_read_timeout 1h;
}
```

**Nginx Proxy Manager:** a proxy host to `127.0.0.1` port `8080` (or this computer's address) with *Websockets
Support* on, and under *Advanced*: `proxy_set_header X-Real-IP $remote_addr;`.

#### A proxy in front of another proxy

Some homelabs have one front proxy for the whole network and a second one next to each service (for example a
Caddy on every VM or container that keeps the service on `127.0.0.1`). Deplex then sees the inner proxy, and the
inner proxy must pass on the address the front proxy saw. In Caddy, trust the front proxy in the inner one's global
options; `{client_ip}` is then the real client:

```
{
	servers {
		trusted_proxies static 192.168.1.2
	}
}

media.home.example.org {
	reverse_proxy 127.0.0.1:8080 {
		header_up X-Real-Ip {client_ip}
	}
}
```

Replace `192.168.1.2` with your front proxy's address. If the inner proxy uses a certificate from your own CA (for
example step-ca), only the front proxy has to trust that CA; Deplex itself stays on plain http behind
`127.0.0.1`.

### An address only for home and VPN

You can give Deplex a real name and a trusted certificate without opening anything in the router:

1. **A name in your own DNS.** Your home DNS server (router, AdGuard Home, Pi-hole, Unbound …) answers
   `media.home.example.org` with the address of your proxy. Add the same record in your VPN's DNS (Tailscale: split
   DNS, NetBird: DNS settings) so phones away from home find it too. Nothing points to your home in public DNS.
2. **A certificate through the DNS challenge.** Let's Encrypt cannot reach your proxy, so it checks a temporary TXT
   record instead: your proxy creates it through your DNS provider's API ([Caddy](https://caddyserver.com/docs/automatic-https#dns-challenge):
   a build with your provider's DNS module; Traefik: `dnsChallenge`). A **wildcard** certificate
   (`*.home.example.org`) covers every service and keeps their names out of the public certificate logs (see
   [Getting a domain](#getting-a-domain)). The bundled reverse proxy (choice 1) uses the http challenge and needs
   ports 80 and 443, so use your own proxy here.
3. **Install:** `--access domain --proxy other --domain media.home.example.org` and your home and VPN networks with
   `--home-network 192.168.1.0/24,100.64.0.0/10`, so devices there count as home.

**TVs and Chromecast.** A TV app or a Chromecast must find the name too. Chromecast and some other Google devices
are known to ask Google's DNS (8.8.8.8) instead of yours, and Google's DNS does not know a name that exists only at
home. If casting does not start, either let your router answer DNS queries to 8.8.8.8 and 8.8.4.4 itself (a DNS
redirect rule), or add the name to public DNS with your proxy's private address (for example `192.168.1.2`): the name
becomes public, but the address leads nowhere outside your home.

### CrowdSec

The bundled reverse proxy sets CrowdSec up for you. With your own proxy, install the [CrowdSec](https://www.crowdsec.net) agent with the collection for your proxy (`crowdsecurity/traefik`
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

## Getting a domain

A domain (`example.org`) costs about 5–20 € a year. You need it for level 3; for levels 1 and 2 you do not. Three
companies see something about you: the **registrar** you buy the domain from, the **DNS provider** that answers for
it (often the same company), and the **certificate authority** (Let's Encrypt). Choose them with your family's privacy
in mind.

**What to look for**

- **A registrar in Europe.** Your name, address and payment details stay under the GDPR and an authority you can
  contact in your own language. EU registrars hide private persons' contact details from the public WHOIS by
  default; for a `.fi` domain owned by a private person Traficom publishes only the domain name itself.
- **A DNS API**, if you want the DNS challenge (an address only for home and VPN, or a wildcard certificate). Check
  that your proxy supports the provider: Traefik and the bundled proxy use [lego](https://go-acme.github.io/lego/dns/),
  Caddy needs a build with the provider's module ([caddyserver.com/download](https://caddyserver.com/download)).
  Use an API key limited to DNS changes, and keep it next to the proxy only.
- **Two-factor sign-in and a transfer lock** on the registrar account. Whoever controls the account can point your
  name elsewhere.

**European choices** (examples, not endorsements; prices and terms change, so compare yourself)

| Provider | Country | Registrar | DNS with an API |
|---|---|---|---|
| [Gandi](https://www.gandi.net) | France | ✓ | ✓ |
| [OVHcloud](https://www.ovhcloud.com) | France | ✓ | ✓ |
| [INWX](https://www.inwx.com) | Germany | ✓ | ✓ |
| [netcup](https://www.netcup.com) | Germany | ✓ | ✓ |
| [Infomaniak](https://www.infomaniak.com) | Switzerland | ✓ | ✓ |
| [deSEC](https://desec.io) | Germany (non-profit) | – | ✓ free, with DNSSEC |

For a `.fi` domain, Traficom lists the registrars that sell them: [Search for registrars](https://traficom.fi/en/communications/fi-domains/search-registrars).
You can buy the domain from one company and move its DNS to another (for example deSEC), by changing the name
servers at the registrar.

**Privacy beyond the registrar**

- **Every name in a certificate is public.** Certificate authorities log each certificate in public
  *Certificate Transparency* logs, which anyone can search ([crt.sh](https://crt.sh)). A certificate for
  `deplex.example.org` tells the world that the name exists. A wildcard certificate (`*.home.example.org`) shows only
  the wildcard.
- **Public DNS records are public too.** For an address only for home and VPN, keep the records in your own DNS
  and publish nothing but the temporary challenge records.
- **Do not put a decrypting CDN in front of Deplex.** A proxying CDN or tunnel service (for example Cloudflare's
  proxy or Tunnel) ends the https connection on its own servers and sees every password, every page and every video
  your family opens. Many also limit video streaming in their terms. Point your name straight at your home, or use a
  VPN.
- **The name itself** is public. It does not have to contain your family name.

Guides: [Caddy: Automatic HTTPS](https://caddyserver.com/docs/automatic-https),
[Let's Encrypt: challenge types](https://letsencrypt.org/docs/challenge-types/),
[Traefik: ACME](https://doc.traefik.io/traefik/reference/install-configuration/tls/certificate-resolvers/acme/).
