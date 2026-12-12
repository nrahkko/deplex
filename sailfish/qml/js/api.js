.pragma library
// Deplexin ytimen rajapinta Sailfish-sovellukselle (0.23.0). Sama rajapinta kuin Android-sovelluksella: pyynnöt kulkevat
// ytimen kautta laitetunnisteella. Tunnisteen lisää C++ (TunnisteNam) jokaiseen omalle palvelimelle menevään pyyntöön,
// joten tämä tiedosto ei koskaan näe tunnistetta. Testit (tools/testi/sailfish_api_testi.py) ajavat tätä Node.js:llä
// omalla kuljetuksella, joka lisää tunnisteen itse.

var palvelin = "";
var kuljetus = null;
var TICKS = 10000000;
/** Sovellus asettaa: laitetunniste ei enää kelpaa (laite poistettu) → pariliitokseen. */
var kunEiIstuntoa = null;
/** Sovellus asettaa: profiili lukittui (esim. pääprofiilin aikaraja) → profiilivalintaan. */
var kunEiProfiilia = null;

/** QML ei voi sijoittaa kirjaston muuttujiin, joten käsittelijät ja kuljetus asetetaan funktioilla. */
function asetaKasittelijat(eiIstuntoa, eiProfiilia) {
    kunEiIstuntoa = eiIstuntoa;
    kunEiProfiilia = eiProfiilia;
}

function asetaKuljetus(k) {
    kuljetus = k;
}

/** Jellyfinin tikit (100 ns) sekunneiksi. */
function sekunneiksiTikeista(t) {
    return (t || 0) / TICKS;
}

function asetaPalvelin(p) {
    palvelin = String(p || "").replace(/\/+$/, "");
}

/** Oletuskuljetus: QML:n XMLHttpRequest. */
function xhrKuljetus(menetelma, osoite, runko, valmis) {
    var x = new XMLHttpRequest();
    x.onreadystatechange = function () {
        if (x.readyState !== 4) return;
        var js = null;
        if (x.responseText) {
            try { js = JSON.parse(x.responseText); } catch (e) { js = null; }
        }
        valmis(x.status, js, x.responseText);
    };
    x.open(menetelma, osoite);
    x.setRequestHeader("Accept", "application/json");
    if (runko !== null && runko !== undefined) {
        x.setRequestHeader("Content-Type", "application/json");
        x.send(JSON.stringify(runko));
    } else {
        x.send();
    }
}

function enc(s) {
    return encodeURIComponent(String(s));
}

/** Kutsu: `ok(json)` onnistuessa (2xx), `virhe(tila, koodi)` muuten. Tila 0 = ei yhteyttä. */
function kutsu(menetelma, polku, runko, ok, virhe) {
    var k = kuljetus || xhrKuljetus;
    k(menetelma, palvelin + polku, runko === undefined ? null : runko, function (tila, js) {
        if (tila >= 200 && tila < 300) {
            if (ok) ok(js || {}, tila);
        } else {
            var koodi = js && js.error ? js.error : "error";
            if (tila === 401 && kunEiIstuntoa && polku.indexOf("/api/laite/pariliitos") !== 0) kunEiIstuntoa();
            else if (tila === 409 && koodi === "profile_required" && kunEiProfiilia) kunEiProfiilia();
            if (virhe) virhe(tila, koodi, js);
        }
    });
}

// ---------------------------------------------------------------- palvelin ja pariliitos

/** Vastaako osoitteessa Deplex (`/healthz` → "ok"). */
function kokeile(osoite, valmis) {
    var k = kuljetus || xhrKuljetus;
    k("GET", String(osoite).replace(/\/+$/, "") + "/healthz", null, function (tila, js, teksti) {
        valmis(tila === 200 && String(teksti || "").trim() === "ok", tila);
    });
}

/** Normalisoi käyttäjän kirjoittaman osoitteen (https oletuksena). Palauttaa "" jos ei kelpaa. */
function normalisoi(syote) {
    var s = String(syote || "").trim();
    if (!s) return "";
    if (!/^https?:\/\//i.test(s)) s = "https://" + s;
    var m = /^(https?):\/\/([^\/\s?#@]+)(\/[^\s?#]*)?/i.exec(s);
    if (!m) return "";
    var polku = (m[3] || "").replace(/\/+$/, "");
    return m[1].toLowerCase() + "://" + m[2] + polku;
}

function aloitaPariliitos(nimi, ok, virhe) {
    kutsu("POST", "/api/laite/pariliitos", { name: nimi }, ok, virhe);
}

/** Pariliitoksen tila: `odottaa`, `valmis` (tunniste), `hylatty` tai `vanhentunut`. */
function kysyPariliitos(poll, valmis) {
    kutsu("POST", "/api/laite/pariliitos/tila", { poll: poll }, function (js, tila) {
        if (js.token) valmis("valmis", js);
        else valmis("odottaa", null);
    }, function (tila) {
        valmis(tila === 403 ? "hylatty" : tila === 0 ? "odottaa" : "vanhentunut", null);
    });
}

function poistaLaite(laiteId, valmis) {
    kutsu("DELETE", "/api/laitteet/" + enc(laiteId), null, function () { valmis(true); }, function () { valmis(false); });
}

// ---------------------------------------------------------------- profiilit

function me(ok, virhe) { kutsu("GET", "/api/me", null, ok, virhe); }
function profiilit(ok, virhe) { kutsu("GET", "/api/profiles", null, function (js) { ok(js.profiles || []); }, virhe); }

function valitseProfiili(id, pin, ok, virhe) {
    var b = { profileId: id };
    if (pin) b.pin = pin;
    kutsu("POST", "/api/session/profile", b, ok, virhe);
}

function poistuProfiilista(valmis) {
    kutsu("DELETE", "/api/session/profile", null, function () { valmis(); }, function () { valmis(); });
}

// ---------------------------------------------------------------- sisältö

function koti(ok, virhe) { kutsu("GET", "/api/home", null, ok, virhe); }
function kirjastot(ok, virhe) { kutsu("GET", "/api/libraries", null, function (js) { ok(js.libraries || []); }, virhe); }

function kohteet(parentId, tyyppi, alku, maara, ok, virhe) {
    var q = "/api/items?parentId=" + enc(parentId) + "&start=" + alku + "&limit=" + maara + "&sort=name";
    if (tyyppi) q += "&type=" + enc(tyyppi);
    kutsu("GET", q, null, ok, virhe);
}

function kohde(id, ok, virhe) { kutsu("GET", "/api/items/" + enc(id), null, ok, virhe); }
function kaudet(sarja, ok, virhe) { kutsu("GET", "/api/shows/" + enc(sarja) + "/seasons", null, function (js) { ok(js.items || []); }, virhe); }

function jaksot(sarja, kausi, ok, virhe) {
    kutsu("GET", "/api/shows/" + enc(sarja) + "/episodes?seasonId=" + enc(kausi), null, function (js) { ok(js.items || []); }, virhe);
}

function seuraava(id, ok) {
    kutsu("GET", "/api/items/" + enc(id) + "/next", null, function (js) { ok(js.next || null); }, function () { ok(null); });
}

/** Katsottu / oma lista päälle tai pois; ok saa uuden tilan. */
function merkitseKatsotuksi(id, on, ok) {
    kutsu(on ? "POST" : "DELETE", "/api/items/" + enc(id) + "/played", null, function (js) {
        if (ok) ok(js && js.userData ? !!js.userData.played : on);
    }, null);
}

function merkitseSuosikiksi(id, on, ok) {
    kutsu(on ? "POST" : "DELETE", "/api/items/" + enc(id) + "/favorite", null, function (js) {
        if (ok) ok(js && js.userData ? !!js.userData.favorite : on);
    }, null);
}

function haku(q, ok, virhe) { kutsu("GET", "/api/search?q=" + enc(q), null, function (js) { ok(js.items || []); }, virhe); }

function albumit(alku, maara, ok, virhe) {
    kutsu("GET", "/api/music/albums?start=" + alku + "&limit=" + maara + "&sort=name", null, ok, virhe);
}

function esittaja(id, ok, virhe) { kutsu("GET", "/api/music/artists/" + enc(id), null, ok, virhe); }

function albumi(id, ok, virhe) { kutsu("GET", "/api/music/albums/" + enc(id), null, ok, virhe); }

// ---------------------------------------------------------------- toisto

/**
 * Laitteen kyvyt ytimelle (laiteprofiili). Sailfishin GStreamer (droidmedia) purkaa H.264:n ja AAC:n; HEVC vain,
 * jos käyttäjä ottaa sen käyttöön asetuksista (laitteesta riippuvaa). HDR ei: ydin muuntaa sävyt SDR:ksi.
 */
function kyvyt(hevc) {
    return { hevc: !!hevc, av1: false, vp9: false, mkv: false, webm: false, ac3: false, eac3: false, opus: false,
             flac: false, hlsNative: true, hdr: false, dovi5: false, dovi8: false, natiivi: false };
}

function aloitaToisto(id, alkuTicks, hevc, laatu, aani, tekstitys, ok, virhe) {
    var b = { caps: kyvyt(hevc), startTicks: Math.max(0, Math.round(alkuTicks || 0)) };
    if (laatu && laatu !== "auto") b.quality = laatu;
    if (aani !== undefined && aani !== null && aani >= 0) b.audioIndex = aani;
    if (tekstitys !== undefined && tekstitys !== null && tekstitys >= -1) b.subtitleIndex = tekstitys;
    kutsu("POST", "/api/playback/" + enc(id), b, ok, virhe);
}

/** Toistoraportti: start, progress, stopped. Virheet ohitetaan (toisto jatkuu). */
function raportoi(tapahtuma, itemId, pb, sekunnit, tauko) {
    kutsu("POST", "/api/playback/report", {
        event: tapahtuma,
        itemId: itemId,
        mediaSourceId: pb.mediaSourceId || null,
        playSessionId: pb.playSessionId || null,
        playMethod: pb.playMethod || null,
        positionTicks: Math.max(0, Math.round((sekunnit || 0) * TICKS)),
        isPaused: !!tauko
    }, null, null);
}

function kanavat(ok, virhe) { kutsu("GET", "/api/livetv/channels", null, function (js) { ok(js.channels || []); }, virhe); }
function aloitaKanava(id, hevc, ok, virhe) { kutsu("POST", "/api/livetv/play/" + enc(id), { caps: kyvyt(hevc) }, ok, virhe); }

function lopetaKanava(pb) {
    if (!pb || pb.mode !== "jellyfin") return;
    var b = {};
    if (pb.liveStreamId) b.liveStreamId = pb.liveStreamId;
    if (pb.playSessionId) b.playSessionId = pb.playSessionId;
    kutsu("POST", "/api/livetv/stop", b, null, null);
}

function suoraTvKaytossa(valmis) {
    kutsu("GET", "/api/livetv/status", null, function (js) { valmis(!!js.enabled); }, function () { valmis(false); });
}

/** Tekstitystiedosto (WebVTT tai SRT) tekstinä. Osoite on ytimen allekirjoittama. */
function haeTeksti(url, ok) {
    (kuljetus || xhrKuljetus)("GET", osoite(url), null, function (tila, js, teksti) { ok(tila >= 200 && tila < 300 ? (teksti || "") : ""); });
}

/**
 * WebVTT/SRT → [{ a, l, t }] (alku ja loppu sekunteina, teksti ilman muotoilua). Tuntematon rivi ohitetaan;
 * muotoilutagit (<i>, {\an8}) poistetaan, koska Silican Label piirtää tekstin sellaisenaan.
 */
function jasennaTekstitys(teksti) {
    var tulos = [];
    if (!teksti) return tulos;
    var lohkot = String(teksti).replace(/\r/g, "").split(/\n\s*\n/);
    var aika = /((?:\d+:)?\d{1,2}:\d{2}[.,]\d{1,3})\s*-->\s*((?:\d+:)?\d{1,2}:\d{2}[.,]\d{1,3})/;
    for (var i = 0; i < lohkot.length; i++) {
        var rivit = lohkot[i].split("\n");
        for (var j = 0; j < rivit.length; j++) {
            var m = aika.exec(rivit[j]);
            if (!m) continue;
            var t = rivit.slice(j + 1).join("\n").replace(/<[^>]*>/g, "").replace(/\{\\[^}]*\}/g, "").trim();
            if (t) tulos.push({ a: sekunneiksi(m[1]), l: sekunneiksi(m[2]), t: t });
            break;
        }
    }
    tulos.sort(function (x, y) { return x.a - y.a; });
    return tulos;
}

function sekunneiksi(s) {
    var o = s.replace(",", ".").split(":");
    var v = 0;
    for (var i = 0; i < o.length; i++) v = v * 60 + Number(o[i]);
    return v;
}

/** Kohdassa `sek` näkyvä teksti (binäärihaku alkuaikoihin, päällekkäiset vihjeet yhdistetään). */
function tekstiKohdassa(vihjeet, sek) {
    var lo = 0, hi = vihjeet.length - 1, viimeinen = -1;
    while (lo <= hi) {
        var mid = (lo + hi) >> 1;
        if (vihjeet[mid].a <= sek) { viimeinen = mid; lo = mid + 1; } else hi = mid - 1;
    }
    var osat = [];
    for (var i = viimeinen; i >= 0 && i > viimeinen - 8; i--) {
        if (vihjeet[i].a <= sek && sek < vihjeet[i].l) osat.unshift(vihjeet[i].t);
    }
    return osat.join("\n");
}

// ---------------------------------------------------------------- apurit

/** Ytimen suhteellinen osoite absoluuttiseksi. */
function osoite(polku) {
    if (!polku) return "";
    if (/^https?:\/\//.test(polku)) return polku;
    return palvelin + polku;
}

/** Kohteen kuva (ensimmäinen löytyvä laji) pyydetyllä leveydellä (ydin skaalaa). */
function kuva(kohde, lajit, leveys) {
    var k = kohde && kohde.images;
    if (!k) return "";
    for (var i = 0; i < lajit.length; i++) {
        var u = k[lajit[i]];
        if (u) return osoite(u + (u.indexOf("?") >= 0 ? "&" : "?") + "w=" + leveys);
    }
    return "";
}

function alkukohta(kohde) {
    var u = kohde && kohde.userData;
    return u && u.positionTicks ? u.positionTicks : 0;
}

function katsottuOsuus(kohde) {
    var u = kohde && kohde.userData;
    if (!u || u.progress === null || u.progress === undefined) return 0;
    var p = Number(u.progress);
    return p > 0 && p < 1 ? p : 0;
}

/** Jakson otsikko: "K2 J5 · Nimi". */
function otsikko(kohde) {
    if (!kohde) return "";
    if (kohde.type !== "episode") return kohde.name || "";
    var s = kohde.seasonNumber !== undefined && kohde.seasonNumber !== null ? kohde.seasonNumber : kohde.parentIndexNumber, e = kohde.indexNumber;
    var etu = (s !== undefined && s !== null ? "K" + s + " " : "") + (e !== undefined && e !== null ? "J" + e : "");
    return etu ? etu + " · " + (kohde.name || "") : (kohde.name || "");
}

/** Albumin tai kappaleen tekijät: "A, B". */
function tekijat(kohde) {
    if (!kohde) return "";
    var omat = kohde.artists && kohde.artists.length ? kohde.artists : null;
    var albumin = kohde.albumArtists && kohde.albumArtists.length ? kohde.albumArtists : null;
    var l = (kohde.type === "track" ? (omat || albumin) : (albumin || omat)) || [];
    var n = [];
    for (var i = 0; i < l.length; i++) if (l[i] && l[i].name) n.push(l[i].name);
    return n.length ? n.join(", ") : (kohde.albumArtist || "");
}

function kesto(sekunnit) {
    var s = Math.max(0, Math.floor(sekunnit || 0));
    var h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = s % 60;
    var pad = function (n) { return (n < 10 ? "0" : "") + n; };
    return (h > 0 ? h + ":" + pad(m) : m) + ":" + pad(r);
}

// 0.30.0: matkaversiot (offline-katselu). Ydin tekee kohteesta puhelimelle sopivan MP4:n; lataaja (C++) hakee sen.
function matkaKaytossa(valmis) {
    kutsu("GET", "/api/config", null, function (js) { valmis(!!js.matka); }, function () { valmis(false); });
}
function matkaTila(id, ok, virhe) { kutsu("GET", "/api/items/" + enc(id) + "/matka", null, ok, virhe); }
function matkaPyyda(id, ok, virhe) { kutsu("POST", "/api/items/" + enc(id) + "/matka", {}, ok, virhe); }

/** Katselukohta palvelimelle verkkoon palattua (sama kuin verkkosovelluksessa: pysäytys annetussa kohdassa). */
function synkronoiKohta(l, ok, virhe) {
    var kohta = l.katsottu && l.kesto ? l.kesto : (l.kohta || 0);
    kutsu("POST", "/api/playback/report", {
        event: "stop",
        itemId: l.itemId,
        mediaSourceId: l.lahdeId || null,
        positionTicks: Math.max(0, Math.round(kohta * TICKS)),
        isPaused: true,
        playMethod: "DirectPlay"
    }, ok, virhe);
}

/** 0.30.0: julkaisutiedot sovelluksen versiosta palvelimen versioon (päivitysilmoitus). */
function julkaisutiedot(alkaen, ok, virhe) {
    kutsu("GET", "/api/julkaisutiedot?alkaen=" + enc(alkaen), null, ok, virhe);
}

/** Versioiden vertailu (1.2.3 < 1.10.0); esiversion pääte jätetään huomiotta. */
function vertaaVersioita(a, b) {
    var x = String(a || "").split("-")[0].split("."), y = String(b || "").split("-")[0].split(".");
    for (var i = 0; i < 3; i++) {
        var d = (parseInt(x[i], 10) || 0) - (parseInt(y[i], 10) || 0);
        if (d !== 0) return d < 0 ? -1 : 1;
    }
    return 0;
}
