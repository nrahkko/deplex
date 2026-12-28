#!/usr/bin/env python3
"""Samsung-sovelluksen ohjelmaopas kaukosäätimellä: listan ylin rivi, aikaikkunan liike, tuleva ja päättynyt ohjelma,
katselu ja paluu katsotun kanavan kohdalle. Ks. apurit.py."""
from playwright.sync_api import sync_playwright

from apurit import Televisio, check, liita, loppu, tili


def main():
    b, me = tili("testi-sub-aino", "Aino Testi")
    tunniste, laite = liita(b, me)
    with sync_playwright() as p:
        t = Televisio(p.chromium.launch())
        s = t.s
        t.avaa(tunniste, laite)
        t.valikko("Suora TV")
        s.wait_for_selector(".opasrivi")
        t.paina("ArrowRight")
        check("kohdistus alkaa ensimmäisestä kanavasta", (t.kohd() or "").startswith("kanava 1 "), t.kohd())
        t.paina("ArrowUp")
        check("ylös: Ohjelmaopas", t.kohd() == "Ohjelmaopas", t.kohd())
        t.kuva("o1_lista")
        t.paina("Enter")
        s.wait_for_selector(".opasSolu.nyt.valittu")
        check("opas aukeaa nykyiseen ohjelmaan", t.nakyma() == "opas" and "Yle TV1" in t.teksti(".opasKanava"), t.teksti(".opasTiedot"))
        check("aikajana ja nykyhetken viiva", s.locator(".opasAika").count() == 5 and s.locator(".opasNyt").count() == 1)
        t.kuva("o2_opas")
        eka = t.teksti(".opasTiedot")
        t.paina("ArrowRight")
        check("oikealle: seuraava ohjelma", t.teksti(".opasTiedot") != eka, t.teksti(".opasTiedot"))
        t.paina("Enter")
        check("tuleva ohjelma ei käynnisty, kertoo alkamisajan", "Alkaa" in t.teksti(".opasHuomio") and " klo " in t.teksti(".opasHuomio")
              and not s.evaluate("document.body.classList.contains('toisto')"), t.teksti(".opasTiedot"))
        alku = t.teksti(".opasAika")
        t.paina(*["ArrowRight"] * 25)
        check("ikkuna liikkuu eteenpäin", t.teksti(".opasAika") != alku or "Tänään" not in t.teksti(".opasPaiva"), t.teksti(".opasAjat"))
        t.paina(*["ArrowLeft"] * 45)
        check("taakse vain oppaan alkuun", s.locator(".opasNyt").count() == 1, t.teksti(".opasAjat"))
        t.paina("ArrowDown", "ArrowDown")
        check("alas: kolmas kanava", "MTV3" in t.teksti(".opasKanava"), t.teksti(".opasKanava"))
        t.paina(*["ArrowDown"] * 20)
        check("viimeinen rivi näkyy", s.locator(".opasRivi.oma").count() == 1, t.teksti(".opasKanava"))
        t.paina(*["ArrowUp"] * 25)
        for _ in range(4):
            if s.locator(".opasSolu.nyt.valittu").count():
                break
            t.paina("ArrowRight")
        t.paina("Enter")
        t.odota("document.body.classList.contains('toisto')")
        check("OK avaa kanavan", "Yle TV1" in t.teksti("#soitin .otsikko"), t.teksti("#soitin .otsikko"))
        t.paina("ArrowUp", tauko=600)
        t.paina("Escape", tauko=500)
        check("Takaisin palaa oppaaseen katsotun kanavan kohdalle", t.nakyma() == "opas" and "Yle TV2" in t.teksti(".opasKanava")
              and s.locator(".opasSolu.nyt.valittu").count() == 1, t.teksti(".opasTiedot"))
        t.paina("Escape")
        check("Takaisin palaa listaan", t.nakyma() == "paa" and t.kohd() == "Ohjelmaopas", (t.nakyma(), t.kohd()))
        check("ei JavaScript-virheitä", not t.virheet, t.virheet)
    loppu("Ohjelmaopas")


if __name__ == "__main__":
    main()
