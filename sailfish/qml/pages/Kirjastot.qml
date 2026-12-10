import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api

// Kirjastot: katseltavat kirjastot ja musiikki.
Page {
    id: sivu
    ListModel { id: malli }
    Component.onCompleted: Api.kirjastot(function (l) {
        for (var i = 0; i < l.length; i++) malli.append({ j: JSON.stringify(l[i]) })
    })

    SilicaListView {
        anchors.fill: parent
        model: malli
        header: PageHeader { title: ikkuna.t("kirjastot") }
        delegate: ListItem {
            property var k: JSON.parse(model.j)
            onClicked: {
                if (k.type === "music") pageStack.push(Qt.resolvedUrl("Musiikki.qml"))
                else pageStack.push(Qt.resolvedUrl("Kirjasto.qml"), { kirjasto: k })
            }
            Label {
                x: Theme.horizontalPageMargin
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width - 2 * x
                text: k.name
                truncationMode: TruncationMode.Fade
            }
        }
        ViewPlaceholder { enabled: malli.count === 0; text: ikkuna.t("ladataan") }
        VerticalScrollDecorator {}
    }
}
