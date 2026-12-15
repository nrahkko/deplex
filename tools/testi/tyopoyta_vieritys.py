#!/usr/bin/env python3
"""Työpöytäsovelluksen hiirirullavierityksen mittaus (0.35.1, 15.12.2026).

Käynnistä testipino (esim. `JF_SKAALA=3000,60,20 sh tools/testi/kaynnista.sh`) ja aja
`python3 tools/testi/tyopoyta_vieritys.py [AVAIN=arvo ...]` (vaatii Xvfb:n, xdotoolin ja tauri-driverin).
Lähettää kirjastosivulla 25 rullan pykälää 12 ms välein ja kertoo, paljonko sivu vieritti syötteen aikana ja kauanko
vieritys jatkui sen jälkeen. Vertailu: `DEPLEX_PEHMEA_VIERITYS=1` (WebKitin pehmeä vieritys, ennen 0.35.1:tä)
vs. ilman. 0.35.1:ssä mitattuna: pehmeällä 260–600 px syötteen aikana ja ~400 ms jälkeen, ilman 1200–1500 px ja ~100 ms.
"""
import json, os, shutil, subprocess, sys, tempfile, time
sys.path.insert(0, "/home/claude/deplex-julkinen/tools/testi")
from api_testi import oidc_ctl
from tyopoyta_e2e import BASE, Ikkuna

NAYTTO = ":97"
tmp = tempfile.mkdtemp(prefix="deplex-vieritys-")
cfg = os.path.join(tmp, "config", "io.github.nrahkko.deplex.desktop"); os.makedirs(cfg)
json.dump({"palvelin": BASE + "/"}, open(os.path.join(cfg, "asetukset.json"), "w"))
env = dict(os.environ, DISPLAY=NAYTTO, XDG_CONFIG_HOME=os.path.join(tmp, "config"), XDG_DATA_HOME=os.path.join(tmp, "data"),
           XDG_CACHE_HOME=os.path.join(tmp, "cache"), LANG="fi_FI.UTF-8")
env.pop("WEBKIT_DISABLE_COMPOSITING_MODE", None)
for k in sys.argv[1:]:
    a, _, b = k.partition("="); env[a] = b
xvfb = subprocess.Popen(["Xvfb", NAYTTO, "-screen", "0", "1280x800x24"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
time.sleep(1)
ajuri = subprocess.Popen([shutil.which("tauri-driver") or os.path.expanduser("~/.cargo/bin/tauri-driver")], env=env, stdout=open(os.path.join(tmp, "a.log"), "w"), stderr=subprocess.STDOUT)
time.sleep(2)
oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-vier", "name": "V T", "email": "v@example.test", "groups": ["role-admin"]}, "reset_sso": True})
w = None
try:
    w = Ikkuna()
    w.odota("return location.origin === arguments[0]", 30, BASE)
    w.mene(BASE + "/auth/login")
    for _ in range(8):
        t = w.odota("if(document.querySelector('section.hero'))return 'etusivu';"
                    "const b=[...document.querySelectorAll('button')].find(b=>/Pääprofiili|Main profile/.test(b.textContent));"
                    "if(b&&!/PIN/.test(document.body.innerText)){b.click();return 'valinta';}"
                    "return /PIN/.test(document.body.innerText)?'pin':'';", 15)
        if t == "etusivu" or not t: break
        if t == "pin": time.sleep(0.5); w.nappaile("2468\n")
        time.sleep(1)
    lib = w.js_async("const d=arguments[arguments.length-1];fetch('/api/libraries').then(r=>r.json()).then(j=>{const l=(Array.isArray(j)?j:(j.items||j.libraries));d(l.find(x=>x.kind==='movies'||x.type==='movies')?.id||l[0].id)})")
    w.mene(BASE + f"/kirjasto/{lib}")
    time.sleep(6)
    print("sivun korkeus", w.js("return document.documentElement.scrollHeight"), "kohteita", w.js("return document.querySelectorAll('a[href*=\"/kohde/\"]').length"))
    wid = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "Deplex"], env=env, capture_output=True, text=True).stdout.split()[0]
    subprocess.run(["xdotool", "mousemove", "640", "450"], env=env)
    if os.environ.get("VIER_CSS"):
        w.js("const s=document.createElement('style');s.textContent=arguments[0];document.head.appendChild(s)", os.environ["VIER_CSS"])
    tulokset = []
    for kierros in range(4):
        w.js("window.scrollTo(0,0)"); time.sleep(1.5)
        w.js("window.__v=[];const f=t=>{window.__v.push([performance.now(),scrollY]);if(window.__v.length<3000)requestAnimationFrame(f)};requestAnimationFrame(f)")
        t0 = w.js("return performance.now()")
        subprocess.run(["xdotool", "click", "--repeat", "25", "--delay", "12", "5"], env=env)
        t1 = w.js("return performance.now()")
        time.sleep(3)
        v = w.js("return window.__v")
        y_loppu = v[-1][1]
        y_syote = max([y for (t, y) in v if t <= t1] or [0])
        # milloin vieritys pysähtyi: viimeinen muutos
        muutokset = [t for (t, y), (_, y0) in zip(v[1:], v[:-1]) if y != y0]
        pysahtyi = (muutokset[-1] - t1) if muutokset else 0
        valit = sorted(b[0] - a[0] for a, b in zip(v, v[1:]) if t0 <= a[0] <= t1 + 1500)
        p50 = valit[len(valit) // 2] if valit else 0
        p95 = valit[int(len(valit) * 0.95)] if valit else 0
        tulokset.append((round(y_syote), round(y_loppu), round(pysahtyi), round(p50, 1), round(p95, 1), round(t1 - t0)))
    print("kierros: (y syötteen lopussa, y lopussa, jatkui syötteen jälkeen ms, ruutuväli p50, p95, syötteen kesto ms)")
    for r in tulokset: print(r)
finally:
    try:
        if w: w.sulje()
    except Exception: pass
    ajuri.terminate(); xvfb.terminate()
