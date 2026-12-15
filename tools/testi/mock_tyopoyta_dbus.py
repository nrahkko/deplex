#!/usr/bin/python3.12
"""0.40.0: työpöydän D-Bus-palvelujen jäljitelmät jarjestelma_e2e.py:lle (ajetaan dbus-run-session-istunnossa).

- org.freedesktop.ScreenSaver: Inhibit palauttaa evästeen, UnInhibit vapauttaa (kirjataan)
- org.freedesktop.Notifications: Notify kirjataan (sovellus, otsikko, teksti, vihjeet)
- org.kde.StatusNotifierWatcher: vain nimi (ilmoitusalue "näkyy"); RegisterStatusNotifierItem hyväksytään

Kirjaus JSON-tiedostoon (MOCK_DBUS_LOKI). Tarvitsee järjestelmän Pythonin gi-kirjaston (python3.12).
"""
import json
import os
import sys

import gi

gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib  # noqa: E402

LOKI = os.environ.get("MOCK_DBUS_LOKI", "/tmp/mock-dbus.json")
TILA = {"inhibit": [], "uninhibit": [], "notify": [], "sni": []}

XML = """<node>
<interface name="org.freedesktop.ScreenSaver">
 <method name="Inhibit"><arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="out" type="u"/></method>
 <method name="UnInhibit"><arg direction="in" type="u"/></method>
</interface>
<interface name="org.freedesktop.Notifications">
 <method name="Notify"><arg direction="in" type="s"/><arg direction="in" type="u"/><arg direction="in" type="s"/><arg direction="in" type="s"/>
  <arg direction="in" type="s"/><arg direction="in" type="as"/><arg direction="in" type="a{sv}"/><arg direction="in" type="i"/><arg direction="out" type="u"/></method>
 <method name="GetCapabilities"><arg direction="out" type="as"/></method>
 <method name="GetServerInformation"><arg direction="out" type="s"/><arg direction="out" type="s"/><arg direction="out" type="s"/><arg direction="out" type="s"/></method>
</interface>
<interface name="org.kde.StatusNotifierWatcher">
 <method name="RegisterStatusNotifierItem"><arg direction="in" type="s"/></method>
 <method name="RegisterStatusNotifierHost"><arg direction="in" type="s"/></method>
 <property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
 <property name="ProtocolVersion" type="i" access="read"/>
 <property name="RegisteredStatusNotifierItems" type="as" access="read"/>
</interface>
</node>"""


def tallenna():
    with open(LOKI, "w") as f:
        json.dump(TILA, f)


def kutsu(conn, sender, path, iface, method, params, inv):
    p = params.unpack()
    if method == "Inhibit":
        TILA["inhibit"].append(list(p))
        inv.return_value(GLib.Variant("(u)", (len(TILA["inhibit"]),)))
    elif method == "UnInhibit":
        TILA["uninhibit"].append(p[0])
        inv.return_value(None)
    elif method == "Notify":
        TILA["notify"].append({"app": p[0], "ikoni": p[2], "otsikko": p[3], "teksti": p[4], "vihjeet": {k: str(v) for k, v in p[6].items()}})
        inv.return_value(GLib.Variant("(u)", (len(TILA["notify"]),)))
    elif method == "GetCapabilities":
        inv.return_value(GLib.Variant("(as)", (["body"],)))
    elif method == "GetServerInformation":
        inv.return_value(GLib.Variant("(ssss)", ("mock", "deplex", "1", "1.2")))
    elif method == "RegisterStatusNotifierItem":
        TILA["sni"].append(p[0])
        inv.return_value(None)
    else:
        inv.return_value(None)
    tallenna()


def ominaisuus(conn, sender, path, iface, name):
    return {"IsStatusNotifierHostRegistered": GLib.Variant("b", True), "ProtocolVersion": GLib.Variant("i", 0),
            "RegisteredStatusNotifierItems": GLib.Variant("as", TILA["sni"])}.get(name)


def main():
    solmu = Gio.DBusNodeInfo.new_for_xml(XML)
    c = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    for nimi, polku in (("org.freedesktop.ScreenSaver", "/org/freedesktop/ScreenSaver"),
                        ("org.freedesktop.Notifications", "/org/freedesktop/Notifications"),
                        ("org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher")):
        c.register_object(polku, solmu.lookup_interface(nimi), kutsu, ominaisuus, None)
        Gio.bus_own_name_on_connection(c, nimi, Gio.BusNameOwnerFlags.NONE, None, None)
    tallenna()
    print("valmis", flush=True)
    GLib.MainLoop().run()


if __name__ == "__main__":
    sys.exit(main())
