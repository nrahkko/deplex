#!/usr/bin/env python3
"""Profiilin avaus pääsyavaimella (beta.58; päätös 10.11.2026, valinta B).

Ohjelmallinen todentaja (P-256 ja Ed25519, `cryptography`-kirjasto) jäljittelee selaimen WebAuthnia.

  A1. Lisäys vaatii oman auki olevan PIN-profiilin ja tuoreen PIN-koodin; PIN-kooditon profiili → 400
  A2. Lisäys: luontiasetukset (rp, user, alg, UV vaaditaan), tallennus, sama avain toiseen kertaan → 409
  A3. Lisäyksen hylkäykset: väärä alkuperä, väärä tyyppi, UV puuttuu, väärä rp_id, avain ei vastaa algoritmia,
      käytetty haaste
  A4. Profiililistan hasPasskey (vain avaimellinen PIN-profiili)
  A5. Avaus: profiili aukeaa avaimella, PIN tuore; haaste kertakäyttöinen; väärä allekirjoitus, toisen profiilin
      haaste, väärä tyyppi, toisen istunnon haaste → 403; laskurin pitää kasvaa, jos se ei ole 0
  A6. Lukittu profiili (väärät PIN-yritykset) aukeaa avaimella, ja lukitus nollautuu
  A7. PIN-vahvistus (/api/session/pin) avaimella
  A8. Laitteen istunto (televisio) ei saa avainhaastetta
  A9. Poisto ja audit-loki
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import base64
import hashlib
import json
import os
import sys
import time

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec, ed25519

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, Browser, check, ydin_log_count  # noqa: E402
from etatoisto_testi import pair, psql, tv, user  # noqa: E402

ORIGIN = "http://localhost:8080"
RP = "localhost"
PIN = "2468"


def b64(b):
    return base64.urlsafe_b64encode(b).rstrip(b"=").decode()


def pura(s):
    return base64.urlsafe_b64decode(s + "=" * (-len(s) % 4))


class Todentaja:
    def __init__(self, laji="es256"):
        self.laji = laji
        if laji == "es256":
            self.k = ec.generate_private_key(ec.SECP256R1())
            self.alg = -7
        else:
            self.k = ed25519.Ed25519PrivateKey.generate()
            self.alg = -8
        self.cred = os.urandom(32)
        self.laskuri = 0

    def spki(self):
        return self.k.public_key().public_bytes(serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo)

    def sign(self, msg):
        if self.laji == "es256":
            return self.k.sign(msg, ec.ECDSA(hashes.SHA256()))
        return self.k.sign(msg)


def cd(tyyppi, challenge, origin=ORIGIN, **extra):
    return json.dumps({"type": tyyppi, "challenge": challenge, "origin": origin, **extra}).encode()


def ad(flags=0x05, laskuri=0, rp=RP):
    return hashlib.sha256(rp.encode()).digest() + bytes([flags]) + laskuri.to_bytes(4, "big")


def rekisteroi(b, me, pid, t, *, origin=ORIGIN, tyyppi="webauthn.create", flags=0x45, rp=RP, alg=None, haaste=None, spki=None):
    st, o, _ = b.api("POST", f"/api/profiles/{pid}/avaimet/alku", {}, csrf=me["csrf"])
    if st != 200:
        return st, o, None
    h = haaste or o["haaste"]
    body = {
        "haaste": h,
        "credentialId": b64(t.cred),
        "clientDataJson": b64(cd(tyyppi, o["publicKey"]["challenge"], origin)),
        "authenticatorData": b64(ad(flags, 0, rp)),
        "publicKey": b64(spki or t.spki()),
        "alg": alg if alg is not None else t.alg,
        "nimi": "Testi-iPhone",
    }
    st, js, _ = b.api("POST", f"/api/profiles/{pid}/avaimet", body, csrf=me["csrf"])
    return st, js, o


def vahvistus(b, me, pid, t, *, tyyppi="webauthn.get", laskuri=None, rikki=False, haaste_json=None):
    st, o, _ = b.api("POST", "/api/session/profile/avain", {"profileId": pid}, csrf=me["csrf"])
    if st != 200:
        return st, o
    o = haaste_json or o
    if laskuri is None:
        laskuri = t.laskuri
    c = cd(tyyppi, o["publicKey"]["challenge"])
    a = ad(0x05, laskuri)
    sig = t.sign(a + hashlib.sha256(c).digest())
    if rikki:
        sig = t.sign(b"jotain muuta")
    return 200, {
        "haaste": o["haaste"],
        "credentialId": b64(t.cred),
        "clientDataJson": b64(c),
        "authenticatorData": b64(a),
        "signature": b64(sig),
    }


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    user("testi-sub-avain", "Avain Testi", ["role-admin"])
    b = Browser()
    b.login()
    st, me, _ = b.api("GET", "/api/me")
    owner = me["ownerId"]
    st, me, _ = b.api("POST", "/api/session/profile", {"profileId": owner}, csrf=me["csrf"])
    check("pääprofiili auki ensikirjautumisella", st == 200 and me["profile"]["id"] == owner, (st, me))
    t = Todentaja()

    print("A1. Lisäyksen ehdot")
    check("me.profile.hasPin = false ennen PIN-koodia", me["profile"].get("hasPin") is False, me["profile"])
    st, js, _ = rekisteroi(b, me, owner, t)
    check("PIN-kooditon profiili → 400", st == 400, (st, js))
    st, js, _ = b.api("POST", f"/api/profiles/{owner}/pin", {"pin": PIN}, csrf=me["csrf"])
    check("pääprofiilin PIN asetettu", st == 200, (st, js))
    st, me, _ = b.api("GET", "/api/me")
    check("me.profile.hasPin = true", me["profile"].get("hasPin") is True)
    st, lapsi, _ = b.api("POST", "/api/profiles", {"name": "Lapset", "kind": "child", "avatarColor": "#44aa77"}, csrf=me["csrf"])
    lapsi_id = (lapsi or {}).get("id") or (lapsi or {}).get("profile", {}).get("id")
    check("lapsiprofiili luotu", st in (200, 201) and lapsi_id, (st, lapsi))
    st, js, _ = b.api("POST", f"/api/profiles/{lapsi_id}/avaimet/alku", {}, csrf=me["csrf"])
    check("toisen profiilin avain → 403", st == 403, (st, js))
    psql(f"update session set pin_verified_at = now() - interval '2 hours' where active_profile_id = '{owner}'")
    st, js, _ = b.api("POST", f"/api/profiles/{owner}/avaimet/alku", {}, csrf=me["csrf"])
    check("vanha PIN-vahvistus → 403 pin_required", st == 403 and js.get("error") == "pin_required", (st, js))
    st, me, _ = b.api("POST", "/api/session/pin", {"pin": PIN}, csrf=me["csrf"])
    check("PIN vahvistettu uudelleen", st == 200 and me["pinFresh"], (st, me))

    print("A2. Lisäys")
    st, o, _ = b.api("POST", f"/api/profiles/{owner}/avaimet/alku", {}, csrf=me["csrf"])
    pk = (o or {}).get("publicKey", {})
    check("luontiasetukset: rp localhost, user.id = profiili, UV vaaditaan",
          st == 200 and pk.get("rp", {}).get("id") == RP and pura(pk["user"]["id"]).hex() == owner.replace("-", "")
          and pk["authenticatorSelection"]["userVerification"] == "required"
          and {p["alg"] for p in pk["pubKeyCredParams"]} == {-7, -8, -257} and pk["excludeCredentials"] == [], (st, o))
    st, js, _ = rekisteroi(b, me, owner, t)
    check("ES256-avain tallennettu", st == 200 and js.get("nimi") == "Testi-iPhone", (st, js))
    st, js, o = rekisteroi(b, me, owner, t)
    check("sama avain uudelleen → 409", st == 409, (st, js))
    check("excludeCredentials sisältää avaimen", o and [c["id"] for c in o["publicKey"]["excludeCredentials"]] == [b64(t.cred)], o)
    t2 = Todentaja("ed25519")
    st, js, _ = rekisteroi(b, me, owner, t2)
    check("Ed25519-avain tallennettu", st == 200, (st, js))

    print("A3. Lisäyksen hylkäykset")
    for nimi, kw, odotus in [
        ("väärä alkuperä", {"origin": "https://evil.example"}, 400),
        ("väärä tyyppi", {"tyyppi": "webauthn.get"}, 400),
        ("UV puuttuu", {"flags": 0x41}, 400),
        ("väärä rp_id", {"rp": "evil.example"}, 400),
        ("avain ei vastaa algoritmia", {"alg": -8}, 400),
        ("tuntematon algoritmi", {"alg": -35}, 400),
        ("rikkinäinen avain", {"spki": b"\x30\x03\x02\x01\x00"}, 400),
    ]:
        st, js, _ = rekisteroi(b, me, owner, Todentaja(), **kw)
        check(f"{nimi} → {odotus}", st == odotus, (st, js))
    st, o, _ = b.api("POST", f"/api/profiles/{owner}/avaimet/alku", {}, csrf=me["csrf"])
    st, js, _ = rekisteroi(b, me, owner, Todentaja(), haaste="olematon")
    check("tuntematon haaste → 403", st == 403, (st, js))
    st, avaimet, _ = b.api("GET", f"/api/profiles/{owner}/avaimet")
    check("listalla kaksi avainta", st == 200 and len(avaimet["avaimet"]) == 2, (st, avaimet))

    print("A4. Profiililista")
    st, pl, _ = b.api("GET", "/api/profiles")
    hp = {p["id"]: p.get("hasPasskey") for p in pl["profiles"]}
    check("hasPasskey: pääprofiili kyllä, lapsi ei", hp.get(owner) is True and hp.get(lapsi_id) is False, hp)

    print("A5. Avaus")
    st, me, _ = b.api("DELETE", "/api/session/profile", csrf=me["csrf"])
    check("profiili suljettu", st == 200 and me["profile"] is None)
    st, js, _ = b.api("POST", "/api/session/profile", {"profileId": owner}, csrf=me["csrf"])
    check("ilman PIN-koodia → pin_required", st == 403 and js.get("error") == "pin_required", (st, js))
    st, o, _ = b.api("POST", "/api/session/profile/avain", {"profileId": lapsi_id}, csrf=me["csrf"])
    check("avaimeton profiili → 404", st == 404, (st, o))
    st, v = vahvistus(b, me, owner, t)
    st, uusi, _ = b.api("POST", "/api/session/profile", {"profileId": owner, "avain": v}, csrf=me["csrf"])
    check("profiili aukesi avaimella, PIN tuore", st == 200 and uusi["profile"]["id"] == owner and uusi["pinFresh"], (st, uusi))
    me = uusi or me
    b.api("DELETE", "/api/session/profile", csrf=me["csrf"])
    st, js, _ = b.api("POST", "/api/session/profile", {"profileId": owner, "avain": v}, csrf=me["csrf"])
    check("sama vahvistus toiseen kertaan → 403", st == 403, (st, js))
    st, v2 = vahvistus(b, me, owner, t2)
    st, js, _ = b.api("POST", "/api/session/profile", {"profileId": owner, "avain": v2}, csrf=me["csrf"])
    check("Ed25519-avain avaa", st == 200, (st, js))
    b.api("DELETE", "/api/session/profile", csrf=me["csrf"])
    st, v = vahvistus(b, me, owner, t, rikki=True)
    st, js, _ = b.api("POST", "/api/session/profile", {"profileId": owner, "avain": v}, csrf=me["csrf"])
    check("väärä allekirjoitus → 403", st == 403, (st, js))
    st, v = vahvistus(b, me, owner, t, tyyppi="webauthn.create")
    st, js, _ = b.api("POST", "/api/session/profile", {"profileId": owner, "avain": v}, csrf=me["csrf"])
    check("väärä tyyppi → 403", st == 403, (st, js))
    # Toisen istunnon haaste (sama tili, toinen selain).
    b2 = Browser()
    b2.login()
    st, me2, _ = b2.api("GET", "/api/me")
    st, o2, _ = b2.api("POST", "/api/session/profile/avain", {"profileId": owner}, csrf=me2["csrf"])
    st, v = vahvistus(b, me, owner, t, haaste_json=o2)
    st, js, _ = b.api("POST", "/api/session/profile", {"profileId": owner, "avain": v}, csrf=me["csrf"])
    check("toisen istunnon haaste → 403", st == 403, (st, js))
    # Laskuri: kun avain antaa laskurin, sen pitää kasvaa.
    st, v = vahvistus(b, me, owner, t, laskuri=5)
    st, js, _ = b.api("POST", "/api/session/profile", {"profileId": owner, "avain": v}, csrf=me["csrf"])
    check("laskuri 5 → avautuu", st == 200, (st, js))
    b.api("DELETE", "/api/session/profile", csrf=me["csrf"])
    st, v = vahvistus(b, me, owner, t, laskuri=5)
    st, js, _ = b.api("POST", "/api/session/profile", {"profileId": owner, "avain": v}, csrf=me["csrf"])
    check("sama laskuri uudelleen (kloonattu avain?) → 403", st == 403, (st, js))
    check("laskuri tallessa", psql(f"select sign_count from profile_passkey where credential_id = decode('{t.cred.hex()}', 'hex')") == "5")

    print("A6. Lukittu profiili")
    for _ in range(5):
        b.api("POST", "/api/session/profile", {"profileId": owner, "pin": "0000"}, csrf=me["csrf"])
    st, js, _ = b.api("POST", "/api/session/profile", {"profileId": owner, "pin": PIN}, csrf=me["csrf"])
    check("viidennen väärän jälkeen lukittu", st == 423 or js.get("error") == "locked", (st, js))
    t.laskuri = 6
    st, v = vahvistus(b, me, owner, t)
    st, uusi, _ = b.api("POST", "/api/session/profile", {"profileId": owner, "avain": v}, csrf=me["csrf"])
    check("lukittu profiili aukeaa avaimella", st == 200, (st, uusi))
    check("lukitus nollattu", psql(f"select coalesce(pin_locked_until::text, '-') || '|' || failed_pin_attempts from profile where id = '{owner}'") == "-|0")
    me = uusi or me

    print("A7. PIN-vahvistus avaimella")
    psql(f"update session set pin_verified_at = now() - interval '2 hours' where active_profile_id = '{owner}'")
    st, me, _ = b.api("GET", "/api/me")
    check("PIN ei tuore", me["pinFresh"] is False)
    t.laskuri = 7
    st, v = vahvistus(b, me, owner, t)
    st, me, _ = b.api("POST", "/api/session/pin", {"avain": v}, csrf=me["csrf"])
    check("PIN-vahvistus avaimella → tuore", st == 200 and me["pinFresh"], (st, me))
    st, js, _ = b.api("POST", "/api/session/pin", {}, csrf=me["csrf"])
    check("tyhjä vahvistus → pin_required", st == 403 and js.get("error") == "pin_required", (st, js))

    print("A8. Laitteen istunto")
    token, _ = pair(b, me, "Avaintelkkari")
    st, js = tv("POST", "/api/session/profile/avain", {"profileId": owner}, token=token)
    check("televisio ei saa avainhaastetta → 403", st == 403, (st, js))
    st, js = tv("GET", "/api/profiles", token=token)
    check("televisiolle hasPasskey = false", st == 200 and all(p.get("hasPasskey") is False for p in js["profiles"]), (st, js))

    print("A9. Poisto ja audit")
    st, avaimet, _ = b.api("GET", f"/api/profiles/{owner}/avaimet")
    check("kaytetty-aika näkyy", all(a["kaytetty"] for a in avaimet["avaimet"]), avaimet)
    for a in avaimet["avaimet"]:
        st, js, _ = b.api("DELETE", f"/api/profiles/{owner}/avaimet/{a['id']}", csrf=me["csrf"])
        check(f"avain {a['nimi']} poistettu", st == 200, (st, js))
    st, js, _ = b.api("DELETE", f"/api/profiles/{owner}/avaimet/{avaimet['avaimet'][0]['id']}", csrf=me["csrf"])
    check("poistettu uudelleen → 404", st == 404, (st, js))
    st, pl, _ = b.api("GET", "/api/profiles")
    check("hasPasskey poistui", all(not p.get("hasPasskey") for p in pl["profiles"]))
    rivit = psql("select event || ':' || count(*) from audit_log where event like 'passkey_%' group by event order by event")
    check("audit: add 2, remove 2, unlock 5", rivit.split("\n") == ["passkey_add:2", "passkey_remove:2", "passkey_unlock:5"], rivit)

    print(f"\nTulos: {'kaikki OK' if not FAILS else str(len(FAILS)) + ' virhettä: ' + ', '.join(FAILS)}")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
