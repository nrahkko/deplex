import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api

// Nyt soi -palkki: kappale, edellinen, toisto/tauko, seuraava. Näkyy kun musiikkijonossa on kappale.
BackgroundItem {
    id: palkki
    visible: ikkuna.kappale !== null
    height: visible ? Theme.itemSizeMedium : 0
    onClicked: if (ikkuna.kappale && ikkuna.kappale.albumId) pageStack.push(Qt.resolvedUrl("../pages/Albumi.qml"), { albumiId: ikkuna.kappale.albumId, nimi: ikkuna.kappale.album || "" })

    Rectangle { anchors.fill: parent; color: Theme.rgba(Theme.highlightDimmerColor, 0.9) }

    Column {
        anchors { left: parent.left; leftMargin: Theme.horizontalPageMargin; right: napit.left; verticalCenter: parent.verticalCenter }
        Label {
            width: parent.width
            text: ikkuna.kappale ? (ikkuna.kappale.name || "") : ""
            truncationMode: TruncationMode.Fade
            font.pixelSize: Theme.fontSizeSmall
        }
        Label {
            width: parent.width
            text: Api.tekijat(ikkuna.kappale)
            truncationMode: TruncationMode.Fade
            font.pixelSize: Theme.fontSizeExtraSmall
            color: Theme.secondaryColor
        }
    }

    Row {
        id: napit
        anchors { right: parent.right; rightMargin: Theme.paddingMedium; verticalCenter: parent.verticalCenter }
        IconButton { icon.source: "image://theme/icon-m-previous"; onClicked: ikkuna.edellinenKappale() }
        IconButton { icon.source: ikkuna.musiikkiSoi ? "image://theme/icon-m-pause" : "image://theme/icon-m-play"; onClicked: ikkuna.toistaTaiTauko() }
        IconButton { icon.source: "image://theme/icon-m-next"; onClicked: ikkuna.seuraavaKappale() }
    }
}
