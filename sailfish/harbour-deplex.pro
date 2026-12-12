# Deplex Sailfish OS -sovellus. Rakennetaan Sailfish SDK:lla tai CI:ssä (coderus/github-sfos-build).
TARGET = harbour-deplex
VERSION = 0.31.0

CONFIG += sailfishapp c++14
QT += network qml quick

DEFINES += DEPLEX_VERSIO=\\\"$$VERSION\\\"

SOURCES += src/harbour-deplex.cpp
HEADERS += src/asetukset.h src/lataaja.h src/paivitys.h src/verkko.h

DISTFILES += \
    qml/harbour-deplex.qml \
    qml/cover/*.qml \
    qml/pages/*.qml \
    qml/components/*.qml \
    qml/js/*.js \
    rpm/harbour-deplex.spec \
    harbour-deplex.desktop

SAILFISHAPP_ICONS = 86x86 108x108 128x128 172x172
