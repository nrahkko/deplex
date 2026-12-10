import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api

// Kansi (sovellus taustalla): soiva kappale ja musiikin ohjaus, muuten sovelluksen nimi.
CoverBackground {
    Image {
        anchors.fill: parent
        fillMode: Image.PreserveAspectCrop
        source: ikkuna.kappale ? Api.kuva(ikkuna.kappale, ["poster"], 300) : ""
        opacity: 0.35
        visible: source != ""
    }

    Column {
        anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; margins: Theme.paddingLarge }
        spacing: Theme.paddingSmall
        Label {
            width: parent.width
            text: ikkuna.kappale ? (ikkuna.kappale.name || "") : "Deplex"
            wrapMode: Text.Wrap
            maximumLineCount: 3
            elide: Text.ElideRight
            horizontalAlignment: Text.AlignHCenter
            font.pixelSize: ikkuna.kappale ? Theme.fontSizeMedium : Theme.fontSizeLarge
        }
        Label {
            width: parent.width
            visible: ikkuna.kappale !== null
            text: Api.tekijat(ikkuna.kappale)
            truncationMode: TruncationMode.Fade
            horizontalAlignment: Text.AlignHCenter
            font.pixelSize: Theme.fontSizeSmall
            color: Theme.secondaryColor
        }
        Label {
            width: parent.width
            visible: ikkuna.kappale === null && ikkuna.profiili !== null
            text: ikkuna.profiili ? ikkuna.profiili.name : ""
            horizontalAlignment: Text.AlignHCenter
            font.pixelSize: Theme.fontSizeSmall
            color: Theme.secondaryColor
        }
    }

    CoverActionList {
        enabled: ikkuna.kappale !== null
        CoverAction {
            iconSource: ikkuna.musiikkiSoi ? "image://theme/icon-cover-pause" : "image://theme/icon-cover-play"
            onTriggered: ikkuna.toistaTaiTauko()
        }
        CoverAction {
            iconSource: "image://theme/icon-cover-next-song"
            onTriggered: ikkuna.seuraavaKappale()
        }
    }
}
