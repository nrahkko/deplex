#!/usr/bin/env python3
"""Omien kanavien läpivienti toisille palvelimille (beta.34, päätös 2.11.2026: A).

Pluto TV:n kanavat ohjaavat (jmp2.uk → ipv4.pluto.tv) ja palat tulevat kolmannelta palvelimelta
(siloh-ns1.plutotv.net); yksityisten listojen palat yhdeltä jakelupalvelimelta. 68 / 69 omasta
kanavasta ei toistunut. Nyt kanavan tarvitsemat palvelimet hyväksytään kuten listan palvelin.

  L1. Ei-ylläpitäjän lista: Pluto-tyyppinen kanava odottaa ohjauksen kohdetta (liittyy listan palvelimeen),
      sisäverkkoon osoittava palvelin hylätään ilman pyyntöä, HTML-palat toimivat (sama hakemisto);
      Matrix-ilmoitus liittyvästä palvelimesta
  L2. Hyväksyntä käynnistää uuden kokeen: seuraavaksi odottaa palojen palvelin
  L3. Palojen palvelimen hyväksyntä: kanava toimii
  L4. Toisto: master (ohjauksen jälkeen) → laatu → AES-128-avain ja pala ytimen kautta `_/…`-reiteillä,
      ~2 400 merkin kysely säilyy; soittolistan tyyppi ja nosniff
  L5. Mainoskatko toiselta palvelimelta: 403 ja hyväksyntäpyyntö toiston aikana; hyväksynnän jälkeen 200
  L6. Rajat: hyväksymätön palvelin 403, sisäverkon nimi vaikka hyväksytty 502, reitin muoto 404,
      toisen kanavan polku 404
  L7. HTML-sisältö ei mene läpi sellaisenaan (application/octet-stream, CSP sandbox)
  L8. Ylläpitäjän oma kanava: ohjauksen ja palojen palvelimet hyväksytään samalla, kanava toimii heti
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, request, ydin_log_count  # noqa: E402
from omat_testi import B, MATRIX, channels, iptv, login, mx, omat, play, psql  # noqa: E402

HOSTS = [
    "127.0.0.1 cdn.testi siloh.testi ohjaus.testi mainos.testi  # media läpivienti",
    "10.255.255.1 sisainen.testi  # media lapivienti_testi",
]


def hosts(lisaa):
    with open("/etc/hosts") as f:
        rivit = [r for r in f.read().splitlines() if r.strip() not in HOSTS]
    if lisaa:
        rivit += HOSTS
    with open("/etc/hosts", "w") as f:
        f.write("\n".join(rivit) + "\n")


def odota(ehto, s=12):
    end = time.time() + s
    while time.time() < end:
        v = ehto()
        if v:
            return v
        time.sleep(0.3)
    return ehto()


def kanava(b, nimi):
    st, js = omat(b)
    return next((k for k in (js or {}).get("kanavat", []) if k["nimi"] == nimi), {})


def palvelin(a, nimi):
    st, js, _ = a.api("GET", "/api/admin/kanavalahteet")
    return next((p for p in (js or {}).get("palvelimet", []) if p["palvelin"] == nimi), None)


def get(path):
    st, hd, raw = request(CORE, "GET", path)
    return st, {k.lower(): v for k, v in hd}, raw


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    hosts(True)
    try:
        aja()
    finally:
        hosts(False)
        with open("/etc/hosts", "a") as f:
            f.write(HOSTS[0] + "\n")  # muut testit (omat_testi: palat muualla) käyttävät cdn.testi:ä
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki läpiviennin testit läpi.")


def aja():
    iptv("POST", "/_test/reset", {})
    request(MATRIX, "POST", "/_test/reset", {}, {})
    request(MATRIX, "POST", "/_test/user", {}, {"user": "@aino:example.test"})
    j, jme = login("testi-sub-onni", "Onni Testi", ["role-user"])
    a, ame = login("testi-sub-aino", "Aino Testi", ["role-admin"], matrix="aino")
    jc, ac = jme["csrf"], ame["csrf"]
    hyvaksy = lambda p: a.api("POST", f"/api/admin/kanavalahteet/{p}/hyvaksy", {}, csrf=ac)[0]

    print("L1. Ei-ylläpitäjän lista")
    st, js, _ = j.api("POST", "/api/livetv/omat/lahteet", {"nimi": "Pluto", "osoite": f"{B}/lista_pluto.m3u"}, csrf=jc)
    check("lista lisätty (3 kanavaa)", st == 201 and js["kanavia"] == 3, (st, js))
    lid = js["id"]
    st, js, _ = j.api("PUT", f"/api/livetv/omat/lahteet/{lid}/valinnat", {"lisaa": [0, 1, 2]}, csrf=jc)
    k = {x["nimi"]: x for x in (js or {}).get("kanavat", [])}
    check("Pluto odottaa ohjauksen kohdetta", k["Pluto Testi"]["toimii"] is False
          and "odottaa palvelimen ohjaus.testi" in (k["Pluto Testi"]["syy"] or ""), k.get("Pluto Testi"))
    check("sisäverkkoon osoittava palvelin hylätään", k["Sisäverkko"]["toimii"] is False
          and "sisainen.testi" in k["Sisäverkko"]["syy"] and "julkiseen" in k["Sisäverkko"]["syy"], k.get("Sisäverkko"))
    check("sama hakemisto toimii (HTML-palat)", k["HTML-pala"]["toimii"] is True, k.get("HTML-pala"))
    check("sisäverkon nimelle ei pyyntöä", psql("select count(*) from oma_palvelin where palvelin = 'sisainen.testi'") == "0")
    p = palvelin(a, "ohjaus.testi")
    check("ohjauksen kohde odottaa, liittyy listan palvelimeen", p and p["tila"] == "odottaa" and p["liittyy"] == "localhost"
          and p["pyytaja"] == "Onni Testi" and p["kanavia"] == 0, p)
    viesti = odota(lambda: [m for m in mx()["messages"] if "ohjaus.testi" in json.dumps(m, ensure_ascii=False)])
    check("Matrix-ilmoitus liittyvästä palvelimesta", len(viesti) == 1 and "palvelimen localhost kanavat" in json.dumps(viesti, ensure_ascii=False), viesti)

    print("L2. Hyväksyntä ja uusi koe")
    check("listan palvelin ja ohjauksen kohde hyväksytty", hyvaksy("localhost") == 204 and hyvaksy("ohjaus.testi") == 204)
    pk = odota(lambda: (lambda x: x if "siloh.testi" in (x.get("syy") or "") else None)(kanava(j, "Pluto Testi")), 15)
    check("seuraavaksi odottaa palojen palvelin", pk and pk["toimii"] is False, kanava(j, "Pluto Testi"))
    p = palvelin(a, "siloh.testi")
    check("palojen palvelin odottaa (liittyy localhost)", p and p["tila"] == "odottaa" and p["liittyy"] == "localhost", p)

    print("L3. Palojen palvelin hyväksytty")
    check("hyväksyntä", hyvaksy("siloh.testi") == 204)
    pk = odota(lambda: (lambda x: x if x.get("toimii") is True else None)(kanava(j, "Pluto Testi")), 15)
    check("Pluto toimii", bool(pk), kanava(j, "Pluto Testi"))
    check("kanavalistassa ilman Ei toistu -merkintää",
          any(c["name"] == "Pluto Testi" and "works" not in c for c in channels(j) or []), channels(j))

    print("L4. Toisto ytimen kautta")
    pluto = kanava(j, "Pluto Testi")["id"]
    iptv("POST", "/_test/reset", {})
    st, lp, _ = play(j, jme, pluto)
    check("läpivienti", st == 200 and lp["mode"] == "passthrough" and lp["url"].endswith("/kanava.m3u8"), (st, lp))
    st, hd, raw = get(lp["url"])
    body = raw.decode(errors="replace")
    prefix = lp["url"].rsplit("/", 1)[0] + "/"
    rivi = next((r for r in body.splitlines() if r and not r.startswith("#")), "")
    check("master ohjauksen jälkeen: laatu _/-reitillä", st == 200 and rivi.startswith(prefix + "_/http/ohjaus.testi:9700/v2/stitch/hls/channel/5ddbf866/playlist.m3u8?sid="), (st, rivi[:160]))
    check("pitkä kysely säilyy", len(rivi.split("?", 1)[-1]) > 2000, len(rivi))
    check("soittolistan tyyppi ja nosniff", hd.get("content-type") == "application/vnd.apple.mpegurl" and hd.get("x-content-type-options") == "nosniff", hd)
    st, hd, raw = get(rivi)
    pala = next((r for r in raw.decode(errors="replace").splitlines() if r and not r.startswith("#")), "")
    avain = prefix + "_/http/siloh.testi:9700/lilo/production/x/key_1.key"
    check("AES-128-avaimen osoite ytimen reitiksi", f'URI="{avain}"' in raw.decode(errors="replace"), raw[:300])
    st, _, kraw = get(avain)
    check("avain ytimen kautta (16 tavua)", st == 200 and kraw == bytes(range(16)), (st, len(kraw)))
    check("laatu: pala siloh.testi:ltä _/-reitillä", st == 200 and pala == prefix + "_/http/siloh.testi:9700/lilo/production/x/1/2/3/4/5/seg_00001-abc.ts", (st, pala))
    st, hd, raw = get(pala)
    check("pala ytimen kautta", st == 200 and raw[:1] == b"\x47", (st, raw[:8]))
    pyynnot = iptv("GET", "/_test/state")["pyynnot"]
    check("ydin seurasi ohjauksen", "/hls/pluto/kanava.m3u8" in pyynnot and any(x.startswith("/v2/stitch/hls/channel/5ddbf866/master.m3u8?sid=") for x in pyynnot), pyynnot[:6])

    print("L5. Mainoskatko toiselta palvelimelta")
    iptv("POST", "/_test/pluto_mainos", {"paalla": True})
    st, _, raw = get(rivi)
    mainos = next((r for r in raw.decode(errors="replace").splitlines() if "mainos.testi" in r), "")
    # beta.34.2: Pluton JIT-polut (sulut, koodattu kauttaviiva) kulkevat sellaisenaan.
    check("mainoksen pala _/-reitillä", mainos == prefix + "_/http/mainos.testi:9700/ad/v1/jit/rev(1)/p(%2Fx%2Fy)/seg_1.ts", mainos)
    st, _, _ = get(mainos)
    check("hyväksymätön mainospalvelin 403", st == 403, st)
    p = odota(lambda: palvelin(a, "mainos.testi"))
    check("toiston aikana hyväksyntäpyyntö (liittyy localhost)", p and p["tila"] == "odottaa" and p["liittyy"] == "localhost" and p["pyytaja"] == "Onni Testi", p)
    check("hyväksyntä", hyvaksy("mainos.testi") == 204)
    st, _, raw = get(mainos)
    check("hyväksytyn mainoksen pala 200", st == 200 and raw[:1] == b"\x47", st)
    check("koodattu kauttaviiva välittyi lähteelle sellaisenaan",
          "/ad/v1/jit/rev(1)/p(%2Fx%2Fy)/seg_1.ts" in iptv("GET", "/_test/state")["pyynnot"], iptv("GET", "/_test/state")["pyynnot"][-3:])
    iptv("POST", "/_test/pluto_mainos", {"paalla": False})

    print("L6. Rajat")
    st, _, _ = get(prefix + "_/http/cdn.testi:9700/cdn/seg0.ts")
    check("hyväksymätön palvelin 403", st == 403, st)
    psql("insert into oma_palvelin (palvelin) values ('sisainen.testi') on conflict do nothing")
    check("sisäverkon nimi hyväksytään väkisin", hyvaksy("sisainen.testi") == 204)
    st, _, _ = get(prefix + "_/http/sisainen.testi:9700/cdn/seg0.ts")
    check("sisäverkon nimi ei silti toistu (nimipalvelu estää): 502", st == 502, st)
    for bad in ["_/http/siloh.testi:9700/../ad/v/seg_1.ts", "_/ftp/siloh.testi/a.ts", "_/http/siloh.testi:9700/lilo/x.php",
                "_/http/SILOH.testi:9700/lilo/a.ts", "_/http/siloh.testi:9700/a/%2e%2e/b.ts"]:
        st, _, _ = get(prefix + bad)
        check(f"reitti torjutaan: {bad}", st in (403, 404), st)
    toinen = prefix.replace(pluto.replace("-", ""), "0" * 32)
    st, _, _ = get(toinen + "_/http/siloh.testi:9700/lilo/production/x/1/2/3/4/5/seg_00001-abc.ts")
    check("toisen kanavan polku 404", st == 404, st)

    print("L7. HTML ei mene läpi sellaisenaan")
    html = kanava(j, "HTML-pala")["id"]
    st, lp, _ = play(j, jme, html)
    hbase = lp["url"].rsplit("/", 1)[0]
    st, hd, raw = get(hbase + "/seg0.ts")
    check("tyyppi application/octet-stream, CSP sandbox", st == 200 and hd.get("content-type") == "application/octet-stream"
          and "sandbox" in hd.get("content-security-policy", "") and hd.get("x-content-type-options") == "nosniff", (st, hd))

    print("L8. Ylläpitäjän oma kanava")
    psql("delete from oma_palvelin where palvelin in ('ohjaus.testi', 'siloh.testi', 'mainos.testi')")
    hyvaksy("localhost")  # välimuisti kannasta
    check("liittyvät palvelimet poistettu", palvelin(a, "ohjaus.testi") is None)
    st, js, _ = a.api("POST", "/api/livetv/omat/lahteet", {"nimi": "Pluto", "osoite": f"{B}/lista_pluto.m3u"}, csrf=ac)
    st, js, _ = a.api("PUT", f"/api/livetv/omat/lahteet/{js['id']}/valinnat", {"lisaa": [0]}, csrf=ac)
    k = (js or {}).get("kanavat", [{}])[0]
    check("ylläpitäjän Pluto toimii heti", st == 200 and k.get("toimii") is True, k)
    for h in ("ohjaus.testi", "siloh.testi"):
        p = palvelin(a, h)
        check(f"{h} hyväksytty samalla (liittyy localhost)", p and p["tila"] == "hyvaksytty" and p["liittyy"] == "localhost", p)
    check("tapahtumat lokissa", ydin_log_count("omat kanavat: toistokokeet uudelleen") >= 2
          and ydin_log_count("omat kanavat: läpiviennissä uusi palvelin") >= 1)


if __name__ == "__main__":
    main()
