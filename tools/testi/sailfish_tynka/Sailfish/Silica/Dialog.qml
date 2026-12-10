import QtQuick 2.6
Page {
    property bool canAccept: true
    signal accepted()
    signal rejected()
    function accept() { if (canAccept) accepted() }
    function reject() { rejected() }
}
