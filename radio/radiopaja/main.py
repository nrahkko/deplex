"""Käynnistys: tietokanta, siemenkanavat, seuranta ja palvelin."""
from __future__ import annotations

import importlib.util
import argparse
import os
import sqlite3
import threading
import time

import uvicorn

from . import audio, db, radio
from .api import app
from .config import config
from .recorder import demand, monitor

if importlib.util.find_spec(f"{__package__}.watcher") is not None:
    from .watcher import watcher
else:  # nettihaun lisäosa jätetty pois: ei soittolistaseurantaa
    watcher = None

# Kohtuullinen aloitusjoukko: julkisia, mainoksettomia suomalaisia kanavia.
SEED = [
    ("YleX", "https://icecast.live.yle.fi/radio/YleX/icecast.audio", "pop", 60),
    ("Yle Radio 1", "https://icecast.live.yle.fi/radio/YleRadio1/icecast.audio", "asia, klassinen", 50),
    ("YleX3M", "https://icecast.live.yle.fi/radio/YleX3M/icecast.audio", "ruotsinkielinen pop", 40),
    ("Radio Helsinki", "https://stream.radiohelsinki.fi/stream", "indie", 45),
    ("Radio SUN", "http://st.downtime.fi/sun.mp3", "pop", 40),
    ("Radio Voima", "https://cast2.radiovoima.fi/voima.mp3", "pop", 35),
    ("Radio Dei", "http://isojako.radiodei.fi:8000/yleisohjelma", "pop, puhe", 30),
    ("Sea FM", "http://s3.myradiostream.com:4976/;", "pop", 30),
]


def seed_channels() -> None:
    # 0.4: aloituskanavat pois ympäristöstä (Deplex: käyttäjä lisää omat kanavansa)
    if os.environ.get("RADIOPAJA_SEED", "1").strip().lower() in ("0", "false", "no", "off"):
        return
    if db.one("SELECT COUNT(*) n FROM channels")["n"]:
        return
    for name, url, genre, priority in SEED:
        db.execute(
            "INSERT INTO channels (name, url, genre, country, priority, created_at) VALUES (?,?,?,?,?,?)",
            (name, url, genre, "FI", priority, time.time()),
        )
    db.log("info", f"Lisätty {len(SEED)} aloituskanavaa")


def seed_podcasts() -> None:
    """0.6: esimerkkipodcastit ympäristöstä (RADIOPAJA_SEED_PODCASTS, osoitteet pilkulla tai välilyönnillä erotettuna).

    Kukin osoite lisätään vain kerran. Ylläpitäjä voi poistaa sen, eikä sitä silloin lisätä takaisin; tyhjä arvo ei
    lisää mitään. Syöte haetaan taustalla (podcastien ajastin), joten käynnistys ei odota verkkoa.
    """
    if not config.get("podcast"):
        return
    raw = os.environ.get("RADIOPAJA_SEED_PODCASTS", "")
    for url in raw.replace(",", " ").split():
        if not url.startswith(("http://", "https://")) or len(url) > 2000:
            db.log("warn", f"Esimerkkipodcast ohitettu (ei http/https-osoite): {url[:80]}")
            continue
        if db.one("SELECT 1 x FROM siemenet WHERE url = ?", (url,)):
            continue
        db.execute("INSERT INTO siemenet (url, added_at) VALUES (?,?)", (url, time.time()))
        if db.one("SELECT 1 x FROM podcasts WHERE url = ?", (url,)):
            continue
        db.execute("INSERT INTO podcasts (url, added_at) VALUES (?,?)", (url, time.time()))
        db.log("info", f"Esimerkkipodcast lisätty: {url}")


def cleanup_tmp(max_age_hours: float = 2.0) -> None:
    """Poista tmp-kansiosta vanhat näytteet (kaatunut ajo voi jättää niitä)."""
    cutoff = time.time() - max_age_hours * 3600
    for path in config.tmp_dir.glob("*"):
        try:
            if path.is_file() and path.stat().st_mtime < cutoff:
                path.unlink()
        except OSError:
            pass


def korjaa_kirjaston_oikeudet() -> None:
    """0.20.1: kirjaston tiedostot, joita moottori ei voi lukea (esim. tuodut kappaleet 600), luettaviksi."""
    from . import library

    try:
        n = library.korjaa_oikeudet(config.library_dir)
    except Exception as exc:  # käynnistys ei saa kaatua tähän
        db.log("warn", f"Kirjaston oikeuksien tarkistus epäonnistui: {exc}")
        return
    if n:
        db.log("info", f"Kirjaston oikeudet korjattu: {n} tiedostoa tai kansiota (muiden luettaviksi)")


_warmup_thread: threading.Thread | None = None
_warmup_stop = threading.Event()


def _kappale_vaihtui(tap, meta: dict, source: str = "") -> None:
    from . import historia, worker

    for kuuntelija in (historia.kirjaa, worker.on_now_playing):
        try:
            kuuntelija(tap, meta, source)
        except Exception as exc:  # yksi kuuntelija ei saa estää toista
            db.log("warn", f"Kappaleen vaihdon käsittely epäonnistui: {exc}")


def startup() -> None:
    db.init_db()
    seed_channels()
    seed_podcasts()
    cleanup_tmp()
    korjaa_kirjaston_oikeudet()
    if watcher and config.get("watcher"):
        watcher.start()
    from . import worker
    from .recorder import registry

    # kun kanavalla vaihtuu kappale: historiaan (opas, 0.3) ja odottavat toiveet tarkistetaan heti
    radio.on_title_change = _kappale_vaihtui
    registry.sync()
    if config.get("monitor_on_start"):
        monitor.start()
    if config.get("recording"):
        # 0.4: ilman nauhoitusta toiveita ei käsitellä (live-radio ja podcastit toimivat)
        resume_wishes()
        worker.wish_queue.start()
    from . import podcastit

    if config.get("podcast"):
        podcastit.ajastin.start()  # 0.5: ilman podcasteja syötteitä ei haeta
    global _warmup_thread
    _warmup_stop.clear()
    _warmup_thread = threading.Thread(target=_warmup, name="warmup", daemon=True)
    _warmup_thread.start()
    db.log("info", "Radiopaja käynnistetty")


def resume_wishes() -> None:
    """Palauta kesken jääneet toiveet jonoon: edellinen ajo katkesi sammutukseen."""
    from .worker import wish_queue

    # radiosta odottavat jatkavat odottamista sellaisenaan: seuranta herää niiden vuoksi itse
    stale = db.rows(
        "SELECT id, title FROM wishes WHERE state NOT IN ('done', 'failed', 'waiting')"
    )
    for wish in stale:
        db.execute(
            "UPDATE wishes SET state = 'queued', attempts = 0, last_error = '', "
            "progress = 'Jonossa (jatkettu)', updated_at = ? WHERE id = ?",
            (time.time(), wish["id"]),
        )
        wish_queue.add(wish["id"])
        db.log("info", f"Toive {wish['id']} palautettu jonoon: {wish['title']}")


def _warmup() -> None:
    from .recorder import registry

    if not demand.active():
        return  # kanavia ei kuunnella: ei ole puskureitakaan, joita odottaa
    deadline = time.time() + 200
    while time.time() < deadline and not _warmup_stop.is_set():
        if all(
            (tap := registry.taps.get(c["id"])) and tap.buffer.newest() - tap.buffer.oldest() > 150
            for c in db.rows("SELECT id FROM channels WHERE enabled = 1")
        ):
            break
        _warmup_stop.wait(2)
    if _warmup_stop.is_set():
        return
    try:
        db.log("info", "Puskurit valmiina")
    except sqlite3.OperationalError:
        pass  # esim. testeissä tietokanta ehdittiin vaihtaa kesken lämmittelyn


def shutdown() -> None:
    from . import worker

    radio.on_title_change = None
    worker.wish_queue.stop()
    from . import podcastit

    podcastit.ajastin.stop()
    monitor.stop()
    if watcher:
        watcher.stop()
    audio.close()
    _warmup_stop.set()
    warmup = _warmup_thread
    if warmup and warmup.is_alive():
        warmup.join(timeout=20)


def main() -> None:
    parser = argparse.ArgumentParser(description="Radiopaja")
    parser.add_argument("--host", default=os.environ.get("RADIOPAJA_HOST") or config.get("host"))
    parser.add_argument("--port", type=int,
                        default=int(os.environ.get("RADIOPAJA_PORT") or config.get("port")))
    parser.add_argument("--reload", action="store_true")
    args = parser.parse_args()
    uvicorn.run("radiopaja.api:app" if args.reload else app, host=args.host, port=args.port,
                reload=args.reload, log_level="info")


if __name__ == "__main__":
    main()
