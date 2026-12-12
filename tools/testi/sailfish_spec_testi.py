#!/usr/bin/env python3
"""Sailfish-paketin riippuvuudet (0.32.1).

0.23.0–0.32.0:n RPM vaati pakettia nemo-qml-plugin-keepalive, jota Sailfish OS:ssä ei ole (Nemo.KeepAlive on
paketissa libkeepalive), joten pkcon install-local kaatui: "nothing provides 'nemo-qml-plugin-keepalive'".
Tämä testi tarkistaa ilman SDK:ta, että
  S1. spec-tiedoston jokainen Requires on Harbourin sallittujen riippuvuuksien listalla
      (https://docs.sailfishos.org/Develop/Apps/Harbour/Allowed_APIs/), ja
  S2. jokaisella QML-importilla on sitä vastaava paketti Requires-riveillä.
Oikea asennettavuus tarkistetaan CI:ssä SDK-kontissa (zypper --dry-run).
"""
import glob, re, sys

SALLITUT = {
    "sailfishsilica-qt5", "libsailfishapp", "mapplauncherd-booster-silica-qt5", "libkeepalive", "libkeepalive-glib",
    "qt5-qtmultimedia", "qt5-qtmultimedia-plugin-audio-pulseaudio", "qt5-qtdeclarative-import-multimedia",
    "qt5-qtdeclarative-import-xmllistmodel", "qt5-qtdeclarative-import-folderlistmodel",
    "qt5-qtdeclarative-import-localstorageplugin", "qt5-qtdeclarative-import-websockets",
    "qt5-qtdeclarative-import-sensors", "qt5-qtdeclarative-import-models2", "qt5-qtsvg", "qt5-qtgraphicaleffects",
    "qt5-qtwebsockets", "qt5-qtpositioning", "qt5-qtlocation", "nemo-qml-plugin-notifications-qt5",
    "nemo-qml-plugin-dbus-qt5", "nemo-qml-plugin-configuration-qt5", "nemo-qml-plugin-thumbnailer-qt5", "mlite-qt5",
}
# QML-moduuli -> paketti, jonka pitää olla Requires-riveillä (None = tulee Silican tai Qt:n perusosien mukana).
IMPORTIT = {
    "QtQuick": None, "Sailfish.Silica": "sailfishsilica-qt5", "Nemo.KeepAlive": "libkeepalive",
    "QtMultimedia": "qt5-qtdeclarative-import-multimedia", "Nemo.Notifications": "nemo-qml-plugin-notifications-qt5",
    "Nemo.Configuration": "nemo-qml-plugin-configuration-qt5", "Nemo.DBus": "nemo-qml-plugin-dbus-qt5",
    "QtQuick.LocalStorage": "qt5-qtdeclarative-import-localstorageplugin",
}
virheet = []
spec = open("sailfish/rpm/harbour-deplex.spec", encoding="utf-8").read()
vaatii = [r.split()[0] for r in re.findall(r"^Requires:\s*(.+)$", spec, re.M)]
for v in vaatii:
    if v not in SALLITUT:
        virheet.append(f"S1: Requires {v} ei ole Harbourin sallittujen riippuvuuksien listalla")
moduulit = set()
for f in glob.glob("sailfish/qml/**/*.qml", recursive=True):
    for m in re.findall(r"^import\s+([A-Z][\w.]*)\s+\d", open(f, encoding="utf-8").read(), re.M):
        moduulit.add(m)
for m in sorted(moduulit):
    if m not in IMPORTIT:
        virheet.append(f"S2: QML-import {m}: pakettia ei tunneta, lisää se tähän testiin ja spec-tiedostoon")
    elif IMPORTIT[m] and IMPORTIT[m] not in vaatii:
        virheet.append(f"S2: QML-import {m} vaatii paketin {IMPORTIT[m]}, jota spec ei vaadi")
print(f"Requires: {', '.join(vaatii)}")
print(f"QML-importit: {', '.join(sorted(moduulit))}")
if virheet:
    print("\n".join(virheet)); sys.exit(1)
print("Sailfish-paketin riippuvuudet kunnossa.")
