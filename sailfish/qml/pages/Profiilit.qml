import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api

// Kuka katsoo: profiilit, PIN-koodi tarvittaessa.
Page {
    id: sivu
    property string viesti: ""

    function lataa() {
        viesti = ""
        Api.profiilit(function (lista) { malli.clear(); for (var i = 0; i < lista.length; i++) malli.append({ j: JSON.stringify(lista[i]) }) },
                      function (t) { if (t !== 401) viesti = ikkuna.t("virhe") })
    }

    function valitse(p, pin) {
        Api.valitseProfiili(p.id, pin, function (me) {
            ikkuna.profiili = me.profile || p
            pageStack.replaceAbove(null, Qt.resolvedUrl("Koti.qml"))
        }, function (tila, koodi) {
            viesti = koodi === "wrong_pin" ? ikkuna.t("vaaraPin") : koodi === "locked" ? ikkuna.t("lukittu")
                   : koodi === "pin_required" ? ikkuna.t("pin") : ikkuna.t("virhe")
        })
    }

    ListModel { id: malli }
    Component.onCompleted: lataa()

    SilicaListView {
        anchors.fill: parent
        model: malli
        header: Column {
            width: parent.width
            PageHeader { title: ikkuna.t("profiilit") }
            Label {
                visible: sivu.viesti !== ""
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x
                text: sivu.viesti
                color: Theme.errorColor
                wrapMode: Text.Wrap
            }
        }
        PullDownMenu {
            MenuItem { text: ikkuna.t("asetukset"); onClicked: pageStack.push(Qt.resolvedUrl("Asetukset.qml")) }
        }
        delegate: ListItem {
            property var p: JSON.parse(model.j)
            contentHeight: Theme.itemSizeLarge
            onClicked: {
                if (p.hasPin) pageStack.push(pinDialogi, { profiili: p })
                else sivu.valitse(p, null)
            }
            Rectangle {
                id: pallo
                x: Theme.horizontalPageMargin
                anchors.verticalCenter: parent.verticalCenter
                width: Theme.iconSizeLarge
                height: width
                radius: width / 2
                color: p.avatarColor || Theme.highlightBackgroundColor
                Label {
                    anchors.centerIn: parent
                    text: (p.name || "?").charAt(0).toUpperCase()
                    font.pixelSize: Theme.fontSizeLarge
                }
            }
            Label {
                anchors { left: pallo.right; leftMargin: Theme.paddingLarge; verticalCenter: parent.verticalCenter; right: parent.right; rightMargin: Theme.horizontalPageMargin }
                text: p.name + (p.hasPin ? "  🔒" : "")
                truncationMode: TruncationMode.Fade
            }
        }
        VerticalScrollDecorator {}
    }

    Component {
        id: pinDialogi
        Dialog {
            property var profiili
            canAccept: pin.text.length >= 4
            onAccepted: sivu.valitse(profiili, pin.text)
            Column {
                width: parent.width
                DialogHeader { title: profiili ? profiili.name : "" }
                PasswordField {
                    id: pin
                    width: parent.width
                    label: ikkuna.t("pin")
                    inputMethodHints: Qt.ImhDigitsOnly
                    focus: true
                    EnterKey.enabled: text.length >= 4
                    EnterKey.onClicked: accept()
                }
            }
        }
    }
}
