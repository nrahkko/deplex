"""Osoitteiden tarkistus: palvelinta ei saa käyttää sisäverkon tutkimiseen.

Omalla koneella (ei moottoritilaa) kaikki http(s)-osoitteet kelpaavat kuten
ennenkin. Moottoritilassa, eli toisen palvelun takana, osoitteen pitää johtaa
julkiseen verkkoon: kodin sisäverkko, mesh (100.64.0.0/10), localhost ja muut
erikoisosoitteet hylätään.
"""
from __future__ import annotations

import ipaddress
import socket
from urllib.parse import urlsplit

from .config import config


def osoitevirhe(url: str) -> str:
    """Palauttaa selityksen, jos osoitetta ei saa käyttää; tyhjä, jos se kelpaa."""
    try:
        parts = urlsplit(url)
        port = parts.port
    except ValueError:
        return "Osoite on virheellinen"
    if parts.scheme not in ("http", "https") or not parts.hostname:
        return "Osoitteen pitää alkaa http:// tai https://"
    if not config.get("engine"):
        return ""
    if parts.username or parts.password:
        return "Osoitteessa ei saa olla käyttäjätunnusta"
    host = parts.hostname.lower()
    allowed = {h.strip().lower() for h in str(config.get("allowed_hosts") or "").split(",") if h.strip()}
    if host in allowed:
        return ""
    try:
        infos = socket.getaddrinfo(host, port or (443 if parts.scheme == "https" else 80),
                                   type=socket.SOCK_STREAM)
    except (socket.gaierror, UnicodeError, OSError):
        return "Osoitteen nimeä ei voitu selvittää"
    for info in infos:
        try:
            ip = ipaddress.ip_address(str(info[4][0]).split("%")[0])
        except ValueError:
            return "Osoite on virheellinen"
        if not ip.is_global:
            return "Osoite johtaa sisäverkkoon tai erikoisosoitteeseen"
    return ""
