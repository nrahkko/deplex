import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api

// Pariliitos kuten televisiossa: puhelin näyttää koodin, käyttäjä hyväksyy sen selaimessa (/liita), puhelin saa
// laitetunnisteen kyselemällä. Tunniste tallennetaan C++:n puolelle (ei QML:ään).
Page {
    id: sivu
    property var pari: null
    property string tila: "aloitetaan"

    function aloita() {
        tila = "aloitetaan"
        pari = null
        Api.aloitaPariliitos("Sailfish", function (js) {
            pari = js
            tila = "odottaa"
            kysely.interval = Math.max(2, js.interval || 3) * 1000
            kysely.start()
        }, function (t) {
            tila = t === 0 ? "eiYhteytta" : "virhe"
        })
    }

    Timer {
        id: kysely
        repeat: true
        onTriggered: {
            if (!sivu.pari) return
            Api.kysyPariliitos(sivu.pari.poll, function (tulos, js) {
                if (tulos === "valmis") {
                    kysely.stop()
                    asetukset.tallennaTunniste(js.token, js.deviceId, js.name || "Sailfish")
                    pageStack.replaceAbove(null, Qt.resolvedUrl("Profiilit.qml"))
                } else if (tulos === "hylatty" || tulos === "vanhentunut") {
                    kysely.stop()
                    sivu.tila = tulos
                }
            })
        }
    }

    Component.onCompleted: aloita()
    Component.onDestruction: kysely.stop()

    SilicaFlickable {
        anchors.fill: parent
        contentHeight: sisalto.height

        PullDownMenu {
            MenuItem { text: ikkuna.t("vaihdaPalvelin"); onClicked: pageStack.push(Qt.resolvedUrl("Palvelin.qml")) }
        }

        Column {
            id: sisalto
            width: parent.width
            spacing: Theme.paddingLarge

            PageHeader { title: ikkuna.t("liita") }

            Label {
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x
                text: ikkuna.t("liitaOhje")
                wrapMode: Text.Wrap
                color: Theme.secondaryHighlightColor
            }

            Label {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: sivu.pari !== null && sivu.tila === "odottaa"
                text: sivu.pari ? sivu.pari.code : ""
                font.pixelSize: Theme.fontSizeHuge
                font.family: "monospace"
                color: Theme.highlightColor
            }

            Label {
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x
                visible: sivu.pari !== null && sivu.tila === "odottaa"
                text: sivu.pari ? sivu.pari.url : ""
                wrapMode: Text.WrapAnywhere
                horizontalAlignment: Text.AlignHCenter
                font.pixelSize: Theme.fontSizeSmall
            }

            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: sivu.pari !== null && sivu.tila === "odottaa"
                text: "↗ " + ikkuna.t("liita")
                onClicked: Qt.openUrlExternally(sivu.pari.url)
            }

            Label {
                anchors.horizontalCenter: parent.horizontalCenter
                text: sivu.tila === "odottaa" ? ikkuna.t("liitaOdottaa")
                    : sivu.tila === "hylatty" ? ikkuna.t("liitaHylatty")
                    : sivu.tila === "vanhentunut" ? ikkuna.t("liitaVanheni")
                    : sivu.tila === "eiYhteytta" ? ikkuna.t("eiYhteytta")
                    : sivu.tila === "virhe" ? ikkuna.t("virhe") : ikkuna.t("ladataan")
                color: Theme.secondaryColor
            }

            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: sivu.tila !== "odottaa" && sivu.tila !== "aloitetaan"
                text: ikkuna.t("uusiKoodi")
                onClicked: sivu.aloita()
            }
        }
    }
}
