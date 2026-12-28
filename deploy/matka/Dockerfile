# syntax=docker/dockerfile:1.7
#
# deplex-matka: travel versions for offline viewing (iPhone, Sailfish, the desktop app). A travel version is an
# MP4 that every phone plays: the picture is copied when it already is H.264 or HEVC (most films), otherwise
# converted to H.264; the sound is AAC stereo. The core writes a request into the shared travel folder; this
# container makes the file with ffmpeg and writes the result back. It has no network and sees the libraries
# read-only. See docs/offline.md.
#
# Build from the repository root:  docker build -f deploy/matka/Dockerfile -t deplex-matka .
#
# The base is the Jellyfin image: it ships jellyfin-ffmpeg with NVENC and VA-API. Keep JELLYFIN_IMAGE in step
# with the Jellyfin version in deploy/compose.yaml.

ARG RUST_IMAGE=rust:1-bookworm
ARG JELLYFIN_IMAGE=jellyfin/jellyfin:12.4.20261026-211555

FROM ${RUST_IMAGE} AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
ENV SQLX_OFFLINE=true
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p deplex-matka --bin deplex-matka \
 && install -m 0755 target/release/deplex-matka /deplex-matka

FROM ${JELLYFIN_IMAGE}
COPY --from=build --chmod=0755 /deplex-matka /usr/local/bin/deplex-matka
# Owner of a new travel volume (Docker copies it from the image), the same as in the core image. Docker does the same
# for an empty recordings volume, which this container mounts read-only. The Jellyfin image has no /recordings, so the
# volume belonged to root, and Jellyfin (user 10002) could not write recordings to it.
RUN mkdir -p /matka /recordings && chown 10001:10001 /matka && chmod 0750 /matka && chown 10002:10002 /recordings
# The Jellyfin image's jemalloc preload and health check do not belong to this service.
ENV LD_PRELOAD= \
    MATKA_FFMPEG=/usr/lib/jellyfin-ffmpeg/ffmpeg \
    MATKA_KANSIO=/matka
HEALTHCHECK --interval=60s --timeout=5s --start-period=30s --retries=3 \
  CMD ["/usr/local/bin/deplex-matka", "terve"]
USER 10001:10001
ENTRYPOINT ["/usr/local/bin/deplex-matka"]
