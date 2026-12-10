// 0.23.0: Sailfish-sovelluksen rajapintakerros (sailfish/qml/js/api.js) oikeaa testiydintä vasten Nodella.
// Ajetaan sailfish_api_testi.py:stä: DEPLEX_PALVELIN, DEPLEX_TUNNISTE. Tulostaa rivit "OK nimi" / "VIRHE nimi: …".
"use strict";
const fs = require("fs");
const path = require("path");

function lataa(tiedosto, viennit) {
    const koodi = fs.readFileSync(tiedosto, "utf8").replace(/^\.pragma library\s*$/m, "");
    // eslint-disable-next-line no-new-func
    return new Function(koodi + "\nreturn {" + viennit.map((n) => `${n}: typeof ${n} !== "undefined" ? ${n} : undefined`).join(",") + "};")();
}

const juuri = path.resolve(__dirname, "../../sailfish/qml/js");
const nimet = (t) => [...fs.readFileSync(t, "utf8").matchAll(/^function ([a-zA-Z]+)/gm)].map((m) => m[1]);
const apiNimet = nimet(path.join(juuri, "api.js"));
const Api = lataa(path.join(juuri, "api.js"), apiNimet.concat(["TICKS"]));
const T = lataa(path.join(juuri, "tekstit.js"), ["t", "asetaKieli", "tekstit"]);

const palvelin = process.env.DEPLEX_PALVELIN;
const tunniste = process.env.DEPLEX_TUNNISTE;
const pyynnot = [];

// Kuljetus kuten C++:n TunnisteNam: tunniste vain omalle palvelimelle.
function kuljetus(menetelma, osoite, runko, valmis) {
    const h = { Accept: "application/json", "User-Agent": "DeplexSailfish/testi" };
    if (osoite.startsWith(palvelin + "/")) h.Authorization = "Bearer " + tunniste;
    if (runko !== null) h["Content-Type"] = "application/json";
    pyynnot.push(menetelma + " " + osoite.replace(palvelin, ""));
    fetch(osoite, { method: menetelma, headers: h, body: runko === null ? undefined : JSON.stringify(runko), redirect: "manual" })
        .then(async (r) => {
            const teksti = await r.text();
            let js = null;
            try { js = teksti ? JSON.parse(teksti) : null; } catch (e) { js = null; }
            valmis(r.status, js, teksti);
        })
        .catch(() => valmis(0, null, ""));
}

let virheita = 0;
function tarkista(nimi, ehto, tieto) {
    if (ehto) console.log("OK " + nimi);
    else { virheita++; console.log("VIRHE " + nimi + ": " + JSON.stringify(tieto === undefined ? "" : tieto).slice(0, 400)); }
}

const p = (f, ...a) => new Promise((ok) => f(...a, (x, y) => ok({ ok: true, x, y }), (tila, koodi) => ok({ ok: false, tila, koodi })));
const p1 = (f, ...a) => new Promise((ok) => f(...a, (x) => ok(x)));

async function main() {
    Api.asetaPalvelin(palvelin + "/");
    Api.asetaKuljetus(kuljetus);
    tarkista("S1 tikit sekunneiksi", Api.sekunneiksiTikeista(25 * Api.TICKS) === 25 && Api.sekunneiksiTikeista(null) === 0);

    let r = await p(Api.me);
    tarkista("S2 /api/me laitteen tunnisteella", r.ok && r.x.profile, r);
    r = await p(Api.profiilit);
    tarkista("S3 profiilit", r.ok && Array.isArray(r.x) && r.x.length >= 1, r);

    r = await p(Api.koti);
    tarkista("S4 kotirivit", r.ok && Array.isArray(r.x.rows), r);

    r = await p(Api.kirjastot);
    tarkista("S5 kirjastot", r.ok && r.x.length >= 2, r);
    const kirjastot = r.ok ? r.x : [];
    const elokuvat = kirjastot.find((k) => k.type === "movies");
    const sarjat = kirjastot.find((k) => k.type === "tvshows");
    tarkista("S5b elokuva- ja sarjakirjasto", !!elokuvat && !!sarjat, kirjastot.map((k) => k.type));

    r = await p(Api.kohteet, elokuvat.id, "movie", 0, 2);
    tarkista("S6 kirjaston kohteet sivuittain (items, total)", r.ok && r.x.items.length > 0 && r.x.items.length <= 2 && r.x.total >= r.x.items.length, r);
    const elokuva = r.ok ? r.x.items.find((k) => k.name === "Revontulten yö") || r.x.items[0] : null;
    tarkista("S6b julisteen osoite ja leveys", /^http.*[?&]w=300$/.test(Api.kuva(elokuva, ["poster", "thumb"], 300)) || !elokuva.images.poster, elokuva && elokuva.images);

    r = await p(Api.kohde, elokuva.id);
    tarkista("S7 kohde", r.ok && r.x.type === "movie" && r.x.name === elokuva.name, r);

    r = await p(Api.aloitaToisto, elokuva.id, 5 * Api.TICKS, false, "auto", null, null);
    tarkista("S8 toisto (laiteprofiili)", r.ok && r.x.url && r.x.playSessionId !== undefined, r);
    const pb = r.x;
    if (r.ok) {
        Api.raportoi("start", elokuva.id, pb, 5, false);
        Api.raportoi("progress", elokuva.id, pb, 9, false);
        Api.raportoi("stopped", elokuva.id, pb, 12, false);
        await new Promise((ok) => setTimeout(ok, 800));
        const k = await p(Api.kohde, elokuva.id);
        tarkista("S9 raportti tallentaa katselukohdan", k.ok && Api.alkukohta(k.x) > 0, k.x && k.x.userData);
        const vastaus = await fetch(Api.osoite(pb.url), { method: "GET", headers: { Range: "bytes=0-15" } });
        tarkista("S10 videon osoite toimii ilman tunnistetta (allekirjoitettu)", vastaus.status === 200 || vastaus.status === 206, vastaus.status);
    }

    r = await p(Api.aloitaToisto, elokuva.id, 0, false, "720p", -1, -1);
    tarkista("S11 laatu ja raitavalinnat hyväksytään", r.ok, r);

    r = await p(Api.kohteet, sarjat.id, "series", 0, 50);
    const sarja = r.ok ? r.x.items[0] : null;
    tarkista("S12 sarjat", !!sarja && sarja.type === "series", r);
    r = await p(Api.kaudet, sarja.id);
    tarkista("S13 kaudet", r.ok && r.x.length >= 1, r);
    const kausi = r.x[0];
    r = await p(Api.jaksot, sarja.id, kausi.id);
    tarkista("S14 jaksot", r.ok && r.x.length >= 2 && r.x[0].type === "episode", r);
    const jakso = r.x[0];
    tarkista("S14b jakson otsikko K1 J1", Api.otsikko(jakso).indexOf("K1 J1") === 0, Api.otsikko(jakso));
    const seuraava = await p1(Api.seuraava, jakso.id);
    tarkista("S15 seuraava jakso", seuraava && seuraava.id === r.x[1].id, seuraava);

    let tila = await p1(Api.merkitseKatsotuksi, jakso.id, true);
    tarkista("S16 merkitse katsotuksi", tila === true, tila);
    tila = await p1(Api.merkitseKatsotuksi, jakso.id, false);
    tarkista("S16b katsottu pois", tila === false, tila);
    tila = await p1(Api.merkitseSuosikiksi, elokuva.id, true);
    tarkista("S17 oma lista", tila === true, tila);
    await p1(Api.merkitseSuosikiksi, elokuva.id, false);

    r = await p(Api.haku, elokuva.name.slice(0, 7));
    tarkista("S18 haku", r.ok && r.x.some((k) => k.id === elokuva.id), r);

    r = await p(Api.albumit, 0, 20);
    tarkista("S19 albumit", r.ok && r.x.items.length >= 1, r);
    if (r.ok && r.x.items.length) {
        const a = r.x.items[0];
        const al = await p(Api.albumi, a.id);
        tarkista("S20 albumin kappaleet", al.ok && al.x.tracks.length >= 1, al);
        tarkista("S20b tekijät", typeof Api.tekijat(al.x.album) === "string", al.x.album);
        if (al.ok && al.x.tracks.length) {
            const k = al.x.tracks[0];
            const t = await p(Api.aloitaToisto, k.id, 0, false, "auto", null, null);
            tarkista("S21 kappaleen toisto", t.ok && t.x.url, t);
        }
    }

    const suora = await p1(Api.suoraTvKaytossa);
    tarkista("S22 suoran TV:n tila", suora === true || suora === false, suora);

    const vihjeet = Api.jasennaTekstitys("WEBVTT\n\n00:00:01.000 --> 00:00:02.500\n<i>Hei</i>\n\n2\n00:00:02,000 --> 00:00:04,000\nToinen");
    tarkista("S23 tekstitysjäsennin (VTT ja SRT)", vihjeet.length === 2 && Api.tekstiKohdassa(vihjeet, 2.2) === "Hei\nToinen" && Api.tekstiKohdassa(vihjeet, 5) === "", vihjeet);

    for (const k of ["fi", "en", "sv"]) {
        T.asetaKieli(k, "");
        const puuttuu = Object.keys(T.tekstit.fi).filter((a) => T.tekstit[k][a] === undefined);
        tarkista("S24 käännökset " + k, puuttuu.length === 0, puuttuu);
    }

    // Hylätty tunniste: istunnon menetys -käsittelijä kutsutaan (sovellus palaa pariliitokseen).
    let menetetty = false;
    Api.asetaKasittelijat(function () { menetetty = true; }, null);
    Api.asetaKuljetus(function (m, o, b, v) {
        fetch(o, { headers: { Accept: "application/json", Authorization: "Bearer vaara" } }).then((x) => v(x.status, null, ""));
    });
    await new Promise((ok) => Api.me(() => ok(), () => ok()));
    tarkista("S25 hylätty tunniste → istunto menetetty", menetetty === true);
    tarkista("S26 kaikki pyynnöt menivät omalle palvelimelle", pyynnot.length > 20 && pyynnot.every((x) => /^(GET|POST|DELETE) \//.test(x)), pyynnot.slice(0, 5));

    console.log(virheita === 0 ? "KAIKKI OK" : "VIRHEITÄ " + virheita);
    process.exit(virheita === 0 ? 0 : 1);
}

main().catch((e) => { console.log("VIRHE poikkeus: " + (e && e.stack)); process.exit(1); });
