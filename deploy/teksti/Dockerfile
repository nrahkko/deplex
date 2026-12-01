# deplex-teksti: suoran TV:n tekstittäjä (beta.64, päätös 11.11.2026, A2).
# Pohjana Jellyfinin kuva: siinä on jellyfin-ffmpeg näytönohjaimen suotimineen (yadif_cuda, overlay_cuda, h264_nvenc),
# ja kuva on jo palvelimella, joten rakennus ei tarvitse verkkoa. Päälle tulee vain yksi ohjelmatiedosto.
# Kun Jellyfinin kuva päivitetään, tämä kuva rakennetaan uudelleen samalla pohjalla (asenna_qnap.sh).
ARG POHJA=jellyfin/jellyfin:12.4.20261026-211555
FROM ${POHJA}
# Oikeudet COPY:ssa (palvelimen ytimessä ei ole fchmodat2-kutsua, 19.10.2026).
COPY --chmod=0755 deplex-teksti /usr/local/bin/deplex-teksti
# Jellyfinin kuvan jemalloc-esilataus ja terveystarkistus eivät kuulu tälle palvelulle.
ENV TZ=Europe/Helsinki LD_PRELOAD=
HEALTHCHECK NONE
USER 10005:10005
ENTRYPOINT ["/usr/local/bin/deplex-teksti"]
CMD []
