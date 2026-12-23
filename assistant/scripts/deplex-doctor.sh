#!/bin/sh
# Deplex doctor: a report of a Deplex installation for troubleshooting (macOS and Linux). It only reads.
#
#   sh deplex-doctor.sh [--dir FOLDER]     # the installation folder, default ~/deplex
#
# Left out or hidden: passwords, keys and tokens, names of people, devices, libraries and titles, e-mail and IP
# addresses, domains and file paths of media. Read the report before you share it.
set -u
DIR="${DEPLEX_DIR:-$HOME/deplex}"
while [ $# -gt 0 ]; do
  case "$1" in
    --dir) [ $# -gt 1 ] || { echo "--dir needs a folder" >&2; exit 2; }; DIR=$2; shift 2 ;;
    -h|--help) sed -n '2,8p' "$0"; exit 0 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
ENV="$DIR/.env"
val() { [ -r "$ENV" ] && sed -n "s/^$1=//p" "$ENV" | tail -1 | sed "s/^['\"]//; s/['\"]\$//"; }
set_or_not() { if [ -n "$(val "$1")" ]; then echo set; else echo "not set"; fi; }
# Hides secrets, names, addresses and paths from log lines.
mask() {
  sed -E \
    -e 's/"(nimi|name|kirjasto|profiili|tili|tiedosto|kanava|sarja|laite|palvelin|osoitteelta|tallenne|kohde|vertainen|kayttaja|vanha|otsikko|title|user)":("([^"\\]|\\.)*"|[^,}]*)/"\1":"<name>"/g' \
    -e 's/(([Aa][Pp][Ii][_-]?[Kk][Ee][Yy]|[Tt]oken|TOKEN|[Pp]assword|PASSWORD|[Ss]ecret|SECRET|[Ss]ig|[Aa]uthorization)"?[=: ]+"?)[^ ",;&}]+/\1***/g' \
    -e 's/([Bb]earer|[Bb]asic) +[A-Za-z0-9._~+\/=-]{8,}/\1 ***/g' \
    -e 's#(https?|wss?)://[^ "\\]+#<url>#g' \
    -e 's#/[^"]*\.(mkv|mp4|m4v|avi|ts|mov|webm|mp3|flac|m4a|ogg|opus|srt|ass|vtt|nfo|jpe?g|png)#<file>#g' \
    -e 's/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}/<email>/g' \
    -e 's/[0-9a-f]{8}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{12}/<id>/g' \
    -e 's/([0-9]{1,3}\.){3}[0-9]{1,3}/<ip>/g' | cut -c1-600
}

echo "# Deplex doctor report"
echo
echo "## Computer"
echo "system: $(uname -s) $(uname -m)"
[ -r /etc/os-release ] && echo "distribution: $(sed -n 's/^PRETTY_NAME=//p' /etc/os-release | tr -d '"')"
[ -r /proc/meminfo ] && awk '/^MemTotal:/ {t = $2} /^MemAvailable:/ {a = $2} END {printf "memory: %d MB, free %d MB\n", t / 1024, a / 1024}' /proc/meminfo
[ -r /proc/loadavg ] && echo "load: $(cut -d' ' -f1-3 /proc/loadavg)"
command -v nvidia-smi >/dev/null 2>&1 && echo "gpu: NVIDIA"
[ -e /dev/dri/renderD128 ] && echo "gpu: /dev/dri/renderD128"
if ! command -v docker >/dev/null 2>&1; then echo "docker: NOT INSTALLED"; exit 0; fi
if ! docker info >/dev/null 2>&1; then echo "docker: NOT RUNNING, or this user may not use it"; exit 0; fi
echo "docker: $(docker version --format '{{.Server.Version}}' 2>/dev/null), compose $(docker compose version --short 2>/dev/null)"

echo
echo "## Installation"
if [ ! -r "$ENV" ]; then
  echo "no readable .env in the folder (use --dir FOLDER)"
  p=$(docker inspect -f '{{index .Config.Labels "com.docker.compose.project.working_dir"}}' deplex 2>/dev/null)
  [ -n "$p" ] && [ "$p" != "$DIR" ] && echo "a Deplex container was started from another folder; run this again with --dir \"$p\""
else
  for k in DEPLEX_VERSION DEPLEX_ACCESS DEPLEX_BIND DEPLEX_PORT DEPLEX_PROXY DEPLEX_INSTALL_METHOD COMPOSE_FILE DEPLEX_HWACCEL DEPLEX_RADIO DEPLEX_AI; do
    v=$(val "$k"); [ -n "$v" ] && echo "$k: $v"
  done
  for k in DEPLEX_HOST DEPLEX_PUBLIC_URL DEPLEX_PROXY_HOST DEPLEX_HOME_NETWORKS DEPLEX_LIVETV_TUNERS; do echo "$k: $(set_or_not "$k")"; done
  n=1
  for k in DEPLEX_MEDIA_PATH DEPLEX_MEDIA_PATH_2 DEPLEX_MEDIA_PATH_3 DEPLEX_MEDIA_PATH_4; do
    v=$(val "$k"); [ -n "$v" ] || continue
    if [ ! -d "$v" ]; then echo "media folder $n: MISSING (is the disk or network share mounted?)"
    elif ! ls "$v" >/dev/null 2>&1; then echo "media folder $n: CANNOT BE READ by this user"
    else echo "media folder $n: ok, $(find "$v" -mindepth 1 -maxdepth 1 -type d 2>/dev/null | wc -l | tr -d ' ') subfolders"; fi
    n=$((n + 1))
  done
  b=$(find "$DIR/backups" -name 'deplex-db-*.dump' 2>/dev/null | wc -l | tr -d ' ')
  echo "database backups made by the installer: $b"
fi
df -Pk "$DIR" 2>/dev/null | awk 'NR == 2 {printf "disk of the folder: %d GB free, %s used\n", $4 / 1048576, $5}'
r=$(docker info --format '{{.DockerRootDir}}' 2>/dev/null)
[ -n "$r" ] && df -Pk "$r" 2>/dev/null | awk 'NR == 2 {printf "disk of Docker: %d GB free, %s used\n", $4 / 1048576, $5}'

echo
echo "## Containers"
ids=$(docker ps -aq --filter label=com.docker.compose.project=deplex 2>/dev/null)
[ -n "$ids" ] || ids=$(docker ps -aq --filter name=deplex 2>/dev/null)
if [ -z "$ids" ]; then echo "NONE"; else
  # shellcheck disable=SC2086 # one container id per word
  docker inspect -f '{{.Name}} | {{.Config.Image}} | {{.State.Status}}{{if .State.Health}} ({{.State.Health.Status}}){{end}} | restarts {{.RestartCount}} | exit {{.State.ExitCode}}{{if .State.OOMKilled}} | OUT OF MEMORY{{end}}' $ids | sed 's#^/##' | sort
fi

echo
echo "## Web page"
port=$(val DEPLEX_PORT); port=${port:-8080}
if command -v curl >/dev/null 2>&1; then
  c=$(curl -s -o /dev/null -m 8 -w '%{http_code}' "http://127.0.0.1:$port/healthz" 2>/dev/null)
  if [ "$c" = 200 ]; then echo "answers on port $port"; else echo "NO ANSWER on port $port (code $c; expected when Deplex is behind your own Traefik)"; fi
  l=$(curl -fsSLI -m 10 -o /dev/null -w '%{url_effective}' https://github.com/nrahkko/deplex/releases/latest 2>/dev/null)
  case "$l" in */v*) echo "newest release: ${l##*/v}" ;; *) echo "newest release: could not ask github.com" ;; esac
fi

echo
echo "## Latest warnings and errors of Deplex (names, addresses and secrets hidden)"
x=$(docker logs --tail 3000 deplex 2>&1 | grep -E '"level":"(WARN|ERROR)"|panicked|^Error' | grep -vi 'setup token' | tail -25 | mask)
if [ -n "$x" ]; then printf '%s\n' "$x"; else echo "none"; fi
echo
echo "Not included: Jellyfin's log, because it holds titles and user names. See it in Administration -> Status -> Log."
