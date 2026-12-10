import QtQuick 2.6
Item {
    width: parent ? parent.width : 0; height: 80
    property real minimumValue: 0
    property real maximumValue: 1
    property real value: 0
    property real sliderValue: value
    property string valueText
    property string label
    property bool down: false
    signal released()
}
