# syntax=docker/dockerfile:1.7
#
# deplex-teksti: subtitles and audio-format fix for live TV from a network tuner (VBox, HDHomeRun HTTP).
# Jellyfin passes only one video and one audio track of a live broadcast, so DVB subtitles never reach
# the player. This small server reads a channel from the tuner, burns the DVB subtitles into the picture
# with ffmpeg and serves the result as an MPEG-TS stream that Jellyfin sees as an ordinary channel.
# See docs/live-tv.md ("Subtitles for antenna channels").
#
# Build from the repository root:  docker build -f deploy/teksti/Dockerfile -t deplex-teksti .
#
# The base is the Jellyfin image: it ships jellyfin-ffmpeg with the GPU filters (yadif_cuda, overlay_cuda,
# h264_nvenc). Keep JELLYFIN_IMAGE in step with the Jellyfin version in deploy/compose.yaml.

ARG RUST_IMAGE=rust:1-bookworm
ARG JELLYFIN_IMAGE=jellyfin/jellyfin:12.4.20261026-211555

FROM ${RUST_IMAGE} AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
ENV SQLX_OFFLINE=true
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p deplex-teksti --bin deplex-teksti \
 && install -m 0755 target/release/deplex-teksti /deplex-teksti

FROM ${JELLYFIN_IMAGE}
COPY --from=build --chmod=0755 /deplex-teksti /usr/local/bin/deplex-teksti
# The Jellyfin image's jemalloc preload and health check do not belong to this service.
ENV LD_PRELOAD=
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD ["curl", "-fsS", "-o", "/dev/null", "http://localhost:8099/terve"]
USER 10005:10005
EXPOSE 8099
ENTRYPOINT ["/usr/local/bin/deplex-teksti"]
