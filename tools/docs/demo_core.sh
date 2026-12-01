#!/bin/sh
# Starts the core against the demo Jellyfin (tools/docs/demo_jellyfin.py) for README screenshots:
# local accounts only (no OIDC), English UI, fresh data directory so the setup wizard is shown.
# Needs a local PostgreSQL (DB_HOST/DB_PORT/DB_NAME/DB_USER below) and a built core and web UI:
#   SQLX_OFFLINE=true cargo build -p core-api --bin deplex && (cd web && npm ci && npm run build)
set -e
cd "$(dirname "$0")/../.."
DATA=${DEMO_DATA:-/tmp/deplex-demo-data}
mkdir -p "$DATA"
export DEPLEX_DEV=1 DEPLEX_LOG_FORMAT=text DEPLEX_LOG=${DEPLEX_LOG:-info,sqlx=warn}
export DEPLEX_PUBLIC_URL=http://localhost:8080 DEPLEX_LISTEN=127.0.0.1:8080 DEPLEX_LANG=en
export DEPLEX_STATIC_DIR=$PWD/web/build DEPLEX_DATA_DIR=$DATA
export DEPLEX_DB_HOST=${DB_HOST:-127.0.0.1} DEPLEX_DB_PORT=${DB_PORT:-5433} DEPLEX_DB_NAME=${DB_NAME:-deplexdemo}
export DEPLEX_DB_USER=${DB_USER:-deplex} DEPLEX_DB_PASSWORD=${DB_PASSWORD:-demo}
export DEPLEX_JELLYFIN_URL=http://127.0.0.1:${JF_PORT:-9200}
export DEPLEX_JELLYFIN_LIBRARIES="Movies|movies|/media/movies;Shows|tvshows|/media/shows;Music|music|/media/music"
export DEPLEX_HOME_NETWORKS=127.0.0.0/8
exec "${DEPLEX_BIN:-target/debug/deplex}"
