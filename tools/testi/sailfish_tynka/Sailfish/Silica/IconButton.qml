import QtQuick 2.6
Item {
    width: 80; height: 80
    property alias icon: kuva
    signal clicked()
    IkoniTynka { id: kuva }
}
