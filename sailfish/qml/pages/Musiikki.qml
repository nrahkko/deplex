import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api
import "../components"

// Musiikki: albumit (tai yhden esittäjän albumit) ruudukkona. Nyt soi -palkki alareunassa.
Page {
    id: sivu
    property string esittajaId: ""
    property string esittajaNimi: ""
    property int yhteensa: -1
    property bool haetaan: false
    readonly property int sivukoko: 60
    ListModel { id: malli }

    function lisaa() {
        if (haetaan || (yhteensa >= 0 && malli.count >= yhteensa)) return
        haetaan = true
        if (esittajaId !== "") {
            Api.esittaja(esittajaId, function (js) {
                var l = js.albums || []
                for (var i = 0; i < l.length; i++) malli.append({ j: JSON.stringify(l[i]) })
                yhteensa = malli.count
                haetaan = false
            }, function () { haetaan = false; yhteensa = malli.count })
            return
        }
        Api.albumit(malli.count, sivukoko, function (js) {
            var l = js.items || []
            for (var i = 0; i < l.length; i++) malli.append({ j: JSON.stringify(l[i]) })
            yhteensa = js.total !== undefined ? js.total : (l.length < sivukoko ? malli.count : -1)
            haetaan = false
        }, function () { haetaan = false; yhteensa = malli.count })
    }

    Component.onCompleted: lisaa()

    SilicaGridView {
        id: ruudukko
        anchors { fill: parent; bottomMargin: nytSoi.visible ? nytSoi.height : 0 }
        clip: true
        model: malli
        cellWidth: width / Math.max(2, Math.floor(width / (Theme.itemSizeHuge * 1.5)))
        cellHeight: cellWidth + Theme.fontSizeExtraSmall * 2.4
        header: PageHeader { title: sivu.esittajaNimi !== "" ? sivu.esittajaNimi : ikkuna.t("albumit") }
        delegate: BackgroundItem {
            id: albumi
            property var a: JSON.parse(model.j)
            width: ruudukko.cellWidth
            height: ruudukko.cellHeight
            onClicked: pageStack.push(Qt.resolvedUrl("Albumi.qml"), { albumiId: a.id, nimi: a.name })
            Image {
                id: kansi
                x: Theme.paddingSmall
                width: parent.width - Theme.paddingSmall * 2
                height: width
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
                source: Api.kuva(albumi.a, ["poster", "thumb"], Math.round(width))
            }
            Label {
                anchors { top: kansi.bottom; left: kansi.left; right: kansi.right }
                text: albumi.a.name || ""
                font.pixelSize: Theme.fontSizeExtraSmall
                truncationMode: TruncationMode.Fade
                color: albumi.highlighted ? Theme.highlightColor : Theme.primaryColor
            }
            Label {
                anchors { top: kansi.bottom; topMargin: Theme.fontSizeExtraSmall * 1.2; left: kansi.left; right: kansi.right }
                text: Api.tekijat(albumi.a)
                font.pixelSize: Theme.fontSizeTiny
                truncationMode: TruncationMode.Fade
                color: Theme.secondaryColor
            }
        }
        onAtYEndChanged: if (atYEnd) sivu.lisaa()
        ViewPlaceholder { enabled: malli.count === 0 && !sivu.haetaan; text: ikkuna.t("tyhja") }
        VerticalScrollDecorator {}
    }

    NytSoi { id: nytSoi; anchors.bottom: parent.bottom; width: parent.width }
    BusyIndicator { anchors.centerIn: parent; running: sivu.haetaan && malli.count === 0 }
}
