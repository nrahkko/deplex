"""Samsung-sovelluksen selaintestien yhteiset apurit: tilin ja television valmistelu ja kaukosäädin näppäimistöllä.

Edellyttää: testiympäristö (tools/testi/kaynnista.sh) ja `python3 tizen/testi/valityspalvelin.py 8790`."""
import json
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "tools", "testi"))
from api_testi import FAILS, check  # noqa: E402,F401
from etatoisto_testi import HOME_PHONE, cast_play, devices, login_owner, mediatv, pair, tv, user  # noqa: E402,F401

OSOITE = os.environ.get("KEVYT", "http://127.0.0.1:8790")
KUVAT = os.environ.get("KUVAT", "/tmp/kevyt_kuvat")
PIN = "2468"
KOODI = "document.querySelector('.koodi') && /^[A-Z0-9]{4}-[A-Z0-9]{4}$/.test(document.querySelector('.koodi').textContent)"


def tili(sub, nimi, ryhmat=("role-admin",)):
    """Kirjautunut tili, jonka pääprofiililla on PIN (television profiilivalinta vaatii sen). Palauttaa (selain, me)."""
    user(sub, nimi, list(ryhmat))
    b, me = login_owner()
    st, js, _ = b.api("POST", f"/api/profiles/{me['ownerId']}/pin", {"pin": PIN}, csrf=me["csrf"])
    assert st == 200, (st, js)
    return b, me


def liita(b, me, nimi="Testin Samsung"):
    """Liittää television rajapinnalla ja valitsee pääprofiilin. Palauttaa (tunniste, laite)."""
    tunniste, laite = pair(b, me, nimi)
    st, js = tv("POST", "/api/session/profile", {"profileId": me["ownerId"], "pin": PIN}, token=tunniste)
    assert st == 200, (st, js)
    return tunniste, laite


class Televisio:
    """Sovellus selaimessa 1920×1080: näppäimet, kohdistus, näkymä, pyynnöt ja virheet."""

    def __init__(self, selain, kieli="fi-FI"):
        os.makedirs(KUVAT, exist_ok=True)
        self.ctx = selain.new_context(viewport={"width": 1920, "height": 1080}, locale=kieli)
        self.s = self.ctx.new_page()
        self.virheet, self.pyynnot = [], []
        self.s.on("pageerror", lambda e: self.virheet.append(str(e)))
        self.s.on("request", lambda r: self.pyynnot.append((r.method, r.url.replace(OSOITE, ""), r.post_data, r.headers)))

    def avaa(self, tunniste=None, laite=None):
        self.s.goto(OSOITE + "/index.html")
        if tunniste:
            self.s.evaluate("([t, l]) => { localStorage.setItem('media.token', t); localStorage.setItem('media.laite', l); }", [tunniste, laite])
            self.s.reload()
            self.s.wait_for_selector(".valikko .rivi", timeout=15000)
            self.s.wait_for_function("document.querySelectorAll('.valikko .rivi').length >= 7", timeout=15000)

    def paina(self, *napit, tauko=130):
        for n in napit:
            self.s.keyboard.press(n)
            self.s.wait_for_timeout(tauko)

    def odota(self, js, ms=15000):
        self.s.wait_for_function(js, timeout=ms)

    def teksti(self, valitsin):
        return self.s.text_content(valitsin) or ""

    def tekstit(self, valitsin):
        return self.s.eval_on_selector_all(valitsin, "l => l.map(e => e.textContent)")

    def kohd(self):
        return self.s.evaluate("(function(){var e=document.querySelector('.kohd');return e?(e.getAttribute('data-nimi')||e.textContent):null})()")

    def nakyma(self):
        return self.s.evaluate("window.MediaKevyt.Diag.rivit.filter(function(r){return r.laji==='nakyma'}).slice(-1)[0].d.nimi")

    def odota_nakyma(self, nimi, ms=15000):
        self.s.wait_for_function("(n)=>{var l=window.MediaKevyt&&window.MediaKevyt.Diag.rivit.filter(function(r){return r.laji==='nakyma'});"
                                 "return l&&l.length&&l[l.length-1].d.nimi===n}", arg=nimi, timeout=ms)

    def kohdista(self, nimi):
        """Nuolilla elementtiin, jonka data-nimi on `nimi`."""
        self.s.wait_for_selector(f'[data-nimi="{nimi}"]')
        for _ in range(30):
            nyt, kohde = self.s.evaluate("(n)=>{var a=document.querySelector('.kohd'),b=document.querySelector('[data-nimi=\"'+n+'\"]');"
                                         "var r=function(e){if(!e)return null;var q=e.getBoundingClientRect();return [q.left+q.width/2,q.top+q.height/2]};return [r(a),r(b)]}", nimi)
            if nyt == kohde:
                return
            dx, dy = kohde[0] - nyt[0], kohde[1] - nyt[1]
            self.paina(("ArrowDown" if dy > 0 else "ArrowUp") if abs(dy) > 25 else ("ArrowRight" if dx > 0 else "ArrowLeft"))
        raise AssertionError(f"kohdetta {nimi} ei tavoitettu nuolilla")

    def valitse(self, nimi):
        self.kohdista(nimi)
        self.paina("Enter", tauko=250)

    def valikko(self, nimi):
        """Päänäkymän valikon rivi (kohdistus on valikossa)."""
        self.kohdista("valikko " + nimi)

    def pin(self):
        self.odota_nakyma("pin")
        self.paina(*PIN)
        self.valitse("pin OK")
        self.s.wait_for_function("document.querySelectorAll('.valikko .rivi').length >= 7", timeout=15000)

    def toistot(self):
        return [(u, json.loads(d) if d else None) for m, u, d, _ in self.pyynnot if m == "POST" and u.startswith("/api/playback/") and not u.endswith("/report")]

    def raportit(self):
        return [json.loads(d) for _, u, d, _ in self.pyynnot if u == "/api/playback/report" and d]

    def kuva(self, nimi):
        self.s.screenshot(path=f"{KUVAT}/{nimi}.png")


def loppu(nimi):
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print(f"{nimi}: kaikki tarkistukset läpi.")
