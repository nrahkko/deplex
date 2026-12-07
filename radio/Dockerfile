# syntax=docker/dockerfile:1
# deplex-radio: Radiopaja behind the Deplex core (live radio, guide, podcasts and, optionally, recording wished songs
# from the channels). Only the core talks to it, over its own internal network and with a key file.
# No internet download add-on in this image. Build from this folder:  docker build -t deplex-radio radio
ARG PYTHON=python:3.12-slim-bookworm
FROM ${PYTHON}
# ffmpeg: decoding and cutting the streams. tzdata: the guide's day changes in local time (TZ).
RUN apt-get update \
 && apt-get install -y --no-install-recommends ffmpeg tzdata ca-certificates \
 && rm -rf /var/lib/apt/lists/*
COPY requirements.txt /tmp/req/requirements.txt
# Runtime packages only: the test tools are left out.
RUN grep -v -E '^(pytest|httpx2)==' /tmp/req/requirements.txt > /tmp/req/ajo.txt \
 && pip install --no-cache-dir -r /tmp/req/ajo.txt \
 && rm -rf /tmp/req
COPY radiopaja /app/radiopaja
# Named volumes take the owner of these folders on first use: the service runs as 10006 and can write them.
RUN mkdir -p /data /kirjasto /podcastit && chown 10006:10006 /data /kirjasto /podcastit
ENV PYTHONPATH=/app PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 HOME=/tmp XDG_CACHE_HOME=/tmp/cache \
    RADIOPAJA_ENGINE=1 RADIOPAJA_UI=0 RADIOPAJA_HOST=0.0.0.0 RADIOPAJA_PORT=8790 \
    RADIOPAJA_DATA=/data RADIOPAJA_CONFIG=/data/config.json RADIOPAJA_LIBRARY=/kirjasto RADIOPAJA_PODCASTS=/podcastit
WORKDIR /tmp
USER 10006:10006
EXPOSE 8790
HEALTHCHECK --interval=60s --timeout=5s --start-period=20s \
  CMD ["python", "-c", "import urllib.request,sys; sys.exit(0 if urllib.request.urlopen('http://127.0.0.1:8790/api/health', timeout=4).status == 200 else 1)"]
# The key comes from the stack (DEPLEX_RADIO_KEY, same as the core's). Radiopaja reads it from a file only: the
# entrypoint writes it to the container's private tmpfs and starts the service without it in the environment.
ENV RADIOPAJA_API_KEY_FILE=/tmp/radiopaja.key
# 0.20.1: umask 077 only for the key file (a subshell). The service itself runs with umask 022: the media engine reads
# the library as another user, and files created with 077 (600) could not be read (no duration, no playback).
ENTRYPOINT ["/bin/sh", "-c", "(umask 077 && printf '%s' \"${DEPLEX_RADIO_KEY:?DEPLEX_RADIO_KEY missing}\" > /tmp/radiopaja.key) && unset DEPLEX_RADIO_KEY && umask 022 && exec python -m radiopaja.main"]
