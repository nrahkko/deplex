# deplex-adbreaks: mainoskatkojen tunnistus tallenteista (beta.46, päätös 7.11.2026, P-MAINOS A).
# Debianin virallinen comskip-paketti + kääre mainos.sh. Ei verkkoa ajon aikana (network_mode: none).
# Rakennetaan palvelimella: deploy/mainos/asenna_qnap.sh kiinnittää pohjakuvan tiivisteellä (POHJA).
ARG POHJA=debian:bookworm-slim
FROM ${POHJA}
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends comskip \
 && rm -rf /var/lib/apt/lists/*
# Oikeudet COPY:ssa (palvelimen ytimessä ei ole fchmodat2-kutsua, 19.10.2026).
COPY --chmod=0644 comskip.ini /etc/mainos/comskip.ini
COPY --chmod=0755 mainos.sh /usr/local/bin/mainos.sh
COPY --chmod=0644 logokatkot.awk /usr/local/lib/mainos/logokatkot.awk
ENV TZ=Europe/Helsinki
# Käyttäjä 10004, ryhmä 10001 (ytimen ryhmä): ydin lukee tulokset.
USER 10004:10001
ENTRYPOINT ["/usr/local/bin/mainos.sh"]
