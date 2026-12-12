import QtQuick 2.6
import Sailfish.Silica 1.0
import "../js/api.js" as Api
import "../components"

// Kotinäkymä: palvelimen kotirivit (jatka katselua, seuraavaksi, uusimmat…). Valikosta muut näkymät.
Page {
    id: sivu
    property var rivit: []
    property string viesti: ""
    property bool ladattu: false
    property bool suora: false

    function lataa() {
        Api.koti(function (js) {
            var r = js.rows || []
            // Palvelulinkit ja pelit ovat selaimen asioita; tyhjät rivit pois.
            sivu.rivit = r.filter(function (x) {
                return x.kind !== "services" && x.kind !== "games" && x.items && x.items.length > 0
            })
            sivu.viesti = sivu.rivit.length === 0 ? ikkuna.t("tyhja") : ""
            sivu.ladattu = true
            ikkuna.yhteysKunnossa()
        }, function (tila) {
            if (tila !== 401 && tila !== 409) { sivu.viesti = ikkuna.t("virhe"); sivu.ladattu = true }
        })
        Api.suoraTvKaytossa(function (k) { sivu.suora = k })
    }

    function rivinOtsikko(r) {
        if (r.kind === "resume") return ikkuna.t("rivitJatka")
        if (r.kind === "nextup") return ikkuna.t("seuraavaksi")
        if (r.kind === "favorites") return ikkuna.t("omaLista")
        return r.title || ""
    }

    onStatusChanged: if (status === PageStatus.Active) lataa()

    SilicaFlickable {
        anchors.fill: parent
        contentHeight: sisalto.height + Theme.paddingLarge

        PullDownMenu {
            MenuItem { text: ikkuna.t("asetukset"); onClicked: pageStack.push(Qt.resolvedUrl("Asetukset.qml")) }
            MenuItem {
                text: ikkuna.t("vaihdaProfiili")
                onClicked: Api.poistuProfiilista(function () {
                    ikkuna.pysaytaMusiikki()
                    ikkuna.profiili = null
                    pageStack.replaceAbove(null, Qt.resolvedUrl("Profiilit.qml"))
                })
            }
            MenuItem { text: ikkuna.t("musiikki"); onClicked: pageStack.push(Qt.resolvedUrl("Musiikki.qml")) }
            MenuItem { visible: sivu.suora; text: ikkuna.t("suoraTv"); onClicked: pageStack.push(Qt.resolvedUrl("SuoraTv.qml")) }
            MenuItem { text: ikkuna.t("kirjastot"); onClicked: pageStack.push(Qt.resolvedUrl("Kirjastot.qml")) }
            MenuItem {
                visible: ikkuna.matkaKaytossa || lataaja.lista.length > 0
                text: ikkuna.t("lataukset")
                onClicked: pageStack.push(Qt.resolvedUrl("Lataukset.qml"))
            }
            MenuItem { text: ikkuna.t("haku"); onClicked: pageStack.push(Qt.resolvedUrl("Haku.qml")) }
        }

        Column {
            id: sisalto
            width: parent.width

            PageHeader { title: ikkuna.profiili ? ikkuna.profiili.name : ikkuna.t("koti"); description: "Deplex" }

            // 0.30.0: päivitysilmoitus. Ei pakota: napautus avaa muutokset ja valinnan, Myöhemmin piilottaa tämän version.
            BackgroundItem {
                id: paivitysIlmoitus
                objectName: "paivitysIlmoitus"
                width: parent.width
                height: Theme.itemSizeMedium
                visible: ikkuna.uusiVersio !== "" && ikkuna.uusiVersio !== asetukset.ohitettuVersio
                onClicked: pageStack.push(Qt.resolvedUrl("Paivitys.qml"))
                Label {
                    x: Theme.horizontalPageMargin
                    width: parent.width - 2 * x
                    anchors.verticalCenter: parent.verticalCenter
                    text: ikkuna.t("paivitysSaatavilla") + " · " + ikkuna.uusiVersio
                    color: Theme.highlightColor
                    truncationMode: TruncationMode.Fade
                }
            }

            Label {
                visible: sivu.viesti !== ""
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x
                text: sivu.viesti
                wrapMode: Text.Wrap
                color: Theme.secondaryHighlightColor
            }

            Repeater {
                model: sivu.rivit
                delegate: Column {
                    id: riviSarake
                    width: sisalto.width
                    property var rivi: modelData
                    property bool levea: rivi.kind === "resume" || rivi.kind === "nextup"
                    SectionHeader { text: sivu.rivinOtsikko(riviSarake.rivi) }
                    SilicaListView {
                        width: parent.width
                        height: contentItem.childrenRect.height > 0 ? contentItem.childrenRect.height : Theme.itemSizeHuge
                        orientation: ListView.Horizontal
                        spacing: Theme.paddingMedium
                        leftMargin: Theme.horizontalPageMargin
                        rightMargin: Theme.horizontalPageMargin
                        clip: true
                        model: riviSarake.rivi.items
                        delegate: Juliste {
                            kohde: modelData
                            levea: riviSarake.levea
                            onValittu: {
                                // Jatka katselua -rivi aloittaa toiston suoraan, kuten muissakin sovelluksissa.
                                if (riviSarake.levea && (kohde.type === "movie" || kohde.type === "episode" || kohde.type === "video"))
                                    ikkuna.katso(kohde.id, Api.alkukohta(kohde))
                                else ikkuna.avaa(kohde)
                            }
                        }
                        HorizontalScrollDecorator {}
                    }
                }
            }
        }
        VerticalScrollDecorator {}
    }

    BusyIndicator {
        anchors.centerIn: parent
        size: BusyIndicatorSize.Large
        running: !sivu.ladattu
    }
}
