import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api

// Haku: tulokset listana, napautus avaa kohteen.
Page {
    id: sivu
    property string hakusana: ""
    property bool haettu: false
    ListModel { id: malli }

    Timer {
        id: viive
        interval: 400
        onTriggered: {
            var q = sivu.hakusana.trim()
            if (q.length < 2) { malli.clear(); sivu.haettu = false; return }
            Api.haku(q, function (l) {
                if (sivu.hakusana.trim() !== q) return
                malli.clear()
                for (var i = 0; i < l.length; i++) malli.append({ j: JSON.stringify(l[i]) })
                sivu.haettu = true
            })
        }
    }

    SilicaListView {
        anchors.fill: parent
        model: malli
        currentIndex: -1
        header: Column {
            width: parent ? parent.width : 0
            PageHeader { title: ikkuna.t("haku") }
            SearchField {
                width: parent.width
                placeholderText: ikkuna.t("hakuOhje")
                focus: true
                onTextChanged: { sivu.hakusana = text; viive.restart() }
                EnterKey.iconSource: "image://theme/icon-m-enter-close"
                EnterKey.onClicked: focus = false
            }
        }
        delegate: ListItem {
            property var k: JSON.parse(model.j)
            contentHeight: Theme.itemSizeMedium
            onClicked: ikkuna.avaa(k)
            Image {
                id: kuva
                x: Theme.horizontalPageMargin
                anchors.verticalCenter: parent.verticalCenter
                height: parent.height - Theme.paddingSmall * 2
                width: height * 2 / 3
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
                source: Api.kuva(k, ["poster", "thumb"], 120)
            }
            Column {
                anchors { left: kuva.right; leftMargin: Theme.paddingMedium; right: parent.right; rightMargin: Theme.horizontalPageMargin; verticalCenter: parent.verticalCenter }
                Label { width: parent.width; text: Api.otsikko(k); truncationMode: TruncationMode.Fade }
                Label {
                    width: parent.width
                    text: [k.seriesName, k.year].filter(function (x) { return !!x }).join(" · ")
                    font.pixelSize: Theme.fontSizeExtraSmall
                    color: Theme.secondaryColor
                    truncationMode: TruncationMode.Fade
                }
            }
        }
        ViewPlaceholder { enabled: sivu.haettu && malli.count === 0; text: ikkuna.t("eiTuloksia") }
        VerticalScrollDecorator {}
    }
}
