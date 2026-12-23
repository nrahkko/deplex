# syntax=docker/dockerfile:1.7
#
# Deplex core image: Rust core + SvelteKit web UI on a distroless base (no shell, no package manager).
#
#   docker build -t deplex .
#
# The image runs as uid 10001 with a read-only root filesystem (see deploy/compose.yaml). Writable paths
# are named volumes: /data (generated secrets, setup token) and /livetv-epg (own-channel guide hand-off).

ARG NODE_IMAGE=node:22-bookworm-slim
ARG RUST_IMAGE=rust:1-bookworm
ARG RUNTIME_IMAGE=gcr.io/distroless/cc-debian12

# ---------------------------------------------------------------- web UI
FROM ${NODE_IMAGE} AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./
RUN npm run build && test -f build/index.html

# ---------------------------------------------------------------- core
FROM ${RUST_IMAGE} AS core
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
# 0.29.0: the changelog and release notes are compiled into the core (update notices in the apps).
COPY CHANGELOG.md ./
COPY docs/releases.json ./docs/
# 0.42.0: the documentation for the assistant connection (search_docs) is compiled in too.
COPY docs/*.md ./docs/
COPY assistant/references ./assistant/references
COPY crates ./crates
# Queries are checked at compile time against the cached schema in crates/core-api/.sqlx (no database needed).
ENV SQLX_OFFLINE=true
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p core-api --bin deplex \
 && install -m 0755 target/release/deplex /deplex
# Writable directories with the right owner: Docker copies ownership into a new named volume.
RUN mkdir -p /out/data /out/livetv-epg /out/matka \
 && chown 10001:10001 /out/data /out/livetv-epg /out/matka \
 && chmod 0750 /out/matka \
 && chmod 0700 /out/data \
 && chmod 2775 /out/livetv-epg \
 && printf 'hosts: files dns\n' > /out/nsswitch.conf

# ---------------------------------------------------------------- runtime
FROM ${RUNTIME_IMAGE}
COPY --from=core /deplex /deplex
COPY --from=web /src/web/build /app/web
# Lightweight Samsung Tizen UI: the packaged app fetches its newest version from /kevyt/ (tizen/LUEMINUT.md).
COPY tizen/js/app.js tizen/css/app.css /app/web/kevyt/
COPY crates/core-api/assets/epg_hakemisto.tsv /app/epg_hakemisto.tsv
# /etc/hosts before DNS, so extra_hosts entries win.
COPY --from=core /out/nsswitch.conf /etc/nsswitch.conf
# COPY resets the mode, so set it explicitly: /data private, /livetv-epg group-writable (deplex-epg runs as 10003:10001).
COPY --from=core --chown=10001:10001 --chmod=0700 /out/data /data
COPY --from=core --chown=10001:10001 --chmod=2775 /out/livetv-epg /livetv-epg
# 0.28.0: travel versions, shared with deplex-matka (same uid).
COPY --from=core --chown=10001:10001 --chmod=0750 /out/matka /matka

# 0.35.1 MALLOC_ARENA_MAX: glibc keeps a malloc arena per worker thread; with two the core holds ~12 MB less
# after load at the same CPU use (measured with tools/testi/kuorma.py).
ENV DEPLEX_STATIC_DIR=/app/web \
    DEPLEX_LISTEN=0.0.0.0:8080 \
    DEPLEX_DATA_DIR=/data \
    SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt \
    MALLOC_ARENA_MAX=2

USER 10001:10001
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 CMD ["/deplex", "healthcheck"]
ENTRYPOINT ["/deplex"]

LABEL org.opencontainers.image.title="deplex" \
      org.opencontainers.image.description="Deplex: self-hosted family media server on top of Jellyfin (accounts, profiles, PIN, UI)" \
      org.opencontainers.image.licenses="AGPL-3.0-only"
