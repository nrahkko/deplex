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
#   --port N           web port (default 8080)
#   --version vX.Y.Z   a specific release instead of the latest
#   --yes              no questions (needs --media on a first install)
#   --no-browser       do not open the browser
#   --no-pull          use images already on this machine
#   --compose FILE     use a local compose.yaml instead of downloading (testing, offline)
#   --access LEVEL     home, vpn or domain (asked on a first install; given on an update, it changes the level)
#   --bind ADDR        the address Deplex listens on (default 0.0.0.0; 127.0.0.1 with --access domain)
#   --vpn-network CIDR VPN addresses that count as home (with --access vpn; default 100.64.0.0/10)
set -eu

REPO="${DEPLEX_REPO:-nrahkko/deplex}"
RELEASES="${DEPLEX_RELEASES_URL:-https://github.com/$REPO/releases}"
DIR="${DEPLEX_DIR:-$HOME/deplex}"
MEDIA=""; PORT=""; VERSION=""; YES=0; BROWSER=1; PULL=1; COMPOSE_SRC=""; ACCESS=""; BIND=""; VPNNET=""
GUIDE="https://github.com/$REPO/blob/main/docs/remote-access.md"

say() { printf '%s\n' "$*"; }
die() { printf '\nError: %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
  case "$1" in
    --dir) DIR=$2; shift 2 ;;
    --media) MEDIA=$2; shift 2 ;;
    --port) PORT=$2; shift 2 ;;
    --version) VERSION=$2; shift 2 ;;
    --yes|-y) YES=1; shift ;;
    --no-browser) BROWSER=0; shift ;;
    --no-pull) PULL=0; shift ;;
    --compose) COMPOSE_SRC=$2; shift 2 ;;
    --access) ACCESS=$2; shift 2 ;;
    --bind) BIND=$2; shift 2 ;;
    --vpn-network) VPNNET=$2; shift 2 ;;
    -h|--help) sed -n '2,34p' "$0" 2>/dev/null || true; exit 0 ;;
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
case "$VPNNET" in *[!0-9a-fA-F.:/,]*) die "--vpn-network is a network such as 100.64.0.0/10" ;; esac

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
    say "  3  At your own address such as https://media.example.org, behind a reverse proxy"
    ask "Choose 1, 2 or 3" "$def" "--access home|vpn|domain"
    case "$REPLY" in 1|home) ACCESS=home ;; 2|vpn) ACCESS=vpn ;; 3|domain) ACCESS=domain ;; *) die "choose 1, 2 or 3" ;; esac
  fi
  if [ -z "$BIND" ]; then if [ "$ACCESS" = domain ]; then BIND=127.0.0.1; else BIND=0.0.0.0; fi; fi
  if [ "$ACCESS" = vpn ] && [ -z "$VPNNET" ]; then
    say "Networks that count as home (full quality, home-only links): your VPN, and comma separated your home"
    say "network too, e.g. 192.168.1.0/24,100.64.0.0/10. Tailscale, Headscale and NetBird use 100.64.0.0/10."
    ask "Home networks (- to skip)" "100.64.0.0/10" "--vpn-network CIDR"
    case "$REPLY" in -) VPNNET="" ;; *[!0-9a-fA-F.:/,]*) die "not a network: $REPLY" ;; *) VPNNET=$REPLY ;; esac
  fi
  say ""
}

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
mkdir -p "$DIR"
ENV="$DIR/.env"
if [ -f "$ENV" ]; then
  old=$(sed -n 's/^DEPLEX_VERSION=//p' "$ENV")
  if [ "$old" = "$TAG" ]; then
    say "Deplex $TAG is already installed in $DIR: making sure it runs"
  else
    say "Updating $DIR from ${old:-?} to $TAG"
    ask "Continue" "yes" "--yes"
    case "$REPLY" in y|Y|yes|Yes|YES|k|kyllä) ;; *) die "cancelled, nothing changed" ;; esac
  fi
  set_env DEPLEX_VERSION "$TAG"
  if [ -n "$ACCESS" ] || [ -n "$BIND" ]; then
    [ -n "$ACCESS" ] || ACCESS=$(sed -n 's/^DEPLEX_ACCESS=//p' "$ENV")
    [ -n "$ACCESS" ] || ACCESS=home
    [ -n "$BIND" ] || { if [ "$ACCESS" = domain ]; then BIND=127.0.0.1; else BIND=0.0.0.0; fi; }
    set_env DEPLEX_ACCESS "$ACCESS"
    set_env DEPLEX_BIND "$BIND"
    [ -z "$VPNNET" ] || set_env DEPLEX_HOME_NETWORKS "$VPNNET"
    say "Access level: $ACCESS (listening on $BIND)"
  fi
  ACCESS=$(sed -n 's/^DEPLEX_ACCESS=//p' "$ENV"); BIND=$(sed -n 's/^DEPLEX_BIND=//p' "$ENV")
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
  umask 022
  say "Settings written to $ENV"
fi
[ ! -f "$DIR/compose.yaml" ] || cmp -s "$DIR/compose.yaml" "$TMP/compose.yaml" || cp "$DIR/compose.yaml" "$DIR/compose.yaml.previous"
cp "$TMP/compose.yaml" "$DIR/compose.yaml"

# 4. Start
cd "$DIR"
if [ "$PULL" = 1 ]; then say "Downloading images (about 1 GB the first time)…"; docker compose pull; fi
docker compose up -d
say ""
say "Waiting for Deplex to start (up to 3 minutes)…"
URL="http://localhost:$PORT"
i=0; T=""; ST=""
while [ $i -lt 90 ]; do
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
case "$ACCESS" in
  domain)
    say "Deplex listens only on this computer ($BIND:$PORT). Point your reverse proxy at http://127.0.0.1:$PORT"
    say "and read the guide (https, CrowdSec, port forwarding, sign-in): $GUIDE#level-3-your-own-domain" ;;
  vpn)
    say "At home: http://<this computer's IP>:$PORT    On your VPN: http://<this computer's VPN address>:$PORT"
    say "VPN guide: $GUIDE#level-2-vpn" ;;
  *)
    say "Other devices at home: http://<this computer's IP>:$PORT"
    say "Never forward port $PORT to the internet. Away from home: $GUIDE" ;;
esac
say "Folder: $DIR    Update later: run this script again.    Stop: cd \"$DIR\" && docker compose stop"
