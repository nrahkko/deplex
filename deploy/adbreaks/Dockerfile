# deplex-adbreaks: finds commercial breaks in finished recordings with comskip (Debian package) and writes
# .edl files that the players offer to skip. Runs without network access (network_mode: none in the overlay).
ARG BASE=debian:bookworm-slim
FROM ${BASE}
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends comskip \
 && rm -rf /var/lib/apt/lists/* \
 && mkdir -p /mainokset \
 && chown 10004:10001 /mainokset \
 && chmod 2775 /mainokset
COPY --chmod=0644 comskip.ini /etc/mainos/comskip.ini
COPY --chmod=0755 mainos.sh /usr/local/bin/mainos.sh
COPY --chmod=0644 logokatkot.awk /usr/local/lib/mainos/logokatkot.awk
# User 10004, group 10001 (the core's group): the core reads the results from the shared volume.
USER 10004:10001
ENTRYPOINT ["/usr/local/bin/mainos.sh"]
