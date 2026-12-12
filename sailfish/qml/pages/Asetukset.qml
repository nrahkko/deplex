import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api

// Asetukset: toistotapa (HEVC, laatu), kieli, laite ja palvelin.
Page {
    id: sivu
    readonly property var laadut: ["auto", "original", "1080p", "720p"]
    readonly property var kielet: ["", "fi", "en", "se", "sv"]

    RemorsePopup { id: poisto }

    SilicaFlickable {
        anchors.fill: parent
        contentHeight: sarake.height + Theme.paddingLarge

        Column {
            id: sarake
            width: parent.width

            PageHeader { title: ikkuna.t("asetukset") }

            TextSwitch {
                text: ikkuna.t("hevc")
                description: ikkuna.t("hevcOhje")
                checked: asetukset.hevc
                onCheckedChanged: if (checked !== asetukset.hevc) asetukset.hevc = checked
            }

            ComboBox {
                label: ikkuna.t("laatu")
                currentIndex: Math.max(0, sivu.laadut.indexOf(asetukset.laatu))
                menu: ContextMenu {
                    MenuItem { text: ikkuna.t("laatuAuto"); onClicked: asetukset.laatu = "auto" }
                    MenuItem { text: "Original"; onClicked: asetukset.laatu = "original" }
                    MenuItem { text: "1080p"; onClicked: asetukset.laatu = "1080p" }
                    MenuItem { text: "720p"; onClicked: asetukset.laatu = "720p" }
                }
            }

            ComboBox {
                label: ikkuna.t("kieli")
                currentIndex: Math.max(0, sivu.kielet.indexOf(asetukset.kieli))
                menu: ContextMenu {
                    MenuItem { text: ikkuna.t("kieliAuto"); onClicked: asetukset.kieli = "" }
                    MenuItem { text: "Suomi"; onClicked: asetukset.kieli = "fi" }
                    MenuItem { text: "English"; onClicked: asetukset.kieli = "en" }
                    MenuItem { text: "Davvisámegiella"; onClicked: asetukset.kieli = "se" }
                    MenuItem { text: "Svenska"; onClicked: asetukset.kieli = "sv" }
                }
            }

            SectionHeader { text: ikkuna.t("palvelin") }

            DetailItem { label: ikkuna.t("palvelin"); value: asetukset.palvelin }
            DetailItem { label: ikkuna.t("laite"); value: asetukset.laitenimi; visible: asetukset.laitenimi !== "" }
            DetailItem { label: ikkuna.t("versio"); value: sovellusVersio }

            Item { width: 1; height: Theme.paddingLarge }

            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                text: ikkuna.t("vaihdaPalvelin")
                onClicked: pageStack.push(Qt.resolvedUrl("Palvelin.qml"))
            }

            Item { width: 1; height: Theme.paddingLarge }

            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                text: ikkuna.t("kirjauduUlos")
                onClicked: poisto.execute(ikkuna.t("poistetaanko"), function () {
                    var id = asetukset.laiteId
                    var unohda = function () { asetukset.unohdaTunniste(); ikkuna.profiili = null; ikkuna.alkuun() }
                    // Laite poistetaan palvelimelta; tunniste unohdetaan joka tapauksessa.
                    if (id) Api.poistaLaite(id, unohda); else unohda()
                })
            }

            Label {
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x
                text: ikkuna.t("kirjauduUlosOhje")
                wrapMode: Text.Wrap
                font.pixelSize: Theme.fontSizeExtraSmall
                color: Theme.secondaryColor
            }
        }
        VerticalScrollDecorator {}
    }
}
