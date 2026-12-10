import QtQuick 2.6

// Testityngä: pinon sivut luodaan oikeasti; testiohjaus komentoriviltä (--sivut).
Item {
    id: juuri
    width: 540; height: 960
    property Component initialPage
    property Component cover
    property int allowedOrientations: 15
    property int defaultAllowedOrientations: 15
    property var _pino: []
    property QtObject pageStack: QtObject {
        property int depth: juuri._pino.length
        property var currentPage: juuri._pino.length ? juuri._pino[juuri._pino.length - 1] : null
        function _luo(sivu, ominaisuudet) {
            var c = sivu && typeof sivu.createObject === "function" ? sivu : Qt.createComponent(sivu)
            if (c.status === Component.Error) { console.log("TYNKÄ-VIRHE " + c.errorString()); return null }
            var o = c.createObject(juuri, ominaisuudet || {})
            if (!o) { console.log("TYNKÄ-VIRHE luonti " + sivu); return null }
            console.log("TYNKÄ sivu " + sivu)
            return o
        }
        function _aktivoi() {
            for (var i = 0; i < juuri._pino.length; i++) { var s = juuri._pino[i]; s.visible = i === juuri._pino.length - 1; if (s.status !== undefined) s.status = i === juuri._pino.length - 1 ? 2 : 0 }
        }
        function push(sivu, ominaisuudet) { var o = _luo(sivu, ominaisuudet); if (o) { var p = juuri._pino.slice(); p.push(o); juuri._pino = p; _aktivoi() } return o }
        function pop() { var p = juuri._pino.slice(); var o = p.pop(); juuri._pino = p; if (o) o.destroy(); _aktivoi() }
        function replace(sivu, ominaisuudet) { var p = juuri._pino.slice(); var vanha = p.pop(); var o = _luo(sivu, ominaisuudet); if (o) p.push(o); juuri._pino = p; if (vanha) vanha.destroy(); _aktivoi(); return o }
        function replaceAbove(alla, sivu, ominaisuudet) {
            var vanhat = juuri._pino.slice(); var o = _luo(sivu, ominaisuudet); juuri._pino = o ? [o] : []
            for (var i = 0; i < vanhat.length; i++) vanhat[i].destroy()
            _aktivoi(); return o
        }
    }
    Component.onCompleted: {
        if (initialPage) pageStack.push(initialPage)
        if (cover) { var k = cover.createObject(juuri); k.visible = false }
        ohjaus.start()
    }
    // --sivut: sivu|json ; sivu|json ; … (pinoon vuorotellen, 2,5 s välein), sitten lopetus.
    property var _ohjelma: {
        var a = Qt.application.arguments
        var i = a.indexOf("--sivut")
        return i >= 0 ? JSON.parse(a[i + 1]) : []
    }
    property int _vaihe: 0
    Timer {
        id: ohjaus
        interval: 2500
        repeat: true
        onTriggered: {
            if (juuri._vaihe >= juuri._ohjelma.length) { console.log("TYNKÄ valmis"); Qt.quit(); return }
            var v = juuri._ohjelma[juuri._vaihe++]
            if (v.toiminto) { console.log("TYNKÄ toiminto " + v.toiminto); juuri.pageStack.currentPage[v.toiminto].apply(null, v.argumentit || []) }
            else juuri.pageStack.push(v.sivu, v.ominaisuudet || {})
        }
    }
}
