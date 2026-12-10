import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api
import "../components"

// Albumi: kansi, kappaleet; kappaleen napautus soittaa albumin siitä kohdasta. Musiikki jatkuu taustalla.
Page {
    id: sivu
    property string albumiId
    property string nimi: ""
    property var albumi: null
    property var kappaleet: []

    Component.onCompleted: Api.albumi(albumiId, function (js) {
        albumi = js.album || null
        var l = js.tracks || []
        for (var i = 0; i < l.length; i++) {
            // Nyt soi -palkki avaa albumin kappaleen tiedoilla.
            if (!l[i].albumId) l[i].albumId = albumiId
            if (!l[i].album) l[i].album = albumi ? albumi.name : nimi
        }
        kappaleet = l
    })

    SilicaListView {
        id: lista
        anchors { fill: parent; bottomMargin: nytSoi.visible ? nytSoi.height : 0 }
        clip: true
        model: sivu.kappaleet

        PullDownMenu {
            visible: sivu.kappaleet.length > 0
            MenuItem { text: ikkuna.t("soitaKaikki"); onClicked: ikkuna.soitaJono(sivu.kappaleet, 0) }
        }

        header: Column {
            width: lista.width
            PageHeader {
                title: sivu.albumi ? sivu.albumi.name : sivu.nimi
                description: Api.tekijat(sivu.albumi)
            }
            Image {
                anchors.horizontalCenter: parent.horizontalCenter
                width: parent.width * 0.6
                height: width
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
                source: Api.kuva(sivu.albumi, ["poster", "thumb"], 600)
                visible: source != ""
            }
            Item { width: 1; height: Theme.paddingLarge }
        }

        delegate: ListItem {
            id: rivi
            contentHeight: Theme.itemSizeSmall
            property bool soi: ikkuna.kappale !== null && ikkuna.kappale.id === modelData.id
            onClicked: ikkuna.soitaJono(sivu.kappaleet, index)
            Label {
                id: nro
                x: Theme.horizontalPageMargin
                anchors.verticalCenter: parent.verticalCenter
                width: Theme.itemSizeExtraSmall
                text: modelData.indexNumber || (index + 1)
                color: Theme.secondaryColor
            }
            Label {
                anchors { left: nro.right; right: kesto.left; rightMargin: Theme.paddingMedium; verticalCenter: parent.verticalCenter }
                text: modelData.name || ""
                truncationMode: TruncationMode.Fade
                color: rivi.soi || rivi.highlighted ? Theme.highlightColor : Theme.primaryColor
            }
            Label {
                id: kesto
                anchors { right: parent.right; rightMargin: Theme.horizontalPageMargin; verticalCenter: parent.verticalCenter }
                text: modelData.runtimeTicks ? Api.kesto(Api.sekunneiksiTikeista(modelData.runtimeTicks)) : ""
                color: Theme.secondaryColor
                font.pixelSize: Theme.fontSizeExtraSmall
            }
        }
        VerticalScrollDecorator {}
    }

    NytSoi { id: nytSoi; anchors.bottom: parent.bottom; width: parent.width }
    BusyIndicator { anchors.centerIn: parent; size: BusyIndicatorSize.Large; running: sivu.kappaleet.length === 0 && sivu.albumi === null }
}
