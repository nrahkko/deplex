# Deplex edge: Traefik with the CrowdSec bouncer plugin built in (0.8.0, the bundled reverse proxy in
# deploy/compose.edge.yaml). The plugin is copied in at build time as a local plugin, so Traefik never downloads it
# when it starts: a failed download would otherwise disable the plugin and leave the edge without CrowdSec.
#
# Versions are pinned; update them together with each Deplex release.
FROM alpine:3.22 AS plugin
ARG BOUNCER_VERSION=v1.8.5
ARG BOUNCER_COMMIT=b520a677295f91e132c537ed3fad551465acebe0
RUN apk add --no-cache git \
 && git clone --depth 1 --branch "$BOUNCER_VERSION" https://github.com/maxlerebourg/crowdsec-bouncer-traefik-plugin /src \
 && [ "$(git -C /src rev-parse HEAD)" = "$BOUNCER_COMMIT" ] \
 && rm -rf /src/.git /src/.github /src/examples /src/tests

FROM traefik:v3.7.23
COPY --from=plugin /src /plugins-local/src/github.com/maxlerebourg/crowdsec-bouncer-traefik-plugin
COPY deplex.yml /etc/traefik/dynamic/deplex.yml
# Certificates (/data) and the access log for CrowdSec (/logs) belong to the unprivileged user.
RUN mkdir -p /data /logs && chown 10002:10002 /data /logs
WORKDIR /
USER 10002:10002
