import QtQuick 2.6
import Sailfish.Silica 1.0
import QtMultimedia 5.6
import Nemo.KeepAlive 1.2
import "../js/api.js" as Api

// Videosoitin: tallenteet (kohdeId) ja suora TV (kanavaId). Ydin päättää suoratoiston tavan laitteen kykyjen mukaan.
Page {
    id: sivu
    property string kohdeId: ""
    property real alkuTicks: 0
    property string kanavaId: ""
    property string kanavaNimi: ""
    readonly property bool suora: kanavaId !== ""
    // 0.30.0: ladattu matkaversio (lataaja.h) puhelimen omasta kansiosta, toimii ilman verkkoa.
    property string latausAvain: ""
    readonly property bool paikallinen: latausAvain !== ""

    property var pb: null
    property string virhe: ""
    property var vihjeet: []
    property int tekstitysIndeksi: -1
    property int aaniIndeksi: -1
    property real siirtyma: 0          // ms, johon siirrytään kun media on ladattu
    property bool raportoitu: false
    property var seuraava: null
    property bool lopussa: false
    property bool ohjaimet: true

    allowedOrientations: Orientation.All
    showNavigationIndicator: ohjaimet
    backNavigation: ohjaimet

    property real alkuSek: 0
    property bool poltettu: false      // valittu tekstitys on poltettu kuvaan (uusi toisto tarvittiin)

    /** Ladattu tiedosto: tekstitykset ovat puhelimessa (WebVTT), katselukohta tallennetaan lataajalle. */
    function aloitaPaikallinen(alku) {
        var l = null
        var lista = lataaja.lista
        for (var i = 0; i < lista.length; i++) if (lista[i].avain === latausAvain) l = lista[i]
        var osoite = lataaja.video(latausAvain)
        if (!l || !osoite) { virhe = ikkuna.t("matkaPuuttuu"); return }
        var tekstit = []
        var pakotettu = -1
        for (var j = 0; j < (l.tekstit || []).length; j++) {
            var x = l.tekstit[j]
            tekstit.push({ index: x.n, title: x.nimi || "", language: x.kieli || "", format: "vtt", isForced: !!x.pakotettu, kind: "external" })
            if (x.pakotettu && pakotettu < 0) pakotettu = x.n
        }
        kohdeId = l.itemId || ""
        alkuSek = alku / 10000000
        siirtyma = alku / 10000
        pb = { subtitles: tekstit, audioTracks: [], paikallinen: true }
        tekstitysIndeksi = -1
        if (pakotettu >= 0) lataaTeksti(tekstit.filter(function (t) { return t.index === pakotettu })[0])
        video.source = osoite
        video.play()
    }

    function aloita(alku, aani, tekstitys) {
        lopeta()
        virhe = ""
        lopussa = false
        vihjeet = []
        if (paikallinen) { aloitaPaikallinen(alku); return }
        alkuSek = suora ? 0 : Api.sekunneiksiTikeista(alku)
        var valmis = function (js) {
            pb = js
            siirtyma = suora ? 0 : alku / 10000
            if (!suora) {
                aaniIndeksi = js.defaultAudioIndex !== undefined && js.defaultAudioIndex !== null ? js.defaultAudioIndex : -1
                var l = js.subtitles || []
                // Pyydetty raita, muuten ytimen oletus (profiilin kieli tai pakotettu tekstiraita), muuten ei mitään.
                var haluttu = tekstitys !== undefined && tekstitys !== null ? tekstitys : js.defaultSubtitleIndex
                tekstitysIndeksi = -1
                poltettu = false
                for (var i = 0; i < l.length; i++) {
                    if (l[i].index !== haluttu) continue
                    if (l[i].kind === "burn") {
                        if (tekstitys === haluttu) { tekstitysIndeksi = haluttu; poltettu = true }
                    } else lataaTeksti(l[i])
                }
            }
            video.source = Api.osoite(js.url)
            video.play()
        }
        var hylatty = function (tila) { if (tila !== 401 && tila !== 409) virhe = ikkuna.t("toistoEpaonnistui") }
        if (suora) Api.aloitaKanava(kanavaId, asetukset.hevc, valmis, hylatty)
        else Api.aloitaToisto(kohdeId, alku, asetukset.hevc, asetukset.laatu, aani, tekstitys, valmis, hylatty)
    }

    /** Raportoi loppu ja vapauta suora lähetys. Kutsutaan ennen uutta toistoa ja sivulta poistuttaessa. */
    function lopeta() {
        if (!pb) return
        if (paikallinen) {
            if (raportoitu) lataaja.kohta(latausAvain, video.position / 1000, false)
            ikkuna.synkronoiLataukset()
        }
        else if (suora) Api.lopetaKanava(pb)
        else if (raportoitu) Api.raportoi("stopped", kohdeId, pb, video.position / 1000, false)
        raportoitu = false
        pb = null
        video.stop()
        video.source = ""
    }

    function lataaTeksti(s) {
        tekstitysIndeksi = s.index
        vihjeet = []
        var valittu = s.index
        if (paikallinen) { vihjeet = Api.jasennaTekstitys(lataaja.teksti(latausAvain, s.index)); return }
        Api.haeTeksti(s.url, function (teksti) { if (tekstitysIndeksi === valittu) vihjeet = Api.jasennaTekstitys(teksti) })
    }

    /** Käyttäjän valinta raitasivulla (null = ei tekstitystä). */
    function valitseTeksti(s) {
        var kohta = video.position * 10000
        if (s && s.kind === "burn") { aloita(kohta, aaniIndeksi, s.index); return }
        if (poltettu) { aloita(kohta, aaniIndeksi, s ? s.index : -1); return }   // poltettu pois kuvasta
        if (s) lataaTeksti(s)
        else { tekstitysIndeksi = -1; vihjeet = [] }
    }

    function aika(ms) { return Api.kesto(ms / 1000) }

    Component.onCompleted: {
        if (paikallinen) {
            var lista = lataaja.lista
            for (var i = 0; i < lista.length; i++)
                if (lista[i].avain === latausAvain && !lista[i].katsottu) alkuTicks = Math.round((lista[i].kohta || 0) * 10000000)
            aloita(alkuTicks, null, null)
            return
        }
        aloita(alkuTicks, null, null)
        if (!suora) Api.seuraava(kohdeId, function (s) { sivu.seuraava = s })
    }
    Component.onDestruction: lopeta()

    Rectangle { anchors.fill: parent; color: "black" }

    Video {
        id: video
        anchors.fill: parent
        fillMode: VideoOutput.PreserveAspectFit
        autoPlay: false
        onStatusChanged: {
            if ((status === MediaPlayer.Loaded || status === MediaPlayer.Buffered) && sivu.pb && !sivu.raportoitu) {
                if (sivu.siirtyma > 0) seek(sivu.siirtyma)
                sivu.siirtyma = 0
                sivu.raportoitu = true
                if (!sivu.suora && !sivu.paikallinen) Api.raportoi("start", sivu.kohdeId, sivu.pb, sivu.alkuSek, false)
                piilotus.restart()
            } else if (status === MediaPlayer.EndOfMedia && sivu.paikallinen) {
                lataaja.kohta(sivu.latausAvain, duration / 1000, true)
                sivu.raportoitu = false
                ikkuna.synkronoiLataukset()
                pageStack.pop()
            } else if (status === MediaPlayer.EndOfMedia && !sivu.suora) {
                Api.raportoi("stopped", sivu.kohdeId, sivu.pb, duration / 1000, false)
                sivu.raportoitu = false
                sivu.lopussa = true
                sivu.ohjaimet = true
                if (!sivu.seuraava) pageStack.pop()
            }
        }
        onErrorChanged: if (error !== MediaPlayer.NoError) sivu.virhe = ikkuna.t("toistoEpaonnistui") + "\n" + errorString
    }

    DisplayBlanking { preventBlanking: video.playbackState === MediaPlayer.PlayingState }

    Timer {
        interval: 10000
        repeat: true
        running: sivu.raportoitu && !sivu.suora
        onTriggered: if (sivu.paikallinen) lataaja.kohta(sivu.latausAvain, video.position / 1000, false)
                     else Api.raportoi("progress", sivu.kohdeId, sivu.pb, video.position / 1000, video.playbackState !== MediaPlayer.PlayingState)
    }

    Timer { id: piilotus; interval: 4000; onTriggered: if (video.playbackState === MediaPlayer.PlayingState) sivu.ohjaimet = false }

    MouseArea {
        anchors.fill: parent
        onClicked: { sivu.ohjaimet = !sivu.ohjaimet; if (sivu.ohjaimet) piilotus.restart() }
    }

    // Tekstitys: ytimen WebVTT/SRT piirretään itse (QtMultimedia ei näytä erillisiä tekstitysraitoja).
    Label {
        anchors { horizontalCenter: parent.horizontalCenter; bottom: parent.bottom; bottomMargin: sivu.ohjaimet ? ohjainpalkki.height + Theme.paddingLarge : Theme.paddingLarge * 2 }
        width: parent.width - Theme.horizontalPageMargin * 2
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        color: "white"
        style: Text.Outline
        styleColor: "black"
        font.pixelSize: sivu.isLandscape ? Theme.fontSizeLarge : Theme.fontSizeMedium
        text: sivu.vihjeet.length > 0 ? Api.tekstiKohdassa(sivu.vihjeet, video.position / 1000) : ""
    }

    BusyIndicator {
        anchors.centerIn: parent
        size: BusyIndicatorSize.Large
        running: sivu.virhe === "" && !sivu.lopussa && (video.status === MediaPlayer.Loading || video.status === MediaPlayer.Stalled || video.status === MediaPlayer.Buffering || sivu.pb === null)
    }

    Label {
        anchors.centerIn: parent
        width: parent.width - Theme.horizontalPageMargin * 2
        visible: sivu.virhe !== ""
        text: sivu.virhe
        wrapMode: Text.Wrap
        horizontalAlignment: Text.AlignHCenter
        color: Theme.errorColor
    }

    // Jakson loppu: seuraava jakso napista.
    Column {
        anchors.centerIn: parent
        spacing: Theme.paddingLarge
        visible: sivu.lopussa && sivu.seuraava !== null
        Label { anchors.horizontalCenter: parent.horizontalCenter; text: ikkuna.t("seuraavaJakso"); color: Theme.highlightColor }
        Label { anchors.horizontalCenter: parent.horizontalCenter; text: Api.otsikko(sivu.seuraava); color: "white" }
        Button {
            anchors.horizontalCenter: parent.horizontalCenter
            text: ikkuna.t("toista")
            onClicked: pageStack.replace(Qt.resolvedUrl("Soitin.qml"), { kohdeId: sivu.seuraava.id, alkuTicks: 0 })
        }
    }

    Rectangle {
        id: ohjainpalkki
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        height: ohjainSarake.height + Theme.paddingMedium * 2
        color: Theme.rgba("black", 0.6)
        visible: sivu.ohjaimet && !sivu.lopussa
        MouseArea { anchors.fill: parent; onClicked: piilotus.restart() }

        Column {
            id: ohjainSarake
            anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter }

            Label {
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x
                text: sivu.suora ? sivu.kanavaNimi : ""
                visible: sivu.suora
                truncationMode: TruncationMode.Fade
                color: "white"
            }

            Slider {
                width: parent.width
                visible: !sivu.suora && video.duration > 0
                minimumValue: 0
                maximumValue: Math.max(1, video.duration)
                value: video.position
                valueText: sivu.aika(down ? sliderValue : video.position) + " / " + sivu.aika(video.duration)
                onReleased: { video.seek(sliderValue); piilotus.restart() }
            }

            Row {
                anchors.horizontalCenter: parent.horizontalCenter
                spacing: Theme.paddingLarge
                IconButton {
                    visible: !sivu.suora
                    icon.source: "image://theme/icon-m-previous"
                    onClicked: { video.seek(Math.max(0, video.position - 10000)); piilotus.restart() }
                }
                IconButton {
                    icon.source: video.playbackState === MediaPlayer.PlayingState ? "image://theme/icon-l-pause" : "image://theme/icon-l-play"
                    onClicked: {
                        if (video.playbackState === MediaPlayer.PlayingState) video.pause(); else video.play()
                        piilotus.restart()
                    }
                }
                IconButton {
                    visible: !sivu.suora
                    icon.source: "image://theme/icon-m-next"
                    onClicked: { video.seek(Math.min(video.duration, video.position + 30000)); piilotus.restart() }
                }
                IconButton {
                    visible: !sivu.suora && sivu.pb !== null && ((sivu.pb.subtitles || []).length > 0 || (sivu.pb.audioTracks || []).length > 1)
                    icon.source: "image://theme/icon-m-message"
                    onClicked: pageStack.push(raidat)
                }
            }
        }
    }

    Component {
        id: raidat
        Page {
            allowedOrientations: Orientation.All
            SilicaFlickable {
                anchors.fill: parent
                contentHeight: raitaSarake.height
                Column {
                    id: raitaSarake
                    width: parent.width
                    PageHeader { title: ikkuna.t("tekstitys") }
                    TextSwitch {
                        text: ikkuna.t("ei")
                        checked: sivu.tekstitysIndeksi < 0
                        automaticCheck: false
                        onClicked: { sivu.valitseTeksti(null); pageStack.pop() }
                    }
                    Repeater {
                        model: sivu.pb ? (sivu.pb.subtitles || []) : []
                        TextSwitch {
                            text: modelData.title || modelData.name || modelData.language || ("#" + modelData.index)
                            description: [modelData.language, modelData.format, modelData.isForced ? "forced" : ""].filter(function (x) { return !!x }).join(" · ")
                            checked: sivu.tekstitysIndeksi === modelData.index
                            automaticCheck: false
                            onClicked: { sivu.valitseTeksti(modelData); pageStack.pop() }
                        }
                    }
                    SectionHeader { text: ikkuna.t("aani"); visible: sivu.pb && (sivu.pb.audioTracks || []).length > 1 }
                    Repeater {
                        model: sivu.pb && (sivu.pb.audioTracks || []).length > 1 ? sivu.pb.audioTracks : []
                        TextSwitch {
                            text: modelData.title || modelData.language || ("#" + modelData.index)
                            checked: sivu.aaniIndeksi === modelData.index
                            automaticCheck: false
                            onClicked: {
                                var i = modelData.index
                                pageStack.pop()
                                if (i !== sivu.aaniIndeksi) sivu.aloita(video.position * 10000, i, sivu.tekstitysIndeksi)
                            }
                        }
                    }
                }
                VerticalScrollDecorator {}
            }
        }
    }
}
