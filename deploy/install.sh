#!/bin/sh
# Deplex: one-command install for macOS and Linux (Docker Compose). Run it again later to update.
#
#   curl -fsSL https://github.com/nrahkko/deplex/releases/latest/download/install.sh | sh
#   sh install.sh --media /srv/media            # or download first and read it, then run
#
# What it does:
#   1. checks Docker and Docker Compose
#   2. downloads the release's compose.yaml and checks it against the release's SHA256SUMS
#   3. first time: asks for your media folder and writes .env with a random database password
#      later runs: keeps .env and moves DEPLEX_VERSION to the new release
#   4. starts Deplex, waits for the one-time setup token, copies it to the clipboard and opens the setup page
#
# Never forward Deplex's port to the internet. On a first install the script asks how you will reach Deplex:
#   home    at home only (the default)
#   vpn     at home, and on your own devices away from home through a VPN (Tailscale, Headscale, NetBird, WireGuard)
#   domain  at your own https address behind a reverse proxy: Deplex then listens only on this computer (127.0.0.1)
# Guide for each: https://github.com/nrahkko/deplex/blob/main/docs/remote-access.md
#
# Options:
#   --dir DIR          install folder (default ~/deplex)
#   --media PATH       folder with your media in subfolders (movies/, shows/, music/ …)
#   --media-extra PATH another folder or disk for media, seen as /media2 … /media4 (up to three; repeat the option)
#   --port N           web port (default 8080)
#   --version vX.Y.Z   a specific release instead of the latest
#   --yes              no questions (needs --media on a first install)
#   --no-browser       do not open the browser
#   --no-pull          use images already on this machine
#   --check            only check that this computer is ready (Docker, port, folders, disk); changes nothing
#   --no-backup        update without the database backup (normally saved in backups/ before the version changes)
#   --compose FILE     use a local compose.yaml instead of downloading (testing, offline)
#   --access LEVEL     home, vpn or domain (asked on a first install; given on an update, it changes the level)
#   --bind ADDR        the address Deplex listens on (default 0.0.0.0; 127.0.0.1 with --access domain)
#   --home-network CIDR networks that count as home, comma separated (with --access vpn or domain; also
#                      --vpn-network; with vpn the default is 100.64.0.0/10)
#   --proxy KIND       with --access domain: edge (install the bundled Traefik + CrowdSec), traefik (your own
#                      Traefik) or other (another reverse proxy: Caddy, nginx, Nginx Proxy Manager …)
#   --proxy-host ADDR  with --proxy other: where your reverse proxy runs. gateway (default) = on this computer,
#                      Deplex listens only on 127.0.0.1; an IPv4 address = on another computer, Deplex listens on
#                      the network and believes the client address only from that computer
#   --domain NAME      with --access domain: your address, e.g. media.example.org
#   --email ADDR       with --proxy edge: Let's Encrypt warns this address about certificates that fail to renew
#   --edge-behind ADDR with --proxy edge: another proxy at this IPv4 address (a router with HAProxy, for example)
#                      already has port 443 and passes your name on without decrypting it, with the PROXY protocol;
#                      the certificate then comes through 443 only. none turns this off again.
#   --traefik-network NAME, --traefik-resolver NAME, --traefik-entrypoint NAME
#                      with --proxy traefik (defaults traefik, letsencrypt, websecure)
#   --radio on|off     Radiopaja: song recorder, live radio and podcasts, each chosen separately (asked on a
#                      first install, after a reminder about recording broadcasts)
#   --radio-recording on|off, --radio-live on|off, --radio-podcasts on|off
#                      with Radiopaja: the song recorder (default off), live radio and podcasts (default on)
#   --ai on|off        AI search by meaning (a local model on this computer; never added by itself: asked only on a
#                      first install, default no). off removes the model server and the model again.
#   --add-overlay NAME[,NAME…], --remove-overlay NAME[,NAME…]
#                      turn an optional part on or off later: nvidia, intel (hardware
#                      transcoding), livetv, livetv-fi, livetv-teksti, adbreaks (live TV), arr, sonarr (Sonarr and
#                      Radarr). Overlays already in COMPOSE_FILE are kept on updates and refreshed from the release.
set -eu

REPO="${DEPLEX_REPO:-nrahkko/deplex}"
RELEASES="${DEPLEX_RELEASES_URL:-https://github.com/$REPO/releases}"
DIR="${DEPLEX_DIR:-$HOME/deplex}"
MEDIA=""; PORT=""; VERSION=""; YES=0; BROWSER=1; PULL=1; COMPOSE_SRC=""; ACCESS=""; BIND=""; VPNNET=""
PROXY=""; PHOST=""; DOMAIN=""; EMAIL=""; EBEHIND=""; TNET=""; TRES=""; TEP=""; EXTRAS=""; EXTRAS_SET=0; RADIO=""; RADIO_REC=""; RADIO_LIVE=""; RADIO_POD=""; AI=""; AI_REMOVED=0; FIRST_INSTALL=0
OV_ADD=""; OV_DEL=""; BACKUP=1; CHECK=0
GUIDE="https://github.com/$REPO/blob/main/docs/remote-access.md"

say() { printf '%s\n' "$*"; }
die() { printf '\nError: %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
  case "$1" in
    --dir) DIR=$2; shift 2 ;;
    --media) MEDIA=$2; shift 2 ;;
    --media-extra) EXTRAS="$EXTRAS,$2"; EXTRAS_SET=1; shift 2 ;;
    --port) PORT=$2; shift 2 ;;
    --version) VERSION=$2; shift 2 ;;
    --yes|-y) YES=1; shift ;;
    --no-browser) BROWSER=0; shift ;;
    --no-pull) PULL=0; shift ;;
    --check) CHECK=1; shift ;;
    --no-backup) BACKUP=0; shift ;;
    --compose) COMPOSE_SRC=$2; shift 2 ;;
    --access) ACCESS=$2; shift 2 ;;
    --bind) BIND=$2; shift 2 ;;
    --vpn-network) VPNNET=$2; shift 2 ;;
    --home-network) VPNNET=$2; shift 2 ;;
    --proxy-host) PHOST=$2; shift 2 ;;
    --proxy) PROXY=$2; shift 2 ;;
    --domain) DOMAIN=$2; shift 2 ;;
    --email) EMAIL=$2; shift 2 ;;
    --edge-behind) EBEHIND=$2; shift 2 ;;
    --traefik-network) TNET=$2; shift 2 ;;
    --traefik-resolver) TRES=$2; shift 2 ;;
    --traefik-entrypoint) TEP=$2; shift 2 ;;
    --radio) RADIO=$2; shift 2 ;;
    --radio-recording) RADIO_REC=$2; shift 2 ;;
    --radio-live) RADIO_LIVE=$2; shift 2 ;;
    --radio-podcasts) RADIO_POD=$2; shift 2 ;;
    --ai) AI=$2; shift 2 ;;
    --add-overlay) OV_ADD="$OV_ADD $2"; shift 2 ;;
    --remove-overlay) OV_DEL="$OV_DEL $2"; shift 2 ;;
    -h|--help) sed -n '2,57p' "$0" 2>/dev/null || true; exit 0 ;;
    *) die "unknown option $1 (see --help)" ;;
  esac
done

# Questions read from the terminal, so they also work with `curl … | sh`.
ask() {
  if [ "$YES" = 1 ]; then REPLY=$2; return; fi
  [ -r /dev/tty ] || die "no terminal for questions: pass $3"
  if [ -n "$2" ]; then printf '%s [%s]: ' "$1" "$2" > /dev/tty; else printf '%s: ' "$1" > /dev/tty; fi
  read -r REPLY < /dev/tty || REPLY=""
  [ -n "$REPLY" ] || REPLY=$2
}

OS=$(uname -s)
case "$OS" in
  Darwin) DOCKER_HINT="Install OrbStack (https://orbstack.dev) or Docker Desktop, start it, and run this again." ;;
  Linux) DOCKER_HINT="Install Docker Engine (https://docs.docker.com/engine/install/) and run this again." ;;
  *) die "this script is for macOS and Linux; on Windows use install.ps1" ;;
esac

case "$ACCESS" in ""|home|vpn|domain) ;; *) die "--access is home, vpn or domain" ;; esac
case "$BIND" in *[!0-9.]*) die "--bind is an IPv4 address such as 127.0.0.1 or 0.0.0.0" ;; esac
case "$VPNNET" in *[!0-9a-fA-F.:/,]*) die "--home-network is a network such as 192.168.1.0/24,100.64.0.0/10" ;; esac
case "$PHOST" in ""|gateway) ;; *[!0-9.]*|*.*.*.*.*) die "--proxy-host is gateway or an IPv4 address" ;; *.*.*.*) ;; *) die "--proxy-host is gateway or an IPv4 address" ;; esac
[ -z "$PHOST" ] || [ -z "$PROXY" ] || [ "$PROXY" = other ] || die "--proxy-host goes with --proxy other"
[ -z "$PHOST" ] || PROXY=other
case "$PROXY" in ""|edge|traefik|other) ;; *) die "--proxy is edge, traefik or other" ;; esac
[ -z "$PROXY" ] || [ -z "$ACCESS" ] || [ "$ACCESS" = domain ] || die "--proxy goes with --access domain"
case "$EBEHIND" in ""|none) ;; *[!0-9.]*|*.*.*.*.*) die "--edge-behind is an IPv4 address (or none)" ;; *.*.*.*) ;; *) die "--edge-behind is an IPv4 address (or none)" ;; esac
[ -z "$EBEHIND" ] || [ "$PROXY" = edge ] || die "--edge-behind goes with --proxy edge"
[ -z "$PROXY" ] || ACCESS=domain
valid_domain() { case "$1" in *.*) ;; *) return 1 ;; esac; case "$1" in *[!a-zA-Z0-9.-]*|.*|*.|-*) return 1 ;; esac; }
[ -z "$DOMAIN" ] || valid_domain "$DOMAIN" || die "--domain is a name such as media.example.org"
case "$EMAIL" in ""|-|?*@?*.?*) ;; *) die "--email is an address such as you@example.org (or - for none)" ;; esac
case "$RADIO" in ""|on|off) ;; *) die "--radio is on or off" ;; esac
case "$RADIO_REC" in ""|on|off) ;; *) die "--radio-recording is on or off" ;; esac
case "$RADIO_LIVE" in ""|on|off) ;; *) die "--radio-live is on or off" ;; esac
case "$RADIO_POD" in ""|on|off) ;; *) die "--radio-podcasts is on or off" ;; esac
case "$AI" in ""|on|off) ;; *) die "--ai is on or off" ;; esac
# 0.16.0: optional overlays that can be added later (the reverse proxy and Radiopaja have their own options).
OVERLAYS="nvidia intel livetv livetv-fi livetv-teksti adbreaks arr sonarr"
overlay_of() { n=${1#compose.}; n=${n%.yaml}; case " $OVERLAYS " in *" $n "*) printf 'compose.%s.yaml' "$n" ;; *) return 1 ;; esac; }
a=""; for x in $(printf '%s' "$OV_ADD" | tr ',' ' '); do y=$(overlay_of "$x") || die "--add-overlay is one of: $OVERLAYS"; a="$a $y"; done; OV_ADD=$a
a=""; for x in $(printf '%s' "$OV_DEL" | tr ',' ' '); do y=$(overlay_of "$x") || die "--remove-overlay is one of: $OVERLAYS"; a="$a $y"; done; OV_DEL=$a
# Sonarr's missing episodes go through the arr bridge.
case " $OV_ADD " in *" compose.sonarr.yaml "*) case " $OV_ADD " in *" compose.arr.yaml "*) ;; *) OV_ADD=" compose.arr.yaml$OV_ADD" ;; esac ;; esac
EMAIL_SET=0; [ -z "$EMAIL" ] || EMAIL_SET=1; [ "$EMAIL" != - ] || EMAIL=""
for v in "$TNET" "$TRES" "$TEP"; do case "$v" in *[!a-zA-Z0-9_.-]*) die "Traefik names are letters, digits, . _ -" ;; esac; done

# A public IPv4 address on this machine (a rented server): Deplex's port would be open to the whole internet.
public_ip() {
  [ "$OS" = Linux ] && command -v ip >/dev/null 2>&1 || return 0
  for a in $(ip -4 -o addr show scope global 2>/dev/null | awk '{split($4, x, "/"); print x[1]}'); do
    case "$a" in
      10.*|192.168.*|169.254.*|172.1[6-9].*|172.2[0-9].*|172.3[01].*) ;;
      100.6[4-9].*|100.[7-9][0-9].*|100.1[01][0-9].*|100.12[0-7].*) ;;
      *) echo "$a"; return 0 ;;
    esac
  done
}

# 0.10.1: this computer's address in the home network (a private IPv4 address), for the setup wizard and the
# messages below. Finding the route does not send anything.
lan_ip() {
  a=""
  case "$OS" in
    Darwin) for i in en0 en1 en2 en3; do a=$(ipconfig getifaddr "$i" 2>/dev/null || true); [ -z "$a" ] || break; done ;;
    *) command -v ip >/dev/null 2>&1 && a=$(ip -4 route get 1.1.1.1 2>/dev/null | awk '{for (i = 1; i < NF; i++) if ($i == "src") {print $(i + 1); exit}}') ;;
  esac
  case "$a" in 10.*|192.168.*|172.1[6-9].*|172.2[0-9].*|172.3[01].*) echo "$a" ;; esac
}

set_env() {
  awk -v k="$1" -v v="$2" 'BEGIN{d=0} index($0, k "=")==1 {print k "=" v; d=1; next} {print} END{if(!d) print k "=" v}' "$ENV" > "$TMP/env"
  cat "$TMP/env" > "$ENV"
}

choose_access() {
  PUB=$(public_ip)
  say "Before you start: Deplex holds your family's accounts and decides what children may watch."
  say "Never forward its port to the internet. To use Deplex away from home, use a VPN or a reverse proxy"
  say "with https; the guide for each: $GUIDE"
  if [ -n "$PUB" ]; then
    say ""
    say "WARNING: this machine has a public internet address ($PUB). Any port Deplex listens on here is open"
    say "to the whole internet unless a firewall blocks it. Choose 3 (own address, Deplex listens only on this"
    say "machine) or 2 with a firewall that lets only your VPN in."
  fi
  if [ -z "$ACCESS" ]; then
    def=1; [ -z "$PUB" ] || def=3
    say ""
    say "How will you use Deplex?"
    say "  1  At home only: devices on your home network"
    say "  2  At home, and on your own phones and laptops away from home through a VPN"
    say "  3  At your own address such as https://media.example.org, behind a reverse proxy: open to the"
    say "     internet, or only on your home network and VPN (your own DNS name and certificate)"
    ask "Choose 1, 2 or 3" "$def" "--access home|vpn|domain"
    case "$REPLY" in 1|home) ACCESS=home ;; 2|vpn) ACCESS=vpn ;; 3|domain) ACCESS=domain ;; *) die "choose 1, 2 or 3" ;; esac
  fi
  [ "$ACCESS" != domain ] || { say ""; choose_proxy; }
  if [ -z "$BIND" ]; then if [ "$ACCESS" = domain ]; then BIND=127.0.0.1; else BIND=0.0.0.0; fi; fi
  if [ "$ACCESS" != home ] && [ -z "$VPNNET" ]; then
    say "Networks that count as home (full quality, home-only links, casting to TVs): your VPN, and comma"
    say "separated your home network too, e.g. 192.168.1.0/24,100.64.0.0/10. Tailscale, Headscale and NetBird"
    say "use 100.64.0.0/10."
    if [ "$ACCESS" = vpn ]; then def=100.64.0.0/10; else def=-; fi
    ask "Home networks (- to skip)" "$def" "--home-network CIDR"
    case "$REPLY" in -) VPNNET="" ;; *[!0-9a-fA-F.:/,]*) die "not a network: $REPLY" ;; *) VPNNET=$REPLY ;; esac
  fi
  say ""
}

port_busy() {
  if command -v lsof >/dev/null 2>&1; then lsof -nP -iTCP:"$1" -sTCP:LISTEN >/dev/null 2>&1
  elif command -v ss >/dev/null 2>&1; then ss -ltnH "sport = :$1" 2>/dev/null | grep -q .
  else return 1
  fi
}
random_key() { if command -v openssl >/dev/null 2>&1; then openssl rand -hex 24; else od -An -tx1 -N24 /dev/urandom | tr -d ' \n'; fi; }

# Level 3: how the address reaches Deplex (0.8.0).
choose_proxy() {
  # Without questions and without a domain (e.g. --yes on a rented server): only listen on this machine.
  if [ -z "$PROXY" ] && [ "$YES" = 1 ] && [ -z "$DOMAIN" ]; then PROXY=other; fi
  if [ -z "$PROXY" ]; then
    say "How will your address reach Deplex?"
    say "  1  First time: install a ready reverse proxy here (Traefik with a free https certificate from"
    say "     Let's Encrypt, and CrowdSec, which bans attacking addresses)"
    say "  2  I already run Traefik"
    say "  3  I use another reverse proxy (Caddy, nginx, Nginx Proxy Manager, HAProxy ...)"
    ask "Choose 1, 2 or 3" "1" "--proxy edge|traefik|other"
    case "$REPLY" in 1|edge) PROXY=edge ;; 2|traefik) PROXY=traefik ;; 3|other) PROXY=other ;; *) die "choose 1, 2 or 3" ;; esac
  fi
  if [ -z "$DOMAIN" ] && { [ "$PROXY" != other ] || [ "$YES" = 0 ]; }; then
    if [ "$PROXY" = other ]; then def="-"; else def=""; fi
    ask "Your address (domain name, e.g. media.example.org${def:+; - to skip})" "$def" "--domain NAME"
    DOMAIN=$REPLY; [ "$DOMAIN" != - ] || DOMAIN=""
  fi
  [ -n "$DOMAIN" ] || [ "$PROXY" = other ] || die "no domain name given (--domain NAME)"
  [ -z "$DOMAIN" ] || valid_domain "$DOMAIN" || die "not a domain name: $DOMAIN"
  case "$PROXY" in
    edge)
      for p in 80 443; do
        docker inspect deplex-edge >/dev/null 2>&1 || ! port_busy "$p" || die "port $p is already in use on this computer, probably by another reverse proxy. Use it instead: --proxy traefik or --proxy other"
      done
      if [ "$EMAIL_SET" = 0 ]; then
        ask "Email for Let's Encrypt's renewal warnings (optional, - to skip)" "-" "--email ADDR"
        case "$REPLY" in -) EMAIL="" ;; ?*@?*.?*) EMAIL=$REPLY ;; *) die "not an email address: $REPLY" ;; esac
      fi
      # P1: at home Deplex stays reachable on the home network too (TVs need no hairpin NAT); on a machine with a
      # public address only through the edge.
      if [ -z "$BIND" ]; then if [ -n "${PUB:-}" ]; then BIND=127.0.0.1; else BIND=0.0.0.0; fi; fi ;;
    traefik)
      [ -n "$TNET" ] || TNET=traefik
      [ -n "$TRES" ] || TRES=letsencrypt
      [ -n "$TEP" ] || TEP=websecure
      docker network inspect "$TNET" >/dev/null 2>&1 || die "Docker network '$TNET' not found: give your Traefik's network with --traefik-network NAME"
      [ -n "$BIND" ] || BIND=127.0.0.1 ;;
    other)
      # 0.21.1: Deplex must know the proxy, or every family member looks like one address (the proxy's): the
      # sign-in rate limit would then be shared and the home network not recognised.
      # An explicit --bind to the network without --proxy-host: nobody is trusted (as before 0.21.1).
      if [ -z "$PHOST" ] && [ -n "$BIND" ]; then case "$BIND" in 127.*) ;; *) PHOST=none ;; esac; fi
      if [ -z "$PHOST" ] && [ "$YES" = 0 ]; then
        say "Where does your reverse proxy run?"
        say "  1  On this computer (also: in this same container or VM). Deplex listens only on 127.0.0.1."
        say "  2  On another computer. Deplex listens on the network; give that computer's address."
        ask "Choose 1 or 2" "1" "--proxy-host gateway|ADDR"
        case "$REPLY" in
          1|gateway) PHOST=gateway ;;
          2) ask "The reverse proxy's IPv4 address" "" "--proxy-host ADDR"; PHOST=$REPLY ;;
          *.*.*.*) PHOST=$REPLY ;;
          *) die "choose 1 or 2" ;;
        esac
        case "$PHOST" in *[!0-9.]*|"") die "not an IPv4 address: $PHOST" ;; esac
      fi
      [ -n "$PHOST" ] || PHOST=gateway
      if [ "$PHOST" = none ]; then
        PHOST=""
        say "Note: Deplex listens on $BIND and trusts no reverse proxy, so it sees every visitor as the proxy's address."
        say "Give the proxy's address with --proxy-host ADDR."
      elif [ "$PHOST" = gateway ]; then
        [ -n "$BIND" ] || BIND=127.0.0.1
        case "$BIND" in 127.*) ;; *) die "with the reverse proxy on this computer Deplex listens on 127.0.0.1 (--bind $BIND would let other machines pose as your proxy); give the proxy's address with --proxy-host instead" ;; esac
      else
        [ -n "$BIND" ] || BIND=0.0.0.0
      fi ;;
  esac
}

# Settings for the chosen proxy into .env (first install and --proxy on an update).
write_proxy() {
  set_env DEPLEX_PROXY "$PROXY"
  if [ -n "$DOMAIN" ]; then
    set_env DEPLEX_HOST "$DOMAIN"
    set_env DEPLEX_PUBLIC_URL "https://$DOMAIN"
  fi
  case "$PROXY" in
    edge)
      grep -q '^DEPLEX_EDGE_BOUNCER_KEY=.' "$ENV" || set_env DEPLEX_EDGE_BOUNCER_KEY "$(random_key)"
      grep -q '^DEPLEX_EDGE_READ_KEY=.' "$ENV" || set_env DEPLEX_EDGE_READ_KEY "$(random_key)"
      set_env DEPLEX_EDGE_EMAIL "$EMAIL"
      case "$EBEHIND" in
        "") ;;
        none) set_env DEPLEX_EDGE_PROXY_PROTOCOL ""; set_env DEPLEX_EDGE_CHALLENGE "" ;;
        *) set_env DEPLEX_EDGE_PROXY_PROTOCOL "$EBEHIND"; set_env DEPLEX_EDGE_CHALLENGE tlschallenge=true ;;
      esac ;;
    traefik)
      set_env DEPLEX_TRAEFIK_NETWORK "$TNET"
      set_env DEPLEX_TRAEFIK_RESOLVER "$TRES"
      set_env DEPLEX_TRAEFIK_ENTRYPOINT "$TEP" ;;
  esac
  # The bundled proxy and Traefik overlays name their proxy themselves.
  if [ "$PROXY" = other ]; then set_env DEPLEX_PROXY_HOST "$PHOST"
  elif grep -q '^DEPLEX_PROXY_HOST=' "$ENV"; then set_env DEPLEX_PROXY_HOST ""; fi
}

# 0.18.0: a database backup before the version changes, in backups/ next to .env (the five newest are kept). Deplex
# migrates its database when the new version starts, and going back to an earlier version needs this backup.
backup_db() {
  if [ "$BACKUP" = 0 ]; then say "No database backup (--no-backup)"; return 0; fi
  if [ -z "$(cd "$DIR" && docker compose ps -q deplex-db 2>/dev/null)" ]; then
    say "Starting the database for the backup…"
    (cd "$DIR" && docker compose up -d deplex-db </dev/null >/dev/null 2>&1) || die "the database did not start for the backup; nothing was changed (--no-backup updates without one)"
  fi
  n=0
  # 0.18.1: every `docker compose exec` reads stdin, which is this script itself with `curl … | sh`: without
  # </dev/null it swallowed the rest of the script and the update stopped silently after the backup.
  until (cd "$DIR" && docker compose exec -T deplex-db pg_isready -U deplex -d deplex </dev/null >/dev/null 2>&1); do
    n=$((n + 1)); [ "$n" -lt 30 ] || die "the database is not ready for the backup; nothing was changed (--no-backup updates without one)"
    sleep 2
  done
  b="$DIR/backups"
  (umask 077 && mkdir -p "$b")
  f="$b/deplex-db-$1-$(date +%Y%m%d-%H%M%S).dump"
  say "Backing up the database to $f"
  if (cd "$DIR" && docker compose exec -T deplex-db pg_dump -U deplex -Fc -f /tmp/deplex-backup.dump deplex </dev/null \
      && docker compose cp deplex-db:/tmp/deplex-backup.dump "$f" </dev/null >/dev/null 2>&1 \
      && docker compose exec -T deplex-db rm -f /tmp/deplex-backup.dump </dev/null) && [ -s "$f" ]; then
    chmod 600 "$f"
    # The names are the installer's own (no spaces); ls -t is the portable way to sort by age (macOS has no find -printf).
    # shellcheck disable=SC2012
    ls -1t "$b"/deplex-db-*.dump 2>/dev/null | tail -n +6 | while IFS= read -r x; do rm -f "$x"; done
  else
    rm -f "$f"
    die "the database backup failed; nothing was changed (--no-backup updates without one)"
  fi
}

# The overlays in use: the reverse proxy's and Radiopaja's from .env (0.15.0), and since 0.16.0 every other overlay
# already in COMPOSE_FILE (GPU, live TV, Sonarr …), with --add-overlay / --remove-overlay applied.
compose_files() {
  OV_OLD=$(sed -n 's/^COMPOSE_FILE=//p' "$ENV")
  f="compose.yaml"
  case "$(sed -n 's/^DEPLEX_PROXY=//p' "$ENV")" in
    edge) f="$f:compose.edge.yaml" ;;
    traefik) f="$f:compose.traefik.yaml" ;;
  esac
  [ "$(sed -n 's/^DEPLEX_RADIO=//p' "$ENV")" != 1 ] || f="$f:compose.radio.yaml"
  [ "$(sed -n 's/^DEPLEX_AI=//p' "$ENV")" != 1 ] || f="$f:compose.ai.yaml"
  for x in $(printf '%s' "$OV_OLD" | tr ':' ' ') $OV_ADD; do
    case "$x" in compose.yaml|compose.edge.yaml|compose.traefik.yaml|compose.radio.yaml|compose.ai.yaml) continue ;; esac
    case " $OV_DEL " in *" $x "*) continue ;; esac
    case ":$f:" in *":$x:"*) ;; *) f="$f:$x" ;; esac
  done
  set_env COMPOSE_FILE "$f"
  extra=$(printf '%s' "$f" | tr ':' '\n' | sed -n 's/^compose\.\(.*\)\.yaml$/\1/p' | grep -Ev '^(edge|traefik|radio|ai)$' | tr '\n' ' ' | sed 's/ *$//')
  [ -z "$extra$OV_ADD$OV_DEL" ] || say "Optional parts: ${extra:-none} (change: --add-overlay / --remove-overlay NAME)"
}

# 0.15.0: Radiopaja. Recording a broadcast may be restricted where you live: the notice is shown before the question.
radio_notice() {
  say ""
  say "Radiopaja — read this before you choose:"
  say "  The song recorder records a wished song from your radio channels when it plays, into the music library"
  say "  Radiopaja. Recording radio broadcasts may be restricted where you live: check the laws and regulations"
  say "  that apply to you (copyright, copying for private use, the broadcasters' terms) before you turn it on."
  say "  You are responsible for how you use your own Deplex server."
  say "  Choose each part separately. Live radio and podcasts do not record anything."
}
# One part of Radiopaja: $1 = variable, $2 = option value (on/off/empty), $3 = question, $4 = default, $5 = option name.
radio_part() {
  case "$2" in
    on) set_env "$1" 1; return 0 ;;
    off) set_env "$1" 0; return 0 ;;
  esac
  grep -q "^$1=." "$ENV" && return 0
  ask "$3 yes/no" "$4" "$5 on|off"
  case "$REPLY" in y|Y|yes|Yes|YES|k|kyllä) set_env "$1" 1 ;; *) set_env "$1" 0 ;; esac
}
radio_on() { [ "$(sed -n "s/^$1=//p" "$ENV")" = 1 ]; }
choose_radio() {
  cur=$(sed -n 's/^DEPLEX_RADIO=//p' "$ENV")
  if [ -z "$RADIO" ] && [ -z "$cur" ]; then
    ask "Add Radiopaja (song recorder, live radio, podcasts — you choose each)? yes/no" "no" "--radio on|off"
    case "$REPLY" in y|Y|yes|Yes|YES|k|kyllä) RADIO=on ;; *) RADIO=off ;; esac
  fi
  case "$RADIO" in
    on) set_env DEPLEX_RADIO 1 ;;
    off) set_env DEPLEX_RADIO 0; return 0 ;;
  esac
  radio_on DEPLEX_RADIO || return 0
  grep -q '^DEPLEX_RADIO_KEY=.' "$ENV" || set_env DEPLEX_RADIO_KEY "$(random_key)"
  # The reminder whenever a part is still to be chosen, or the recorder is being turned on.
  if ! grep -q '^DEPLEX_RADIO_RECORDING=.' "$ENV" || ! grep -q '^DEPLEX_RADIO_LIVE=.' "$ENV" \
    || ! grep -q '^DEPLEX_RADIO_PODCASTS=.' "$ENV" || { [ "$RADIO_REC" = on ] && ! radio_on DEPLEX_RADIO_RECORDING; }; then
    radio_notice
  fi
  radio_part DEPLEX_RADIO_RECORDING "$RADIO_REC" "  [ ] Song recorder: record wished songs from the radio channels?" "no" "--radio-recording"
  radio_part DEPLEX_RADIO_LIVE "$RADIO_LIVE" "  [ ] Live radio: listen to the channels with a guide?" "yes" "--radio-live"
  radio_part DEPLEX_RADIO_PODCASTS "$RADIO_POD" "  [ ] Podcasts: RSS subscriptions (one example feed to start; remove it any time)?" "yes" "--radio-podcasts"
  parts=""
  radio_on DEPLEX_RADIO_RECORDING && parts="$parts song recorder,"
  radio_on DEPLEX_RADIO_LIVE && parts="$parts live radio,"
  radio_on DEPLEX_RADIO_PODCASTS && parts="$parts podcasts,"
  if [ -z "$parts" ]; then
    set_env DEPLEX_RADIO 0
    say "Radiopaja: no part chosen, so Radiopaja stays off (change: --radio on with --radio-live on, for example)"
  else
    say "Radiopaja: on —${parts%,} (change: --radio-recording, --radio-live, --radio-podcasts on|off)"
  fi
}

# 0.38.0: AI search by meaning is never added by itself — not to new installs, not on updates. It is asked only on a
# first install (default no); later it is added with --ai on or removed with --ai off.
choose_ai() {
  cur=$(sed -n 's/^DEPLEX_AI=//p' "$ENV")
  if [ -z "$AI" ] && [ -z "$cur" ]; then
    if [ "$FIRST_INSTALL" = 1 ]; then
      say ""
      say "AI search by meaning (optional): finds films and series from a description, for example"
      say "  \"the film about a lonely robot\". The model runs on this computer only (about 1.5 GB of disk,"
      say "  200-700 MB of memory) and has no internet access: searches and your library stay here."
      ask "Add AI search? yes/no" "no" "--ai on|off"
      case "$REPLY" in y|Y|yes|Yes|YES|k|kyllä) AI=on ;; *) AI=off ;; esac
    else
      AI=off
    fi
  fi
  case "$AI" in
    on) set_env DEPLEX_AI 1 ;;
    off) [ "$cur" != 1 ] || AI_REMOVED=1; set_env DEPLEX_AI 0 ;;
  esac
  if [ "$(sed -n 's/^DEPLEX_AI=//p' "$ENV")" = 1 ]; then
    say "AI search: added (remove: --ai off)"
  else
    say "AI search: not added (add later: --ai on — see Administration → Server settings → AI)"
  fi
}

# 0.42.0: --check: is this computer ready? Changes nothing and downloads nothing. Exit code 1 if something must be fixed.
run_check() {
  FAILS=0
  c_ok() { printf 'OK    %s\n' "$1"; }
  c_warn() { printf 'WARN  %s\n' "$1"; }
  c_fail() { printf 'FAIL  %s\n' "$1"; FAILS=$((FAILS + 1)); }
  say "Deplex check (changes nothing)"
  say ""
  case "$(uname -m)" in x86_64|amd64|aarch64|arm64) c_ok "system: $OS $(uname -m)" ;; *) c_fail "system: $(uname -m) is not supported (amd64 or arm64 only)" ;; esac
  DOCKER_OK=0
  if ! command -v docker >/dev/null 2>&1; then c_fail "Docker is not installed. $DOCKER_HINT"
  elif ! out=$(docker info 2>&1); then
    case "$out" in
      *ermission*) c_fail "Docker refuses this user: sudo usermod -aG docker \$USER, then sign in again" ;;
      *) c_fail "Docker is not running" ;;
    esac
  else
    DOCKER_OK=1; c_ok "Docker is running"
    if docker compose version >/dev/null 2>&1; then c_ok "Docker Compose v2"; else c_fail "Docker Compose v2 is missing (the 'docker compose' command)"; fi
  fi
  if command -v curl >/dev/null 2>&1; then c_ok "curl"; else c_fail "curl is missing"; fi
  mb=""
  if [ -r /proc/meminfo ]; then mb=$(awk '/^MemTotal:/ {print int($2 / 1024)}' /proc/meminfo)
  elif [ "$OS" = Darwin ]; then mb=$(($(sysctl -n hw.memsize 2>/dev/null || echo 0) / 1048576)); fi
  if [ -n "$mb" ] && [ "$mb" -gt 0 ]; then
    if [ "$mb" -lt 1900 ]; then c_warn "memory: $mb MB (2 GB or more is recommended)"; else c_ok "memory: $mb MB"; fi
  fi
  d=$DIR; while [ ! -d "$d" ] && [ "$d" != / ] && [ "$d" != . ]; do d=$(dirname "$d"); done
  free=$(df -Pk "$d" 2>/dev/null | awk 'NR == 2 {print int($4 / 1048576)}')
  if [ -n "$free" ]; then if [ "$free" -lt 10 ]; then c_warn "free disk at $d: $free GB (10 GB or more is recommended)"; else c_ok "free disk at $d: $free GB"; fi; fi

  FIRST=1
  if [ -f "$DIR/.env" ]; then
    FIRST=0
    c_ok "installed already: Deplex $(sed -n 's/^DEPLEX_VERSION=//p' "$DIR/.env") in $DIR; running the installer updates it and keeps the settings"
  elif [ "$DOCKER_OK" = 1 ]; then
    p=$(docker inspect -f '{{index .Config.Labels "com.docker.compose.project.working_dir"}}' deplex 2>/dev/null || true)
    if [ -n "$p" ]; then c_fail "Deplex already runs from $p: use --dir \"$p\""
    elif docker volume inspect deplex_deplex-db >/dev/null 2>&1; then c_fail "data of an earlier installation is still here (volume deplex_deplex-db): use its folder with --dir, or see docs/install.md, Uninstalling"
    else c_ok "no earlier Deplex on this computer"; fi
  fi
  if [ "$FIRST" = 1 ]; then
    n=${PORT:-8080}
    if port_busy "$n"; then c_fail "port $n is in use: choose another with --port"; else c_ok "port $n is free"; fi
    if [ -z "$MEDIA" ]; then c_warn "media folder not given (--media PATH)"; fi
  fi
  old_ifs=$IFS; IFS=,; set -f
  # shellcheck disable=SC2086 # comma-separated list on purpose
  set -- "$MEDIA" $EXTRAS
  IFS=$old_ifs; set +f
  for m in "$@"; do
    m=$(printf '%s' "$m" | sed 's/^ *//; s/ *$//')
    [ -n "$m" ] || continue
    case "$m" in "~"*) m="$HOME${m#\~}" ;; esac
    if [ ! -d "$m" ]; then c_fail "media folder does not exist: $m"
    elif ! ls "$m" >/dev/null 2>&1; then c_fail "media folder cannot be read: $m"
    else
      k=$(find "$m" -mindepth 1 -maxdepth 1 -type d ! -name '.*' ! -name '@*' 2>/dev/null | wc -l | tr -d ' ')
      if [ "$k" = 0 ]; then c_warn "media folder has no subfolders: $m (one per library, such as movies/ and shows/)"; else c_ok "media folder: $m ($k subfolders)"; fi
    fi
  done
  PUB=$(public_ip)
  [ -z "$PUB" ] || [ "$ACCESS" = domain ] || c_warn "this computer has a public address: any open port is open to the internet. Use --access domain, or vpn with a firewall"
  if [ "$PROXY" = edge ] && ! docker inspect deplex-edge >/dev/null 2>&1; then
    for n in 80 443; do if port_busy "$n"; then c_fail "port $n is in use: --proxy edge needs 80 and 443. If another proxy runs here, use --proxy traefik or other"; else c_ok "port $n is free"; fi; done
    c_warn "--proxy edge: the DNS name must point here, and the router must forward 80 and 443 to this computer; this check cannot see that"
  fi
  if [ "$PROXY" = traefik ] && [ "$DOCKER_OK" = 1 ]; then
    if docker network inspect "${TNET:-traefik}" >/dev/null 2>&1; then c_ok "Traefik's network ${TNET:-traefik}"; else c_fail "Docker network '${TNET:-traefik}' not found: give your Traefik's network with --traefik-network"; fi
  fi
  if command -v nvidia-smi >/dev/null 2>&1; then c_ok "NVIDIA GPU found: --add-overlay nvidia can be added"
  elif [ -e /dev/dri/renderD128 ]; then c_ok "GPU found (/dev/dri/renderD128): --add-overlay intel can be added"; fi
  say ""
  if [ "$FAILS" = 0 ]; then say "Ready. Nothing was changed."; exit 0; fi
  say "$FAILS thing(s) to fix first. Nothing was changed."
  exit 1
}

[ "$CHECK" = 0 ] || run_check

say "Deplex installer"
say ""

# 1. Docker
command -v docker >/dev/null 2>&1 || die "Docker is not installed. $DOCKER_HINT"
if ! out=$(docker info 2>&1); then
  case "$out" in
    *ermission*) die "Docker refuses this user. Add it to the docker group (sudo usermod -aG docker \$USER, then sign in again)." ;;
    *) die "Docker is not running. Start it and run this again." ;;
  esac
fi
docker compose version >/dev/null 2>&1 || die "Docker Compose v2 is missing (the 'docker compose' command). $DOCKER_HINT"

# 2. Release and compose.yaml
fetch() { curl -fsSL --retry 3 "$1" -o "$2"; }
sha256() { if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1"; else shasum -a 256 "$1"; fi | awk '{print $1}'; }
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

if [ -n "$COMPOSE_SRC" ]; then
  [ -f "$COMPOSE_SRC" ] || die "no such file: $COMPOSE_SRC"
  cp "$COMPOSE_SRC" "$TMP/compose.yaml"
  [ -n "$VERSION" ] || VERSION=latest
  say "Using $COMPOSE_SRC (version $VERSION)"
else
  command -v curl >/dev/null 2>&1 || die "curl is needed to download Deplex"
  if [ -z "$VERSION" ]; then
    url=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$RELEASES/latest") \
      || die "could not reach GitHub to find the latest release"
    VERSION=${url##*/}
    case "$VERSION" in v*) ;; *) die "could not find the latest release ($url)" ;; esac
  fi
  base="$RELEASES/download/$VERSION"
  fetch "$base/compose.yaml" "$TMP/compose.yaml" || die "could not download compose.yaml for $VERSION"
  fetch "$base/SHA256SUMS" "$TMP/SHA256SUMS" || die "could not download SHA256SUMS for $VERSION"
  want=$(awk '$2 == "compose.yaml" {print $1}' "$TMP/SHA256SUMS")
  [ -n "$want" ] || die "compose.yaml is not listed in the release's SHA256SUMS"
  [ "$(sha256 "$TMP/compose.yaml")" = "$want" ] || die "compose.yaml does not match SHA256SUMS: the download is damaged or altered"
  say "Release $VERSION, compose.yaml checked against SHA256SUMS"
fi
TAG=${VERSION#v}

# 3. Settings
# 0.10.1: an earlier installation's database (the Compose project is "deplex" whatever the folder) would be
# reused with this install's new password, and Deplex would not start. Stop before writing anything.
# Checked before the folder is made; a container from another folder gets its own message below.
if [ ! -f "$DIR/.env" ] && ! docker inspect deplex >/dev/null 2>&1 && docker volume inspect deplex_deplex-db >/dev/null 2>&1; then
  say "An earlier Deplex installation left its data on this computer (Docker volume deplex_deplex-db)."
  say "A new installation would find it with a new password, and Deplex would not start."
  say "  To keep that data: run this script with the folder that has its .env file: --dir FOLDER"
  say "  To start over, delete the old data for good (accounts, profiles, watching history; your media files stay):"
  say "    docker volume rm \$(docker volume ls -q --filter label=com.docker.compose.project=deplex)"
  die "an earlier installation's data is still here; nothing was changed"
fi
mkdir -p "$DIR"
ENV="$DIR/.env"
[ -f "$ENV" ] || FIRST_INSTALL=1
if [ -f "$ENV" ]; then
  old=$(sed -n 's/^DEPLEX_VERSION=//p' "$ENV")
  if [ "$old" = "$TAG" ]; then
    say "Deplex $TAG is already installed in $DIR: making sure it runs"
  else
    say "Updating $DIR from ${old:-?} to $TAG"
    ask "Continue" "yes" "--yes"
    case "$REPLY" in y|Y|yes|Yes|YES|k|kyllä) ;; *) die "cancelled, nothing changed" ;; esac
    [ -z "$old" ] || backup_db "$old"
  fi
  set_env DEPLEX_VERSION "$TAG"
  if [ -n "$PROXY" ]; then
    PUB=$(public_ip)
    [ -n "$DOMAIN" ] || DOMAIN=$(sed -n 's/^DEPLEX_HOST=//p' "$ENV")
    [ "$PROXY" != other ] || [ -n "$PHOST" ] || [ -n "$BIND" ] || PHOST=$(sed -n 's/^DEPLEX_PROXY_HOST=//p' "$ENV")
    choose_proxy
    write_proxy
    say "Reverse proxy: $PROXY for https://$DOMAIN"
  fi
  if [ -n "$ACCESS" ] || [ -n "$BIND" ]; then
    [ -n "$ACCESS" ] || ACCESS=$(sed -n 's/^DEPLEX_ACCESS=//p' "$ENV")
    [ -n "$ACCESS" ] || ACCESS=home
    [ -n "$BIND" ] || { if [ "$ACCESS" = domain ]; then BIND=127.0.0.1; else BIND=0.0.0.0; fi; }
    set_env DEPLEX_ACCESS "$ACCESS"
    set_env DEPLEX_BIND "$BIND"
    [ -z "$VPNNET" ] || set_env DEPLEX_HOME_NETWORKS "$VPNNET"
    # Leaving level 3: the reverse proxy's overlay goes (its containers are removed below as orphans).
    if [ "$ACCESS" != domain ] && grep -q '^DEPLEX_PROXY=.' "$ENV"; then
      set_env DEPLEX_PROXY ""
      ! grep -q '^DEPLEX_PROXY_HOST=' "$ENV" || set_env DEPLEX_PROXY_HOST ""
    fi
    say "Access level: $ACCESS (listening on $BIND)"
  fi
  ACCESS=$(sed -n 's/^DEPLEX_ACCESS=//p' "$ENV"); BIND=$(sed -n 's/^DEPLEX_BIND=//p' "$ENV")
  PROXY=$(sed -n 's/^DEPLEX_PROXY=//p' "$ENV"); DOMAIN=$(sed -n 's/^DEPLEX_HOST=//p' "$ENV")
  TNET=$(sed -n 's/^DEPLEX_TRAEFIK_NETWORK=//p' "$ENV")
  PORT=$(sed -n 's/^DEPLEX_PORT=//p' "$ENV"); PORT=${PORT:-8080}
else
  # Containers named deplex* that belong to another folder would block this one.
  for c in deplex deplex-db deplex-jellyfin; do
    p=$(docker inspect -f '{{index .Config.Labels "com.docker.compose.project.working_dir"}}' "$c" 2>/dev/null || true)
    [ -z "$p" ] || [ "$p" = "$DIR" ] || die "a Deplex container ($c) from $p already runs here. Use that folder (--dir \"$p\"), or stop it first: docker compose --project-directory \"$p\" down"
  done
  choose_access
  if [ -z "$MEDIA" ]; then
    case "$OS" in Darwin) def="$HOME/Movies" ;; *) def="" ;; esac
    ask "Your media folder (with subfolders such as movies/, shows/, music/)" "$def" "--media PATH"
    MEDIA=$REPLY
  fi
  [ -n "$MEDIA" ] || die "no media folder given"
  case "$MEDIA" in "~"*) MEDIA="$HOME${MEDIA#\~}" ;; esac
  [ -d "$MEDIA" ] || die "the media folder does not exist: $MEDIA"
  MEDIA=$(cd "$MEDIA" && pwd)
  if [ "$EXTRAS_SET" = 0 ] && [ "$YES" = 0 ]; then
    ask "Other media folders or disks, e.g. a second drive (optional; up to three, separated by commas)" "" "--media-extra PATH"
    EXTRAS=",$REPLY"
  fi
  [ -n "$PORT" ] || PORT=8080
  if command -v lsof >/dev/null 2>&1 && lsof -nP -iTCP:"$PORT" -sTCP:LISTEN >/dev/null 2>&1; then
    die "port $PORT is in use; choose another with --port"
  fi
  if command -v openssl >/dev/null 2>&1; then PW=$(openssl rand -hex 24); else PW=$(od -An -tx1 -N24 /dev/urandom | tr -d ' \n'); fi
  # compose.yaml limits Jellyfin to 4 CPUs; Docker refuses a limit above what it has (2-CPU VMs, Docker Desktop).
  NCPU=$(docker info --format '{{.NCPU}}' 2>/dev/null || true)
  case "$NCPU" in ''|*[!0-9]*) NCPU="" ;; esac
  TZ_=$(readlink /etc/localtime 2>/dev/null | sed -n 's#.*/zoneinfo/##p')
  [ -n "$TZ_" ] || TZ_=$(cat /etc/timezone 2>/dev/null || echo UTC)
  umask 077
  {
    say "# Deplex settings (written by install.sh). Every variable: docs/configuration.md"
    say "DEPLEX_VERSION=$TAG"
    say "DEPLEX_MEDIA_PATH=$MEDIA"
    say "DEPLEX_PORT=$PORT"
    say "# How Deplex is reached (home, vpn, domain) and the address it listens on. Guide: $GUIDE"
    say "DEPLEX_ACCESS=$ACCESS"
    say "DEPLEX_BIND=$BIND"
    [ -z "$VPNNET" ] || say "DEPLEX_HOME_NETWORKS=$VPNNET"
    say "POSTGRES_PASSWORD=$PW"
    say "TZ=$TZ_"
    [ -z "$NCPU" ] || [ "$NCPU" -ge 4 ] || say "DEPLEX_JELLYFIN_CPUS=$NCPU.0"
    [ -z "${DEPLEX_IMAGE_BASE:-}" ] || say "DEPLEX_IMAGE_BASE=$DEPLEX_IMAGE_BASE"
  } > "$ENV"
  [ -z "$PROXY" ] || write_proxy
  umask 022
  say "Settings written to $ENV"
fi
# 0.10.1: the home network address for the wizard (not with level 3: the address there is the domain).
LAN=""
if [ "$ACCESS" != domain ]; then LAN=$(lan_ip); fi
if [ -n "$LAN" ]; then set_env DEPLEX_LAN_URL "http://$LAN:$PORT"; elif grep -q '^DEPLEX_LAN_URL=' "$ENV"; then set_env DEPLEX_LAN_URL ""; fi
PLACE="<this computer's IP>"
HOMEURL="http://${LAN:-$PLACE}:$PORT"
# 0.9.0: extra media folders or disks → DEPLEX_MEDIA_PATH_2…4 (the first free place; one already there is kept).
add_extras() {
  main=$(sed -n 's/^DEPLEX_MEDIA_PATH=//p' "$ENV")
  old_ifs=$IFS; IFS=,; set -f
  # shellcheck disable=SC2086 # pilkuilla erotettu lista tarkoituksella sanoiksi (set -f estää laajennuksen)
  set -- $EXTRAS
  IFS=$old_ifs; set +f
  for x in "$@"; do
    x=$(printf '%s' "$x" | sed 's/^ *//; s/ *$//')
    [ -n "$x" ] || continue
    case "$x" in "~"*) x="$HOME${x#\~}" ;; esac
    [ -d "$x" ] || die "the extra media folder does not exist: $x"
    x=$(cd "$x" && pwd)
    [ "$x" != "$main" ] || continue
    free=""
    for n in 2 3 4; do
      cur=$(sed -n "s/^DEPLEX_MEDIA_PATH_$n=//p" "$ENV")
      if [ "$cur" = "$x" ]; then free=same; break; fi
      [ -n "$cur" ] || [ -n "$free" ] || free=$n
    done
    [ "$free" != same ] || continue
    [ -n "$free" ] || die "at most three extra media folders (DEPLEX_MEDIA_PATH_2 … _4 are in use in $ENV)"
    set_env "DEPLEX_MEDIA_PATH_$free" "$x"
    say "Extra media folder: $x (seen as /media$free; pick it in Administration → Libraries)"
  done
}
[ -z "$EXTRAS" ] || add_extras
choose_radio
choose_ai
compose_files
# 0.18.0: how and where Deplex was installed, for the update command in Administration → Status → Updates.
set_env DEPLEX_INSTALL_METHOD sh
set_env DEPLEX_INSTALL_DIR "$(cd "$DIR" && pwd)"
[ ! -f "$DIR/compose.yaml" ] || cmp -s "$DIR/compose.yaml" "$TMP/compose.yaml" || cp "$DIR/compose.yaml" "$DIR/compose.yaml.previous"
cp "$TMP/compose.yaml" "$DIR/compose.yaml"
# 0.8.0: the overlays, from the same release and checked the same way.
in_release() {
  if [ -n "$COMPOSE_SRC" ]; then [ -f "$(dirname "$COMPOSE_SRC")/$1" ]; else awk -v f="$1" '$2 == f {ok=1} END {exit !ok}' "$TMP/SHA256SUMS"; fi
}
overlay_file() {
  if [ -n "$COMPOSE_SRC" ]; then
    src="$(dirname "$COMPOSE_SRC")/$1"
    [ -f "$src" ] || die "no such file: $src"
    cp "$src" "$TMP/$1"
  else
    fetch "$base/$1" "$TMP/$1" || die "could not download $1 for $VERSION"
    want=$(awk -v f="$1" '$2 == f {print $1}' "$TMP/SHA256SUMS")
    [ -n "$want" ] || die "$1 is not listed in the release's SHA256SUMS (the bundled reverse proxy needs Deplex 0.8.0 or later)"
    [ "$(sha256 "$TMP/$1")" = "$want" ] || die "$1 does not match SHA256SUMS: the download is damaged or altered"
  fi
  cp "$TMP/$1" "$DIR/$1"
}
# 0.16.0: every overlay in COMPOSE_FILE is refreshed from the release, so it always matches compose.yaml. A file of
# your own (not in the release) is kept as it is.
for x in $(sed -n 's/^COMPOSE_FILE=//p' "$ENV" | tr ':' ' '); do
  [ "$x" != compose.yaml ] || continue
  if in_release "$x"; then
    overlay_file "$x"
  else
    if [ ! -f "$DIR/$x" ]; then
      [ -z "$OV_ADD$OV_DEL" ] || set_env COMPOSE_FILE "$OV_OLD"
      die "COMPOSE_FILE in $ENV lists $x, but there is no such file in $DIR or in release $VERSION"
    fi
    say "Kept your own $x (not part of the release)"
  fi
done
# An added or removed overlay is checked before anything restarts: if it needs settings first, nothing changes.
if [ -n "$OV_ADD$OV_DEL" ] && ! (cd "$DIR" && docker compose config -q); then
  set_env COMPOSE_FILE "$OV_OLD"
  die "the optional parts above need settings first (see the error from Docker Compose and docs/install.md → Optional parts); COMPOSE_FILE is unchanged"
fi

# 4. Start
cd "$DIR"
if [ "$PULL" = 1 ]; then say "Downloading images (about 1 GB the first time)…"; docker compose pull; fi
# --remove-orphans: containers of an overlay no longer in use (e.g. the bundled reverse proxy) are removed.
docker compose up -d --remove-orphans
# 0.38.0: AI removed: the model is deleted too (the core deletes its AI data from the database when it starts).
if [ "$AI_REMOVED" = 1 ]; then
  docker volume rm deplex_deplex-ai-models >/dev/null 2>&1 || true
  say "AI search removed: the model server and the model are gone; Deplex deletes its AI data when it starts."
fi
say ""
say "Waiting for Deplex to start (up to 3 minutes)…"
URL="http://localhost:$PORT"
# With your own Traefik, Deplex has no port on this computer: read its state from Docker instead.
[ "$PROXY" != traefik ] || URL="https://$DOMAIN"
i=0; T=""; ST=""
while [ $i -lt 90 ]; do
  if [ "$PROXY" = traefik ]; then
    T=$(docker logs deplex 2>&1 | sed -n 's/.*Setup token: \([A-Za-z0-9_-]*\).*/\1/p' | tail -1)
    [ -z "$T" ] || { ST='"needsSetup":true'; break; }
    [ "$(docker inspect -f '{{.State.Health.Status}}' deplex 2>/dev/null || true)" != healthy ] || { ST='"needsSetup":false'; break; }
    sleep 2; i=$((i + 1)); continue
  fi
  ST=$(curl -fsS "$URL/api/setup/status" 2>/dev/null || true)
  case "$ST" in
    *'"needsSetup":true'*)
      T=$(docker logs deplex 2>&1 | sed -n 's/.*Setup token: \([A-Za-z0-9_-]*\).*/\1/p' | tail -1)
      [ -z "$T" ] || break ;;
    *'"needsSetup":false'*) break ;;
  esac
  sleep 2; i=$((i + 1))
done

open_url() {
  [ "$BROWSER" = 1 ] || return 0
  if command -v open >/dev/null 2>&1 && [ "$OS" = Darwin ]; then open "$1"
  elif command -v xdg-open >/dev/null 2>&1; then xdg-open "$1" >/dev/null 2>&1 || true
  fi
}
say ""
if [ -n "$T" ]; then
  copied=""
  if command -v pbcopy >/dev/null 2>&1; then printf '%s' "$T" | pbcopy && copied=1
  elif command -v wl-copy >/dev/null 2>&1; then printf '%s' "$T" | wl-copy && copied=1
  elif command -v xclip >/dev/null 2>&1; then printf '%s' "$T" | xclip -selection clipboard && copied=1
  fi
  say "Deplex $TAG is running. Finish the setup in your browser:"
  say ""
  say "  $URL/setup"
  [ -z "$DOMAIN" ] || say "  https://$DOMAIN/setup   (from other computers, once your address works)"
  say ""
  say "Setup token (asked on the first screen): $T"
  [ -z "$copied" ] || say "The token is on your clipboard."
  open_url "$URL/setup"
elif case "$ST" in *'"needsSetup":false'*) true ;; *) false ;; esac; then
  say "Deplex $TAG is running at $URL (setup was already done)."
  open_url "$URL"
else
  say "Deplex did not answer yet. State and the latest log lines:"
  docker compose ps
  docker logs --tail 30 deplex 2>&1 || true
  exit 1
fi
say ""
case "$ACCESS:$PROXY" in
  domain:edge)
    say "Your address: https://$DOMAIN    Bundled reverse proxy: Traefik (deplex-edge) and CrowdSec (deplex-crowdsec)."
    say "For the certificate, two things must be ready:"
    say "  - the domain's DNS (an A record) points to your home connection's public address;"
    if grep -q '^DEPLEX_EDGE_CHALLENGE=tls' "$ENV"; then
      say "  - the proxy at $(sed -n 's/^DEPLEX_EDGE_PROXY_PROTOCOL=//p' "$ENV") passes $DOMAIN on port 443 to this computer, encrypted and with the PROXY protocol."
    else
      say "  - your router forwards ports 80 and 443 (only those, never $PORT) to this computer."
    fi
    WAIT=${DEPLEX_EDGE_WAIT:-120}
    case "$WAIT" in ''|*[!0-9]*) WAIT=120 ;; esac
    if [ "$WAIT" -gt 0 ]; then
      say "Checking https://$DOMAIN (up to $WAIT seconds)…"
      j=0; okhttps=""
      while [ $((j * 5)) -lt "$WAIT" ]; do
        if curl -fsS -o /dev/null --max-time 5 --resolve "$DOMAIN:443:127.0.0.1" "https://$DOMAIN/healthz" 2>/dev/null; then okhttps=1; break; fi
        sleep 5; j=$((j + 1))
      done
      if [ -n "$okhttps" ]; then
        say "https://$DOMAIN works with a trusted certificate."
      else
        say "No trusted certificate yet. Let's Encrypt retries by itself; Administration → Status shows the state."
        say "Most often the DNS or the port forwarding is not ready, or your connection has no public address (CGNAT)."
        docker logs deplex-edge 2>&1 | grep -iE 'acme|certificate' | tail -3 || true
      fi
    fi
    if [ "$BIND" = 0.0.0.0 ]; then say "At home Deplex also answers at http://<this computer's IP>:$PORT."; fi
    say "Guide: $GUIDE#level-3-your-own-domain" ;;
  domain:traefik)
    say "Deplex is connected to your Traefik (network $TNET) at https://$DOMAIN; it has no port of its own."
    say "Guide: $GUIDE#traefik" ;;
  domain:*)
    PHOST=$(sed -n 's/^DEPLEX_PROXY_HOST=//p' "$ENV")
    if [ "$PHOST" = gateway ] || [ -z "$PHOST" ]; then
      say "Deplex listens only on this computer ($BIND:$PORT). Point your reverse proxy at http://127.0.0.1:$PORT,"
      say "for example in Caddy:"
      up=127.0.0.1
    else
      say "Deplex listens at $BIND:$PORT and believes the client address only from $PHOST. Let only $PHOST reach"
      say "port $PORT (a firewall rule), and point your reverse proxy at http://<this computer's IP>:$PORT, e.g. in Caddy:"
      up=$(lan_ip); [ -n "$up" ] || up="<this computer's IP>"
    fi
    say ""
    say "  ${DOMAIN:-media.example.org} {"
    say "      reverse_proxy $up:$PORT {"
    say "          header_up X-Real-Ip {client_ip}"
    say "      }"
    say "  }"
    say ""
    say "Then set the address in the setup wizard. Guide (internal-only names, certificates, a proxy in front of"
    say "another proxy, CrowdSec): $GUIDE#your-own-reverse-proxy" ;;
  vpn:*)
    say "At home: $HOMEURL    On your VPN: http://<this computer's VPN address>:$PORT"
    say "VPN guide: $GUIDE#level-2-vpn" ;;
  *)
    say "Other devices at home: $HOMEURL"
    say "Never forward port $PORT to the internet. Away from home: $GUIDE" ;;
esac
say "Folder: $DIR    Update later: run this script again.    Stop: cd \"$DIR\" && docker compose stop"
