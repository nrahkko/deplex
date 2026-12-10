import QtQuick 2.6
MouseArea { width: parent ? parent.width : 0; height: 80; property bool highlighted: pressed; property bool down: pressed }
