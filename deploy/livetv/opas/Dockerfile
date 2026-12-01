# media-opas: ohjelmaopas Jellyfinille (päätös 19.10.2026: tv_grab_fi, lähde telkku.com).
#
# Perl-kirjastot Debian 13:n paketista xmltv-util 1.4.0-1. Itse hakija (tv_grab_fi) on
# XMLTV:n päähaarasta, koska paketin telkku-lähde käyttää vanhentunutta rajapintaa:
# ks. tv_grab_fi/SOURCE.md. Rakennus: GitHub Actions (ghcr.io/<owner>/deplex-epg-fi); POHJA-argumentilla
# pohjakuvan voi kiinnittää tiivisteeseen.
ARG POHJA=debian:13-slim
FROM ${POHJA}

RUN apt-get update \
 && apt-get install -y --no-install-recommends xmltv-util ca-certificates tzdata liblwp-protocol-https-perl \
 && rm -rf /var/lib/apt/lists/*

# Oikeudet COPY:ssa: palvelimen ytimessä (5.10) ei ole fchmodat2-kutsua, jota Debian 13:n
# `chmod -R` käyttää ("Bad address", 19.10.2026).
COPY --chmod=0755 tv_grab_fi/ /opt/tv_grab_fi/
COPY --chmod=0755 opas.sh /usr/local/bin/opas.sh
COPY --chmod=0644 tv_grab_fi.conf /opt/tv_grab_fi.conf.oletus
RUN perl /opt/tv_grab_fi/tv_grab_fi.pl --version \
 && perl /opt/tv_grab_fi/tv_grab_fi.pl --description

ENV TZ=Europe/Helsinki
USER 10002:10002
ENTRYPOINT ["/usr/local/bin/opas.sh"]
