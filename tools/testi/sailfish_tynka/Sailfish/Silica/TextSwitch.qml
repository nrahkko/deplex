import QtQuick 2.6
Item { width: parent ? parent.width : 0; height: 80; property string text; property string description; property bool checked; property bool automaticCheck: true; signal clicked() }
