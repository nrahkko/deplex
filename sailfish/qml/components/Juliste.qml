import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api

// Kohteen juliste: kuva, katseltu osuus ja nimi. Napautus lähettää signaalin (oletus: avaa kohteen).
BackgroundItem {
    id: juliste
    property var kohde
    property bool levea: false
    signal valittu(var kohde)

    width: levea ? Theme.itemSizeHuge * 2 : Theme.itemSizeHuge * 1.15
    height: kuva.height + nimi.height + Theme.paddingSmall

    onClicked: valittu(kohde)

    Rectangle {
        width: parent.width
        height: kuva.height
        color: Theme.rgba(Theme.highlightBackgroundColor, 0.15)
    }

    Image {
        id: kuva
        width: parent.width
        height: juliste.levea ? width * 9 / 16 : width * 3 / 2
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
        sourceSize.width: width
        source: Api.kuva(juliste.kohde, juliste.levea ? ["still", "thumb", "backdrop", "poster"] : ["poster", "thumb"], Math.round(width * 1.5))
        Label {
            anchors.centerIn: parent
            visible: kuva.status !== Image.Ready
            width: parent.width - Theme.paddingMedium * 2
            text: juliste.kohde ? (juliste.kohde.name || "") : ""
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
            font.pixelSize: Theme.fontSizeExtraSmall
            color: Theme.secondaryColor
        }
    }

    Rectangle {
        anchors { left: kuva.left; bottom: kuva.bottom }
        height: Theme.paddingSmall
        width: kuva.width * Api.katsottuOsuus(juliste.kohde)
        color: Theme.highlightColor
        visible: width > 0
    }

    Label {
        id: nimi
        anchors { top: kuva.bottom; topMargin: Theme.paddingSmall }
        width: parent.width
        text: Api.otsikko(juliste.kohde)
        font.pixelSize: Theme.fontSizeExtraSmall
        truncationMode: TruncationMode.Fade
        color: juliste.highlighted ? Theme.highlightColor : Theme.primaryColor
    }
}
