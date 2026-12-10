import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api
import "../components"

// Yhden kirjaston kohteet ruudukkona, lisää haetaan vieritettäessä.
Page {
    id: sivu
    property var kirjasto
    property int yhteensa: -1
    property bool haetaan: false
    readonly property int sivukoko: 60

    ListModel { id: malli }

    function lisaa() {
        if (haetaan || (yhteensa >= 0 && malli.count >= yhteensa)) return
        haetaan = true
        var tyyppi = kirjasto.type === "tvshows" ? "series" : (kirjasto.type === "movies" ? "movie" : null)
        Api.kohteet(kirjasto.id, tyyppi, malli.count, sivukoko, function (js) {
            var l = js.items || []
            for (var i = 0; i < l.length; i++) malli.append({ j: JSON.stringify(l[i]) })
            yhteensa = js.total !== undefined ? js.total : (l.length < sivukoko ? malli.count : -1)
            haetaan = false
        }, function () { haetaan = false })
    }

    Component.onCompleted: lisaa()

    SilicaGridView {
        id: ruudukko
        anchors.fill: parent
        model: malli
        cellWidth: width / Math.max(3, Math.floor(width / (Theme.itemSizeHuge * 1.2)))
        cellHeight: cellWidth * 1.5 + Theme.fontSizeExtraSmall * 2.2
        header: PageHeader { title: sivu.kirjasto ? sivu.kirjasto.name : "" }
        delegate: Juliste {
            kohde: JSON.parse(model.j)
            width: ruudukko.cellWidth - Theme.paddingSmall
            onValittu: ikkuna.avaa(kohde)
        }
        onAtYEndChanged: if (atYEnd) sivu.lisaa()
        ViewPlaceholder { enabled: malli.count === 0 && !sivu.haetaan; text: ikkuna.t("tyhja") }
        VerticalScrollDecorator {}
    }

    BusyIndicator { anchors.centerIn: parent; running: sivu.haetaan && malli.count === 0 }
}
