import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api

// Käynnistys: palvelin → pariliitos → profiili → koti, sen mukaan mitä on jo tehty.
Page {
    id: sivu
    property string viesti: ""

    function jatka() {
        ikkuna.alusta()
        viesti = ""
        if (!asetukset.palvelin) {
            pageStack.replaceAbove(null, Qt.resolvedUrl("Palvelin.qml"))
            return
        }
        if (!asetukset.pariliitetty) {
            pageStack.replaceAbove(null, Qt.resolvedUrl("Pariliitos.qml"))
            return
        }
        Api.me(function (me) {
            if (me.profile) {
                ikkuna.profiili = me.profile
                pageStack.replaceAbove(null, Qt.resolvedUrl("Koti.qml"))
            } else {
                pageStack.replaceAbove(null, Qt.resolvedUrl("Profiilit.qml"))
            }
        }, function (tila) {
            // 401 hoidetaan Api.kunEiIstuntoa:ssa; muu virhe (ei yhteyttä) näytetään.
            if (tila === 0 && ladattuja() > 0) {
                // 0.30.0: ei yhteyttä, mutta ladattuja on: suoraan latauksiin (katselu toimii ilman verkkoa).
                pageStack.replaceAbove(null, Qt.resolvedUrl("Lataukset.qml"), { eiVerkkoa: true })
                return
            }
            if (tila !== 401) viesti = tila === 0 ? ikkuna.t("eiYhteytta") : ikkuna.t("virhe")
        })
    }

    function ladattuja() {
        var n = 0, l = lataaja.lista
        for (var i = 0; i < l.length; i++) if (l[i].tila === "valmis") n++
        return n
    }

    onStatusChanged: if (status === PageStatus.Active) jatka()

    BusyIndicator {
        anchors.centerIn: parent
        size: BusyIndicatorSize.Large
        running: sivu.viesti === ""
    }

    Column {
        visible: sivu.viesti !== ""
        anchors.centerIn: parent
        width: parent.width - 2 * Theme.horizontalPageMargin
        spacing: Theme.paddingLarge
        Label {
            width: parent.width
            text: sivu.viesti
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
            color: Theme.highlightColor
        }
        Button {
            anchors.horizontalCenter: parent.horizontalCenter
            text: ikkuna.t("yritaUudelleen")
            onClicked: sivu.jatka()
        }
        Button {
            anchors.horizontalCenter: parent.horizontalCenter
            text: ikkuna.t("vaihdaPalvelin")
            onClicked: pageStack.push(Qt.resolvedUrl("Palvelin.qml"))
        }
    }
}
