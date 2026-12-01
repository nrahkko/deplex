# media-epg: omien kanavien ohjelmaopas (beta.35, päätös 2.11.2026: A). Virallinen iptv-org/epg-kuva
# (Node 22 Alpine, hakija ja sen sivustomääritykset) + kääre epg.sh, joka korvaa kuvan pm2-ajastimen
# (muutoksen tunnistus minuutin sisällä, kiinteät hakutunnit, vajaa haku ei korvaa toimivaa opasta).
# Rakennus: GitHub Actions (ghcr.io/<owner>/deplex-epg). POHJA-argumentilla pohjakuvan voi kiinnittää tiivisteeseen.
ARG POHJA=ghcr.io/iptv-org/epg:master
FROM ${POHJA}

# Oikeudet COPY:ssa (palvelimen ytimessä ei ole fchmodat2-kutsua, 19.10.2026).
COPY --chmod=0755 epg.sh /usr/local/bin/epg.sh

# Hakija ja serve on asennettu /epg:hen (npm install). Jaettu kansio liitetään /epg/public:iin.
# Käyttäjä 10003, ryhmä 10001 (ytimen ryhmä): channels.xml tulee ytimeltä, guide.xml kääreeltä.
RUN mkdir -p /epg/public && chown -R 10003:10001 /epg/public \
 && chown -R 10003:10001 /epg/node_modules/.cache 2>/dev/null || true
ENV TZ=Europe/Helsinki
USER 10003:10001
EXPOSE 3000
ENTRYPOINT ["/usr/local/bin/epg.sh"]
