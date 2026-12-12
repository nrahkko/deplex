import QtQuick 2.6
import Sailfish.Silica 1.0

// 0.30.0: päivitysilmoitus. Näyttää, mitä sovelluksen version ja palvelimen version välillä on lisätty, muutettu,
// korjattu ja poistettu, ja varoitukset. Päivitys alkaa vain napista; Myöhemmin piilottaa ilmoituksen tältä versiolta.
Page {
    id: sivu
    allowedOrientations: Orientation.All

    readonly property var osioNimet: ({ added: "lisatty", changed: "muutettu", fixed: "korjattu", removed: "poistettu",
                                        security: "tietoturva", deprecated: "huomioitavaa" })
    readonly property var jarjestys: ["removed", "security", "changed", "added", "fixed", "deprecated"]

    function kaannos(x) {
        if (!x) return ""
        if (typeof x === "string") return x
        return x[ikkuna.julkaisuKieli()] || x.en || ""
    }

    Connections {
        target: paivitys
        onMuuttui: if (paivitys.tila === "valmis") Qt.openUrlExternally(paivitys.tiedosto)
    }

    SilicaFlickable {
        anchors.fill: parent
        contentHeight: sarake.height + Theme.paddingLarge

        Column {
            id: sarake
            width: parent.width
            spacing: Theme.paddingMedium

            PageHeader { title: ikkuna.t("paivitysSaatavilla") }

            Label {
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x
                text: ikkuna.t("nykyinenVersio") + ": " + sovellusVersio + "\n" + ikkuna.t("uusiVersio") + ": " + ikkuna.uusiVersio
                color: Theme.highlightColor
                wrapMode: Text.Wrap
            }
            Label {
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x
                text: ikkuna.t("paivitysOhje")
                wrapMode: Text.Wrap
                font.pixelSize: Theme.fontSizeSmall
                color: Theme.secondaryHighlightColor
            }

            Button {
                objectName: "paivitaSovellus"
                anchors.horizontalCenter: parent.horizontalCenter
                text: ikkuna.t("paivitaSovellus")
                enabled: paivitys.tila !== "ladataan"
                onClicked: paivitys.lataa(ikkuna.uusiVersio)
            }
            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                text: ikkuna.t("myohemmin")
                onClicked: { asetukset.ohitettuVersio = ikkuna.uusiVersio; pageStack.pop() }
            }
            Label {
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x
                visible: paivitys.tila !== ""
                wrapMode: Text.Wrap
                color: paivitys.tila === "virhe" ? Theme.errorColor : Theme.highlightColor
                text: paivitys.tila === "ladataan" ? ikkuna.t("paivitysLadataan") + " " + Math.round(paivitys.edistys * 100) + " %"
                    : paivitys.tila === "valmis" ? ikkuna.t("paivitysAsennin")
                    : paivitys.tila === "virhe" ? ikkuna.t("paivitysVirhe") : ""
            }

            SectionHeader { text: ikkuna.t("mitaUutta") }

            Repeater {
                model: ikkuna.julkaisut
                delegate: Column {
                    id: julkaisu
                    objectName: "julkaisu"
                    property var j: modelData
                    width: sarake.width
                    spacing: Theme.paddingSmall

                    Label {
                        x: Theme.horizontalPageMargin
                        width: parent.width - 2 * x
                        text: julkaisu.j.versio + (julkaisu.j.paiva ? " · " + julkaisu.j.paiva : "")
                        font.bold: true
                        color: Theme.highlightColor
                    }
                    Label {
                        x: Theme.horizontalPageMargin
                        width: parent.width - 2 * x
                        visible: text !== ""
                        text: sivu.kaannos(julkaisu.j.yhteenveto)
                        wrapMode: Text.Wrap
                        font.pixelSize: Theme.fontSizeSmall
                    }
                    Repeater {
                        model: julkaisu.j.varoitukset || []
                        Label {
                            x: Theme.horizontalPageMargin
                            width: julkaisu.width - 2 * x
                            text: "⚠ " + sivu.kaannos(modelData)
                            wrapMode: Text.Wrap
                            font.pixelSize: Theme.fontSizeSmall
                            color: Theme.errorColor
                        }
                    }
                    Repeater {
                        model: sivu.jarjestys.filter(function (o) { return julkaisu.j.osiot && julkaisu.j.osiot[o] && julkaisu.j.osiot[o].length > 0 })
                        Column {
                            id: osio
                            objectName: "osio"
                            property string nimi: modelData
                            width: julkaisu.width
                            Label {
                                x: Theme.horizontalPageMargin
                                text: ikkuna.t(sivu.osioNimet[osio.nimi] || "huomioitavaa")
                                font.pixelSize: Theme.fontSizeSmall
                                color: osio.nimi === "removed" ? Theme.errorColor : Theme.secondaryHighlightColor
                            }
                            Repeater {
                                model: julkaisu.j.osiot[osio.nimi]
                                Label {
                                    x: Theme.horizontalPageMargin + Theme.paddingLarge
                                    width: osio.width - x - Theme.horizontalPageMargin
                                    text: "• " + modelData
                                    wrapMode: Text.Wrap
                                    font.pixelSize: Theme.fontSizeExtraSmall
                                }
                            }
                        }
                    }
                }
            }
        }
        VerticalScrollDecorator {}
    }
}
