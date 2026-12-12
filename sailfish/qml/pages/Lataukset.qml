import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api

// 0.30.0: Lataukset. Matkaversiot puhelimen omassa kansiossa (lataaja.h) sekä palvelimella valmisteltavat.
// Toimii ilman verkkoa: aloitussivu avaa tämän, jos palvelimeen ei saada yhteyttä ja ladattuja on.
Page {
    id: sivu
    property bool eiVerkkoa: false
    allowedOrientations: Orientation.All

    /** Valmisteltavat ensin, sitten puhelimen lataukset uusimmasta vanhimpaan. */
    property var rivit: {
        var r = []
        for (var id in ikkuna.valmisteltavat) {
            var m = ikkuna.valmisteltavat[id]
            r.push({ valmistelu: true, itemId: id, nimi: Api.otsikko(m.kohde), tila: m.tila, edistys: m.edistys, virhe: m.virhe })
        }
        var l = lataaja.lista.slice()
        l.sort(function (a, b) { return (b.lisatty || 0) - (a.lisatty || 0) })
        return r.concat(l)
    }

    function tilaTeksti(r) {
        if (r.valmistelu) {
            if (r.tila === "virhe") return ikkuna.t("matkaVirhe") + (r.virhe ? ": " + r.virhe : "")
            if (r.tila === "tekeilla") return ikkuna.t("matkaTekeilla") + " " + Math.round((r.edistys || 0) * 100) + " %"
            return ikkuna.t("matkaJonossa")
        }
        var koko = r.koko || 0
        var osuus = koko > 0 ? Math.min(1, (r.ladattu || 0) / koko) : 0
        if (r.tila === "valmis") return ikkuna.t("matkaValmis") + " · " + gt(koko) + (r.katsottu ? " · " + ikkuna.t("katsottuMerkki") : "")
        if (r.tila === "ladataan") return ikkuna.t("matkaLadataan") + " " + Math.round(osuus * 100) + " %"
        if (r.tila === "jonossa") return ikkuna.t("matkaJonossa")
        if (r.tila === "pysaytetty") return ikkuna.t("matkaPysaytetty") + (koko > 0 ? " " + Math.round(osuus * 100) + " %" : "")
        if (r.tila === "puuttuu") return ikkuna.t("matkaPuuttuu")
        return ikkuna.t("matkaVirhe") + (r.virhe ? ": " + r.virhe : "")
    }

    function gt(tavut) {
        if (!tavut) return ""
        return tavut >= 1073741824 ? (tavut / 1073741824).toFixed(1) + " GB" : Math.max(1, Math.round(tavut / 1048576)) + " MB"
    }

    RemorsePopup { id: remorse }

    SilicaListView {
        id: lista
        anchors.fill: parent
        model: sivu.rivit

        PullDownMenu {
            visible: sivu.eiVerkkoa
            MenuItem { text: ikkuna.t("yritaUudelleen"); onClicked: ikkuna.alkuun() }
        }

        header: Column {
            width: lista.width
            PageHeader { title: ikkuna.t("lataukset"); description: ikkuna.t("matkaVapaa") + " " + sivu.gt(lataaja.vapaa) }
            Label {
                visible: sivu.eiVerkkoa
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x
                text: ikkuna.t("matkaEiVerkkoa")
                wrapMode: Text.Wrap
                color: Theme.secondaryHighlightColor
            }
        }

        ViewPlaceholder {
            enabled: lista.count === 0
            text: ikkuna.t("lataukset")
            hintText: ikkuna.t("matkaTyhja")
        }

        delegate: ListItem {
            id: rivi
            property var r: modelData
            contentHeight: Theme.itemSizeExtraLarge
            onClicked: {
                if (!r.valmistelu && r.tila === "valmis") ikkuna.katsoLadattu(r.avain)
                else openMenu()
            }
            menu: Component {
                ContextMenu {
                    MenuItem {
                        visible: !rivi.r.valmistelu && rivi.r.tila === "valmis"
                        text: ikkuna.t("toista")
                        onClicked: ikkuna.katsoLadattu(rivi.r.avain)
                    }
                    MenuItem {
                        visible: !rivi.r.valmistelu && (rivi.r.tila === "ladataan" || rivi.r.tila === "jonossa")
                        text: ikkuna.t("pysaytaLataus")
                        onClicked: lataaja.pysayta(rivi.r.avain)
                    }
                    MenuItem {
                        visible: !rivi.r.valmistelu && (rivi.r.tila === "pysaytetty" || rivi.r.tila === "virhe" || rivi.r.tila === "puuttuu")
                        text: ikkuna.t("jatkaLatausta")
                        onClicked: lataaja.jatka(rivi.r.avain)
                    }
                    MenuItem {
                        text: ikkuna.t("poista")
                        onClicked: {
                            var r = rivi.r
                            if (r.valmistelu) ikkuna.unohdaValmisteltava(r.itemId)
                            else remorse.execute(ikkuna.t("poistetaan"), function () { lataaja.poista(r.avain) })
                        }
                    }
                }
            }

            Image {
                id: kuva
                x: Theme.horizontalPageMargin
                anchors.verticalCenter: parent.verticalCenter
                height: rivi.contentHeight - Theme.paddingMedium * 2
                width: height * 2 / 3
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
                source: rivi.r.valmistelu ? "" : lataaja.juliste(rivi.r.avain)
                Rectangle { anchors.fill: parent; z: -1; color: Theme.rgba(Theme.highlightBackgroundColor, 0.15) }
            }

            Column {
                anchors { left: kuva.right; leftMargin: Theme.paddingMedium; right: parent.right; rightMargin: Theme.horizontalPageMargin; verticalCenter: parent.verticalCenter }
                Label {
                    width: parent.width
                    text: rivi.r.nimi || ""
                    truncationMode: TruncationMode.Fade
                    color: rivi.highlighted ? Theme.highlightColor : Theme.primaryColor
                }
                Label {
                    width: parent.width
                    visible: !!rivi.r.sarja
                    text: rivi.r.sarja || ""
                    font.pixelSize: Theme.fontSizeSmall
                    color: Theme.secondaryColor
                    truncationMode: TruncationMode.Fade
                }
                Label {
                    width: parent.width
                    text: sivu.tilaTeksti(rivi.r)
                    font.pixelSize: Theme.fontSizeExtraSmall
                    color: rivi.r.tila === "virhe" || rivi.r.tila === "puuttuu" ? Theme.errorColor : Theme.secondaryHighlightColor
                    wrapMode: Text.Wrap
                    maximumLineCount: 2
                }
                Rectangle {
                    visible: !rivi.r.valmistelu && (rivi.r.tila === "ladataan" || rivi.r.tila === "pysaytetty") && (rivi.r.koko || 0) > 0
                    width: parent.width * Math.min(1, (rivi.r.ladattu || 0) / Math.max(1, rivi.r.koko || 0))
                    height: Theme.paddingSmall / 2
                    color: Theme.highlightColor
                }
            }
        }
        VerticalScrollDecorator {}
    }
}
