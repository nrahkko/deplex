import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api

// Suora TV: kanavat, nyt ja seuraavaksi. Lista päivittyy minuutin välein.
Page {
    id: sivu
    property bool ladattu: false
    property string virhe: ""
    property real nyt: Date.now()
    ListModel { id: malli }

    function lataa() {
        Api.kanavat(function (l) {
            malli.clear()
            for (var i = 0; i < l.length; i++) malli.append({ j: JSON.stringify(l[i]) })
            nyt = Date.now()
            ladattu = true
            virhe = ""
        }, function (tila) {
            ladattu = true
            if (malli.count === 0 && tila !== 401 && tila !== 409) virhe = ikkuna.t("virhe")
        })
    }

    function kello(iso) {
        var d = new Date(iso)
        return isNaN(d.getTime()) ? "" : Qt.formatTime(d, "hh:mm")
    }

    function osuus(o) {
        if (!o || !o.start || !o.end) return 0
        var a = new Date(o.start).getTime(), l = new Date(o.end).getTime()
        return l > a ? Math.max(0, Math.min(1, (nyt - a) / (l - a))) : 0
    }

    Component.onCompleted: lataa()
    Timer { interval: 60000; repeat: true; running: sivu.status === PageStatus.Active; onTriggered: sivu.lataa() }

    SilicaListView {
        anchors.fill: parent
        model: malli
        header: PageHeader { title: ikkuna.t("suoraTv") }
        delegate: ListItem {
            id: rivi
            property var c: JSON.parse(model.j)
            property bool lukittu: !!c.private && !c.unlocked
            contentHeight: Theme.itemSizeLarge
            onClicked: {
                if (lukittu) { sivu.virhe = ikkuna.t("lukittuKanava"); return }
                ikkuna.pysaytaMusiikki()
                pageStack.push(Qt.resolvedUrl("Soitin.qml"), { kanavaId: c.id, kanavaNimi: c.name })
            }
            Image {
                id: logo
                x: Theme.horizontalPageMargin
                anchors.verticalCenter: parent.verticalCenter
                width: Theme.itemSizeMedium
                height: width
                fillMode: Image.PreserveAspectFit
                asynchronous: true
                source: rivi.c.image ? Api.osoite(rivi.c.image) : Api.kuva(rivi.c, ["poster", "logo", "thumb"], 160)
                Label {
                    anchors.centerIn: parent
                    visible: logo.status !== Image.Ready
                    text: (rivi.c.name || "").substring(0, 2)
                    color: Theme.secondaryColor
                }
            }
            Column {
                anchors { left: logo.right; leftMargin: Theme.paddingMedium; right: parent.right; rightMargin: Theme.horizontalPageMargin; verticalCenter: parent.verticalCenter }
                Label {
                    width: parent.width
                    text: [rivi.c.number, (rivi.lukittu ? "🔒 " : "") + rivi.c.name].filter(function (x) { return !!x }).join("  ")
                    truncationMode: TruncationMode.Fade
                    color: rivi.highlighted ? Theme.highlightColor : Theme.primaryColor
                }
                Label {
                    width: parent.width
                    visible: !!rivi.c.now
                    text: rivi.c.now ? sivu.kello(rivi.c.now.start) + "  " + (rivi.c.now.name || "") : ""
                    font.pixelSize: Theme.fontSizeExtraSmall
                    color: Theme.secondaryHighlightColor
                    truncationMode: TruncationMode.Fade
                }
                Rectangle {
                    visible: !!rivi.c.now
                    width: parent.width * sivu.osuus(rivi.c.now)
                    height: Theme.paddingSmall / 2
                    color: Theme.highlightColor
                }
                Label {
                    width: parent.width
                    property var s: rivi.c.upcoming && rivi.c.upcoming.length > 0 ? rivi.c.upcoming[0] : null
                    visible: s !== null
                    text: s ? ikkuna.t("sitten") + " " + sivu.kello(s.start) + "  " + (s.name || "") : ""
                    font.pixelSize: Theme.fontSizeExtraSmall
                    color: Theme.secondaryColor
                    truncationMode: TruncationMode.Fade
                }
            }
        }
        ViewPlaceholder {
            enabled: sivu.ladattu && malli.count === 0
            text: sivu.virhe !== "" ? sivu.virhe : ikkuna.t("suoraTvEi")
        }
        VerticalScrollDecorator {}
    }

    // Lukitun kanavan ilmoitus ja muut virheet listan päällä.
    Label {
        visible: sivu.virhe !== "" && malli.count > 0
        anchors { bottom: parent.bottom; bottomMargin: Theme.paddingLarge; horizontalCenter: parent.horizontalCenter }
        width: parent.width - 2 * Theme.horizontalPageMargin
        wrapMode: Text.Wrap
        horizontalAlignment: Text.AlignHCenter
        text: sivu.virhe
        color: Theme.highlightColor
    }
    Timer { running: sivu.virhe !== "" && malli.count > 0; interval: 4000; onTriggered: sivu.virhe = "" }

    BusyIndicator { anchors.centerIn: parent; size: BusyIndicatorSize.Large; running: !sivu.ladattu }
}
