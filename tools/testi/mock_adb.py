"""0.25.0: Android TV:n ADB-jäljitelmä työpöytäsovelluksen TV-asentimen testiin (tv_asennin_e2e.py).

Toteuttaa ADB-viestiprotokollan laitteen puolen sen verran kuin asennin tarvitsee:
  CNXN → AUTH (token) → allekirjoitus tarkistetaan tunnetulla julkisella avaimella → muuten AUTH (julkinen avain)
  → "käyttäjä hyväksyy" MOCK_ADB_VIIVE sekunnin kuluttua (tai hylkää: MOCK_ADB_HYLKAA=1) → CNXN
  OPEN exec:cmd package 'install' -S N  → vastaanottaa N tavua, vastaa "Success"
  OPEN shell:<komento>                 → kirjaa komennon
Kirjaa tapahtumat tiedostoon $MOCK_ADB_LOKI (JSON): yhteydet, hyväksytyt avaimet, asennetun APK:n SHA-256, komennot.
Käyttö: python3 mock_adb.py <portti>
"""
import hashlib
import json
import os
import socket
import struct
import sys
import threading
import time

CNXN, AUTH, OPEN, OKAY, CLSE, WRTE = 0x4E584E43, 0x48545541, 0x4E45504F, 0x59414B4F, 0x45534C43, 0x45545257
LOKI = os.environ.get("MOCK_ADB_LOKI", "/tmp/mock_adb.json")
VIIVE = float(os.environ.get("MOCK_ADB_VIIVE", "1"))
TILA = {"yhteydet": 0, "hyvaksytyt": [], "asennukset": [], "komennot": [], "hylatyt": 0}
lukko = threading.Lock()


def kirjaa():
    with lukko, open(LOKI, "w") as f:
        json.dump(TILA, f)


def laheta(s, cmd, a0, a1, data=b""):
    s.sendall(struct.pack("<6I", cmd, a0, a1, len(data), sum(data) & 0xFFFFFFFF, cmd ^ 0xFFFFFFFF) + data)


def lue(s):
    h = b""
    while len(h) < 24:
        b = s.recv(24 - len(h))
        if not b:
            raise EOFError
        h += b
    cmd, a0, a1, n, _, magic = struct.unpack("<6I", h)
    assert magic == cmd ^ 0xFFFFFFFF, "magic"
    data = b""
    while len(data) < n:
        b = s.recv(n - len(data))
        if not b:
            raise EOFError
        data += b
    return cmd, a0, a1, data


def avain_luku(pub):
    """Androidin julkisen avaimen muoto (base64 + nimi) → (n, e)."""
    import base64
    raaka = base64.b64decode(pub.split(b" ")[0].strip(b"\0"))
    sanat, _n0inv = struct.unpack("<II", raaka[:8])
    n = int.from_bytes(raaka[8:8 + sanat * 4], "little")
    e = struct.unpack("<I", raaka[8 + sanat * 8:8 + sanat * 8 + 4])[0]
    return n, e


def tarkista(allekirjoitus, token, avain):
    """RSA PKCS#1 v1.5 SHA-1 -allekirjoitus (ADB allekirjoittaa tokenin valmiina SHA-1-tiivisteenä)."""
    n, e = avain
    m = pow(int.from_bytes(allekirjoitus, "big"), e, n).to_bytes((n.bit_length() + 7) // 8, "big")
    digestinfo = bytes.fromhex("3021300906052b0e03021a05000414")
    return m.endswith(digestinfo + token)


def palvele(s):
    with lukko:
        TILA["yhteydet"] += 1
    kirjaa()
    banneri = b"device::ro.product.name=mocktv;ro.product.model=Mock TV;ro.product.device=mock;features=cmd\0"
    cmd, *_ = lue(s)
    assert cmd == CNXN
    token = os.urandom(20)
    laheta(s, AUTH, 1, 0, token)
    while True:
        cmd, a0, _, data = lue(s)
        assert cmd == AUTH
        if a0 == 2:
            if any(tarkista(data, token, tuple(k)) for k in TILA["hyvaksytyt"]):
                break
            token = os.urandom(20)
            laheta(s, AUTH, 1, 0, token)
        elif a0 == 3:
            time.sleep(VIIVE)
            if os.environ.get("MOCK_ADB_HYLKAA") == "1":
                with lukko:
                    TILA["hylatyt"] += 1
                kirjaa()
                s.close()
                return
            with lukko:
                TILA["hyvaksytyt"].append(list(avain_luku(data)))
            kirjaa()
            break
    laheta(s, CNXN, 0x01000000, 256 * 1024, banneri)
    virrat = {}
    oma = 1
    while True:
        try:
            cmd, a0, a1, data = lue(s)
        except EOFError:
            return
        if cmd == OPEN:
            palvelu = data.rstrip(b"\0").decode()
            paikallinen = a0
            virta = {"palvelu": palvelu, "tunniste": oma, "data": b"", "koko": None}
            oma += 1
            virrat[virta["tunniste"]] = virta
            laheta(s, OKAY, virta["tunniste"], paikallinen)
            virta["paikallinen"] = paikallinen
            if palvelu.startswith("exec:cmd package 'install'"):
                virta["koko"] = int(palvelu.rsplit("-S ", 1)[1])
            elif palvelu.startswith("shell:"):
                with lukko:
                    TILA["komennot"].append(palvelu[6:])
                kirjaa()
                laheta(s, WRTE, virta["tunniste"], paikallinen, b"Events injected: 1\n")
                laheta(s, CLSE, virta["tunniste"], paikallinen)
            else:
                laheta(s, CLSE, virta["tunniste"], paikallinen)
        elif cmd == WRTE:
            virta = virrat.get(a1)
            laheta(s, OKAY, a1, a0)
            if virta and virta["koko"] is not None:
                virta["data"] += data
                if len(virta["data"]) >= virta["koko"]:
                    with lukko:
                        TILA["asennukset"].append(hashlib.sha256(virta["data"]).hexdigest())
                    kirjaa()
                    laheta(s, WRTE, virta["tunniste"], virta["paikallinen"], b"Success\n")
                    laheta(s, CLSE, virta["tunniste"], virta["paikallinen"])
        elif cmd in (OKAY, CLSE):
            pass


def main():
    portti = int(sys.argv[1]) if len(sys.argv) > 1 else 5555
    kirjaa()
    k = socket.socket()
    k.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    k.bind(("127.0.0.1", portti))
    k.listen(4)
    while True:
        s, _ = k.accept()
        threading.Thread(target=lambda: _turvallinen(s), daemon=True).start()


def _turvallinen(s):
    try:
        palvele(s)
    except Exception as e:  # noqa: BLE001 — jäljitelmä: yhteyden virhe kirjataan, palvelin jatkaa
        print("mock_adb:", e, file=sys.stderr)
    finally:
        try:
            s.close()
        except OSError:
            pass


if __name__ == "__main__":
    main()
