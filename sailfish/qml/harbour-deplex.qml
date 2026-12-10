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
