pragma Singleton
import QtQuick 2.6
QtObject {
    property color primaryColor: "white"
    property color secondaryColor: "#aaaaaa"
    property color highlightColor: "#88ccff"
    property color secondaryHighlightColor: "#6699cc"
    property color highlightBackgroundColor: "#3366aa"
    property color highlightDimmerColor: "#112233"
    property color errorColor: "#ff4444"
    property int paddingSmall: 6
    property int paddingMedium: 12
    property int paddingLarge: 24
    property int horizontalPageMargin: 24
    property int fontSizeTiny: 16
    property int fontSizeExtraSmall: 20
    property int fontSizeSmall: 24
    property int fontSizeMedium: 28
    property int fontSizeLarge: 36
    property int fontSizeHuge: 56
    property int itemSizeExtraSmall: 60
    property int itemSizeSmall: 80
    property int itemSizeMedium: 100
    property int itemSizeLarge: 120
    property int itemSizeExtraLarge: 150
    property int itemSizeHuge: 180
    property int iconSizeLarge: 96
    function rgba(c, a) { var v = Qt.darker(c, 1.0); return Qt.rgba(v.r, v.g, v.b, a) }
}
