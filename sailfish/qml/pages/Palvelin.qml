import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api

// Palvelimen osoite. Tarkistetaan, että osoitteessa vastaa Deplex (/healthz), ennen tallennusta.
Page {
    id: sivu
    property bool kokeillaan: false
    property string virhe: ""

    function kokeile() {
        var o = Api.normalisoi(osoite.text)
        if (!o) {
            virhe = ikkuna.t("eiPalvelin")
            return
        }
        kokeillaan = true
        virhe = ""
        Api.kokeile(o, function (ok, tila) {
            kokeillaan = false
            if (!ok) {
                virhe = tila === 0 ? ikkuna.t("eiYhteytta") : ikkuna.t("eiPalvelin")
                return
            }
            asetukset.asetaPalvelin(o)
            pageStack.replaceAbove(null, Qt.resolvedUrl("Pariliitos.qml"))
        })
    }

    SilicaFlickable {
        anchors.fill: parent
        contentHeight: sisalto.height

        Column {
            id: sisalto
            width: parent.width
            spacing: Theme.paddingLarge

            PageHeader { title: ikkuna.t("palvelin") }

            Label {
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x
                text: ikkuna.t("palvelinOhje")
                wrapMode: Text.Wrap
                color: Theme.secondaryHighlightColor
            }

            TextField {
                id: osoite
                width: parent.width
                label: ikkuna.t("palvelinOsoite")
                placeholderText: "media.example.org"
                text: asetukset.palvelin
                inputMethodHints: Qt.ImhUrlCharacters | Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText
                EnterKey.enabled: text.length > 3 && !sivu.kokeillaan
                EnterKey.iconSource: "image://theme/icon-m-enter-next"
                EnterKey.onClicked: sivu.kokeile()
            }

            Label {
                visible: sivu.virhe !== ""
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x
                text: sivu.virhe
                wrapMode: Text.Wrap
                color: Theme.errorColor
            }

            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                text: ikkuna.t("jatka")
                enabled: osoite.text.length > 3 && !sivu.kokeillaan
                onClicked: sivu.kokeile()
            }

            BusyIndicator {
                anchors.horizontalCenter: parent.horizontalCenter
                running: sivu.kokeillaan
                visible: running
            }
        }
    }
}
