import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api

// Kohteen sivu: elokuva, jakso tai sarja (kaudet ja jaksot). Toisto, katsottu ja oma lista.
Page {
    id: sivu
    property string kohdeId
    property var k: null
    property string virhe: ""
    property var kaudet: []
    property string kausiId: ""
    property bool katsottu: false
    property bool suosikki: false
    readonly property bool toistettava: k !== null && (k.type === "movie" || k.type === "episode" || k.type === "video")
    readonly property bool sarja: k !== null && k.type === "series"
    // 0.30.0: lataus matkalle (palvelin valmistelee, lataaja hakee puhelimeen).
    property string matkaViesti: ""

    function lataaMatkalle(kohde) {
        matkaViesti = ""
        ikkuna.lataaMatkalle(kohde, function (virhe) { sivu.matkaViesti = virhe || ikkuna.t("matkaValmistellaan") })
    }

    ListModel { id: jaksoMalli }

    function lataa() {
        Api.kohde(kohdeId, function (js) {
            k = js
            katsottu = !!(js.userData && js.userData.played)
            suosikki = !!(js.userData && js.userData.favorite)
            if (js.type === "series" && kaudet.length === 0) {
                Api.kaudet(kohdeId, function (l) {
                    kaudet = l
                    var valittu = null
                    for (var i = 0; i < l.length && !valittu; i++) if (l[i].userData && l[i].userData.unplayed > 0) valittu = l[i]
                    if (!valittu && l.length > 0) valittu = l[0]
                    if (valittu) valitseKausi(valittu.id)
                })
            } else if (kausiId) valitseKausi(kausiId)
        }, function (tila) { if (tila !== 401 && tila !== 409) virhe = ikkuna.t("virhe") })
    }

    function valitseKausi(id) {
        kausiId = id
        Api.jaksot(kohdeId, id, function (l) {
            if (kausiId !== id) return
            jaksoMalli.clear()
            for (var i = 0; i < l.length; i++) jaksoMalli.append({ j: JSON.stringify(l[i]) })
        })
    }

    function kesto() {
        if (!k || !k.runtimeTicks) return ""
        var min = Math.round(Api.sekunneiksiTikeista(k.runtimeTicks) / 60)
        return min >= 60 ? Math.floor(min / 60) + " h " + (min % 60) + " min" : min + " min"
    }

    // Takaisin sivulle (esim. soittimesta): katselukohta ja katsottu-tila päivittyvät.
    onStatusChanged: if (status === PageStatus.Active) lataa()

    SilicaListView {
        id: lista
        anchors.fill: parent
        model: jaksoMalli

        PullDownMenu {
            visible: sivu.k !== null
            MenuItem {
                text: (sivu.suosikki ? "✓ " : "") + ikkuna.t("omaLista")
                onClicked: Api.merkitseSuosikiksi(sivu.kohdeId, !sivu.suosikki, function (v) { sivu.suosikki = v })
            }
            MenuItem {
                text: (sivu.katsottu ? "✓ " : "") + ikkuna.t("katsottu")
                onClicked: Api.merkitseKatsotuksi(sivu.kohdeId, !sivu.katsottu, function (v) { sivu.katsottu = v; sivu.lataa() })
            }
            MenuItem {
                visible: ikkuna.matkaKaytossa && sivu.toistettava
                text: ikkuna.t("lataaMatkalle")
                onClicked: sivu.lataaMatkalle(sivu.k)
            }
        }

        header: Column {
            width: lista.width
            spacing: Theme.paddingMedium

            Image {
                width: parent.width
                height: width * 9 / 16
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
                source: Api.kuva(sivu.k, ["backdrop", "thumb", "poster"], 900)
                visible: source != ""
                opacity: 0.85
            }

            PageHeader {
                title: sivu.k ? Api.otsikko(sivu.k) : ""
                description: sivu.k && sivu.k.seriesName ? sivu.k.seriesName : ""
            }

            Label {
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x
                visible: text !== ""
                text: sivu.k ? [sivu.k.year, sivu.kesto(), sivu.k.officialRating].filter(function (x) { return !!x }).join(" · ") : ""
                color: Theme.secondaryHighlightColor
                font.pixelSize: Theme.fontSizeSmall
            }

            Row {
                x: Theme.horizontalPageMargin
                spacing: Theme.paddingMedium
                visible: sivu.toistettava
                Button {
                    text: Api.alkukohta(sivu.k) > 0 ? ikkuna.t("jatkaKatselua") : ikkuna.t("toista")
                    onClicked: ikkuna.katso(sivu.kohdeId, Api.alkukohta(sivu.k))
                }
                Button {
                    visible: Api.alkukohta(sivu.k) > 0
                    text: ikkuna.t("alusta")
                    onClicked: ikkuna.katso(sivu.kohdeId, 0)
                }
            }

            Label {
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x
                visible: text !== ""
                text: sivu.k && sivu.k.overview ? sivu.k.overview : ""
                wrapMode: Text.Wrap
                font.pixelSize: Theme.fontSizeSmall
                color: Theme.highlightColor
            }

            ComboBox {
                visible: sivu.sarja && sivu.kaudet.length > 0
                width: parent.width
                label: ikkuna.t("kausi")
                currentIndex: {
                    for (var i = 0; i < sivu.kaudet.length; i++) if (sivu.kaudet[i].id === sivu.kausiId) return i
                    return -1
                }
                menu: ContextMenu {
                    Repeater {
                        model: sivu.kaudet
                        MenuItem { text: modelData.name; onClicked: sivu.valitseKausi(modelData.id) }
                    }
                }
            }

            Label {
                visible: sivu.matkaViesti !== ""
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x
                text: sivu.matkaViesti
                wrapMode: Text.Wrap
                font.pixelSize: Theme.fontSizeSmall
                color: Theme.secondaryHighlightColor
            }

            Label {
                visible: sivu.virhe !== ""
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x
                text: sivu.virhe
                wrapMode: Text.Wrap
                color: Theme.errorColor
            }
        }

        delegate: ListItem {
            id: jakso
            property var e: JSON.parse(model.j)
            contentHeight: Theme.itemSizeLarge
            onClicked: ikkuna.katso(e.id, Api.alkukohta(e))
            menu: ContextMenu {
                MenuItem { text: ikkuna.t("alusta"); onClicked: ikkuna.katso(jakso.e.id, 0) }
                MenuItem { visible: ikkuna.matkaKaytossa; text: ikkuna.t("lataaMatkalle"); onClicked: sivu.lataaMatkalle(jakso.e) }
                MenuItem {
                    text: ikkuna.t("katsottu")
                    onClicked: Api.merkitseKatsotuksi(jakso.e.id, !(jakso.e.userData && jakso.e.userData.played), function () { sivu.valitseKausi(sivu.kausiId) })
                }
            }
            Image {
                id: kuva
                x: Theme.horizontalPageMargin
                anchors.verticalCenter: parent.verticalCenter
                height: parent.height - Theme.paddingSmall * 2
                width: height * 16 / 9
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
                source: Api.kuva(jakso.e, ["still", "thumb", "poster"], 320)
                Rectangle {
                    anchors { left: parent.left; bottom: parent.bottom }
                    height: Theme.paddingSmall
                    width: parent.width * Api.katsottuOsuus(jakso.e)
                    color: Theme.highlightColor
                }
            }
            Column {
                anchors { left: kuva.right; leftMargin: Theme.paddingMedium; right: parent.right; rightMargin: Theme.horizontalPageMargin; verticalCenter: parent.verticalCenter }
                Label {
                    width: parent.width
                    text: Api.otsikko(jakso.e)
                    truncationMode: TruncationMode.Fade
                    color: jakso.highlighted ? Theme.highlightColor : Theme.primaryColor
                }
                Label {
                    width: parent.width
                    text: (jakso.e.userData && jakso.e.userData.played ? "✓ " : "") + (jakso.e.runtimeTicks ? Math.round(Api.sekunneiksiTikeista(jakso.e.runtimeTicks) / 60) + " min" : "")
                    font.pixelSize: Theme.fontSizeExtraSmall
                    color: Theme.secondaryColor
                }
            }
        }
        VerticalScrollDecorator {}
    }

    BusyIndicator { anchors.centerIn: parent; size: BusyIndicatorSize.Large; running: sivu.k === null && sivu.virhe === "" }
}
