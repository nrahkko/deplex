import QtQuick 2.6
import Sailfish.Silica 1.0
import QtMultimedia 5.6
import "js/api.js" as Api
import "js/tekstit.js" as T
import "pages"
import "cover"

// Deplex Sailfish OS -sovellus (0.23.0, natiivi Silica). Sivut: pages/, kansi: cover/, rajapinta: js/api.js.
ApplicationWindow {
    id: ikkuna

    /** Valittu profiili (/api/me → profile). */
    property var profiili: null

    // Musiikki: jono soi taustalla, ohjaimet kannessa ja Musiikki-sivulla.
    property var jono: []
    property int jonoKohta: -1
    property var kappale: jonoKohta >= 0 && jonoKohta < jono.length ? jono[jonoKohta] : null
    property var kappalePb: null
    readonly property bool musiikkiSoi: musiikkiSoitin.playbackState === Audio.PlayingState

    initialPage: Component { Aloitus {} }
    cover: Component { Kansi {} }
    allowedOrientations: defaultAllowedOrientations

    function t(avain) { return T.t(avain) }
    /** Julkaisutietojen kieli: suomi tai englanti (ruotsi englanniksi, pohjoissaame suomeksi, kuten muissakin sovelluksissa). */
    function julkaisuKieli() { return T.kieli === "fi" || T.kieli === "se" ? "fi" : "en" }

    /** Palvelin, pariliitos tai profiili hukkui: takaisin oikeaan alkuun. */
    function alkuun() {
        pysaytaMusiikki()
        pageStack.replaceAbove(null, Qt.resolvedUrl("pages/Aloitus.qml"))
    }

    /** Avaa kohteen oikealle sivulle (sama jako kuin verkossa ja Androidilla). */
    function avaa(k) {
        if (!k) return
        if (k.type === "album") pageStack.push(Qt.resolvedUrl("pages/Albumi.qml"), { albumiId: k.id, nimi: k.name || "" })
        else if (k.type === "artist") pageStack.push(Qt.resolvedUrl("pages/Musiikki.qml"), { esittajaId: k.id, esittajaNimi: k.name || "" })
        else if (k.type === "track") {
            if (k.albumId) pageStack.push(Qt.resolvedUrl("pages/Albumi.qml"), { albumiId: k.albumId, nimi: k.album || "" })
            else soitaJono([k], 0)
        }
        else pageStack.push(Qt.resolvedUrl("pages/Kohde.qml"), { kohdeId: k.type === "season" && k.seriesId ? k.seriesId : k.id })
    }

    /** Videon toisto: musiikki pysähtyy, soitinsivu päälle. */
    function katso(id, alkuTicks) {
        pysaytaMusiikki()
        pageStack.push(Qt.resolvedUrl("pages/Soitin.qml"), { kohdeId: id, alkuTicks: alkuTicks || 0 })
    }

    function soitaJono(kappaleet, alku) {
        if (!kappaleet || kappaleet.length === 0) return
        jono = kappaleet
        soitaKohta(Math.max(0, Math.min(alku || 0, kappaleet.length - 1)))
    }

    function soitaKohta(i) {
        if (kappalePb) Api.raportoi("stopped", kappalePb.itemId, kappalePb, musiikkiSoitin.position / 1000, false)
        kappalePb = null
        jonoKohta = i
        var k = jono[i]
        Api.aloitaToisto(k.id, 0, false, "auto", null, null, function (pb) {
            if (jonoKohta !== i) return
            pb.itemId = k.id
            kappalePb = pb
            musiikkiSoitin.source = Api.osoite(pb.url)
            musiikkiSoitin.play()
            Api.raportoi("start", k.id, pb, 0, false)
        }, function () {
            if (jonoKohta === i && i + 1 < jono.length) soitaKohta(i + 1)
        })
    }

    function seuraavaKappale() { if (jonoKohta + 1 < jono.length) soitaKohta(jonoKohta + 1); else pysaytaMusiikki() }
    function edellinenKappale() { if (musiikkiSoitin.position > 3000 || jonoKohta === 0) musiikkiSoitin.seek(0); else soitaKohta(jonoKohta - 1) }
    function toistaTaiTauko() { if (musiikkiSoi) musiikkiSoitin.pause(); else if (kappale) musiikkiSoitin.play() }

    function pysaytaMusiikki() {
        if (kappalePb) Api.raportoi("stopped", kappalePb.itemId, kappalePb, musiikkiSoitin.position / 1000, false)
        kappalePb = null
        musiikkiSoitin.stop()
        musiikkiSoitin.source = ""
        jono = []
        jonoKohta = -1
    }

    Audio {
        id: musiikkiSoitin
        onStatusChanged: if (status === Audio.EndOfMedia) ikkuna.seuraavaKappale()
    }

    Timer {
        interval: 15000
        repeat: true
        running: ikkuna.musiikkiSoi
        onTriggered: if (ikkuna.kappalePb) Api.raportoi("progress", ikkuna.kappalePb.itemId, ikkuna.kappalePb, musiikkiSoitin.position / 1000, false)
    }

    // ---------------------------------------------------------------- 0.30.0: lataukset (matkaversiot)

    /** Onko matkaversiot käytössä palvelimella (/api/config → matka). */
    property bool matkaKaytossa: false
    /** Palvelimella valmisteltavat: itemId → { kohde, tila, edistys, virhe }. Valmiit siirtyvät lataajalle. */
    property var valmisteltavat: ({})
    readonly property int valmisteltaviaMaara: Object.keys(valmisteltavat).length

    function julistePolku(k) {
        var im = k && k.images
        if (!im) return ""
        var u = im.poster || im.primary || im.thumb || im.still || ""
        return u && u.indexOf("://") < 0 ? u : ""
    }

    /** Pyytää matkaversion; `valmis(virhe)` kertoo, hyväksyikö palvelin pyynnön (tyhjä = ok). */
    function lataaMatkalle(k, valmis) {
        Api.matkaPyyda(k.id, function (v) {
            kasitteleMatka(k, v)
            if (valmis) valmis("")
        }, function (tila) {
            if (valmis) valmis(tila === 403 ? t("matkaEiSallittu") : t("virhe"))
        })
    }

    function kasitteleMatka(k, v) {
        var u = {}
        for (var x in valmisteltavat) if (x !== k.id) u[x] = valmisteltavat[x]
        if (v.tila === "valmis") {
            var virhe = lataaja.lisaa({
                avain: v.avain, itemId: k.id, lahdeId: v.lahdeId || "", nimi: Api.otsikko(k) || v.nimi || "",
                tyyppi: k.type || "", sarja: k.seriesName || "", kesto: v.kesto || 0,
                video: v.video, tekstit: v.tekstit || [], juliste: julistePolku(k)
            })
            if (virhe) u[k.id] = { kohde: k, tila: "virhe", edistys: 0, virhe: virhe }
        } else if (v.tila === "virhe") {
            u[k.id] = { kohde: k, tila: "virhe", edistys: 0, virhe: v.syy || "" }
        } else {
            u[k.id] = { kohde: k, tila: v.tila, edistys: v.edistys || 0, virhe: "" }
        }
        valmisteltavat = u
    }

    function unohdaValmisteltava(id) {
        var u = {}
        for (var x in valmisteltavat) if (x !== id) u[x] = valmisteltavat[x]
        valmisteltavat = u
    }

    /** Katselukohdat palvelimelle, kun yhteys on. */
    function synkronoiLataukset() {
        var l = lataaja.lista
        for (var i = 0; i < l.length; i++) {
            if (!l[i].synkronoitava || l[i].palvelin !== asetukset.palvelin) continue
            var avain = l[i].avain
            Api.synkronoiKohta(l[i], (function (a) { return function () { lataaja.synkronoitu(a) } })(avain), null)
        }
    }

    function katsoLadattu(avain) {
        pysaytaMusiikki()
        pageStack.push(Qt.resolvedUrl("pages/Soitin.qml"), { latausAvain: avain })
    }

    Timer {
        interval: 4000
        repeat: true
        running: ikkuna.valmisteltaviaMaara > 0
        onTriggered: {
            for (var id in ikkuna.valmisteltavat) {
                var m = ikkuna.valmisteltavat[id]
                if (m.tila === "virhe") continue
                Api.matkaTila(id, (function (k) { return function (v) { ikkuna.kasitteleMatka(k, v) } })(m.kohde), null)
            }
        }
    }

    // ---------------------------------------------------------------- 0.30.0: päivitysilmoitus

    /** Palvelimen versio, kun se on uudempi kuin sovellus (tyhjä muuten). Ilmoitus ei pakota mitään. */
    property string uusiVersio: ""
    property var julkaisut: []

    /** Kotisivu latautui (yhteys ja profiili kunnossa): latausasetus, katselukohdat ja päivitystarkistus. */
    function yhteysKunnossa() {
        Api.matkaKaytossa(function (k) { ikkuna.matkaKaytossa = k })
        synkronoiLataukset()
        tarkistaPaivitys()
    }

    function tarkistaPaivitys() {
        Api.julkaisutiedot(sovellusVersio, function (js) {
            var v = js.versio || ""
            if (Api.vertaaVersioita(v, sovellusVersio) > 0) {
                julkaisut = js.julkaisut || []
                uusiVersio = v
            } else uusiVersio = ""
        }, null)
    }

    /** Kieli, palvelin ja käsittelijät. Kutsutaan myös aloitussivulta, koska Silica voi luoda sen ennen tätä. */
    function alusta() {
        T.asetaKieli(asetukset.kieli, Qt.locale().name)
        Api.asetaPalvelin(asetukset.palvelin)
        Api.asetaKasittelijat(function () {
            asetukset.unohdaTunniste()
            alkuun()
        }, function () {
            profiili = null
            alkuun()
        })
    }

    Component.onCompleted: alusta()

    Connections {
        target: asetukset
        onPalvelinMuuttui: Api.asetaPalvelin(asetukset.palvelin)
        onMuutMuuttui: T.asetaKieli(asetukset.kieli, Qt.locale().name)
    }
}
