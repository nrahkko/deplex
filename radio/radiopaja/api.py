"""HTTP-rajapinta ja staattisten tiedostojen jako."""
from __future__ import annotations

import importlib.util
import hmac
import re
import shutil
import threading
import time
from concurrent.futures import ThreadPoolExecutor, as_completed
from contextlib import asynccontextmanager
from pathlib import Path
from typing import Any

from fastapi import Body, FastAPI, HTTPException, Query, Request
from fastapi.responses import FileResponse, HTMLResponse, JSONResponse, Response, StreamingResponse
from fastapi.staticfiles import StaticFiles

from . import capture, db, lataus, library, radio, verkko, worker
from .audio import recognize as recognize_file
from .config import BASE_DIR, config
from .recorder import demand, monitor, now_playing, registry

if importlib.util.find_spec(f"{__package__}.api_lataus") is not None:
    from . import api_lataus
else:  # nettihaun lisäosa jätetty pois
    api_lataus = None

STATIC = BASE_DIR / "static"
VERSION = "0.7"


def _vaadi_nauhoitus() -> None:
    """0.4: kappaletoiveet ja nauhoitus vain, kun ne ovat käytössä (recording)."""
    if not config.get("recording"):
        raise HTTPException(403, "Kappaleiden nauhoitus on pois käytöstä")


def _vaadi_live() -> None:
    """0.5: live-radion kuuntelu ja opas vain, kun ne ovat käytössä (live)."""
    if not config.get("live"):
        raise HTTPException(403, "Live-radio on pois käytöstä")


def _vaadi_tunnistus() -> None:
    """0.4: tunnistus vain, kun Shazam on käytössä (shazam)."""
    if not config.get("shazam"):
        raise HTTPException(409, "Tunnistus on pois käytöstä: vain kanavien oma kappaletieto")


@asynccontextmanager
async def lifespan(_: FastAPI):
    from . import main as _main  # siemenkanavat ja seuranta

    _main.startup()
    try:
        yield
    finally:
        _main.shutdown()


app = FastAPI(title="Radiopaja", docs_url="/api/docs", version=VERSION, lifespan=lifespan)
if STATIC.is_dir():  # omaa selainsivua ei välttämättä ole mukana
    app.mount("/static", StaticFiles(directory=STATIC), name="static")
# 0.3: podcastit (RSS-tilaukset ja jaksot)
from .podcastit import router as podcast_router  # noqa: E402

app.include_router(podcast_router)
if api_lataus:
    app.include_router(api_lataus.router)
    sync_playlist = api_lataus.sync_playlist


@app.middleware("http")
async def vartija(request: Request, call_next):
    """Avain ja näkyvyys: toisen palvelun takana vain se palvelu saa puhua rajapinnalle.

    Avain luetaan tiedostosta (RADIOPAJA_API_KEY_FILE) ja annetaan otsakkeessa
    X-Radiopaja-Avain. Ilman tiedostoa avainta ei vaadita (oma kone).
    """
    path = request.url.path
    key = config.api_key
    if key and path.startswith("/api/") and path != "/api/health":
        given = request.headers.get("x-radiopaja-avain", "")
        if not hmac.compare_digest(given.encode(), key.encode()):
            return JSONResponse({"detail": "Avain puuttuu tai on väärä"}, status_code=401)
    if config.get("engine") and path in ("/api/docs", "/openapi.json", "/docs/oauth2-redirect"):
        return JSONResponse({"detail": "Ei käytössä"}, status_code=404)
    if not config.get("ui") and (path == "/" or path.startswith("/static")):
        return JSONResponse({"detail": "Ei selainsivua"}, status_code=404)
    return await call_next(request)


# --------------------------------------------------------------------------
# Sivut
# --------------------------------------------------------------------------
@app.get("/", response_class=HTMLResponse)
def index() -> HTMLResponse:
    page = STATIC / "index.html"
    if not page.exists():
        raise HTTPException(404, "Ei selainsivua")
    return HTMLResponse(page.read_text(encoding="utf-8"))


# --------------------------------------------------------------------------
# Kanavat
# --------------------------------------------------------------------------
@app.get("/api/channels")
def list_channels() -> dict:
    channels = db.rows("SELECT * FROM channels ORDER BY priority DESC, id")
    snap = {s["channel_id"]: s for s in registry.snapshots()}
    for channel in channels:
        state = snap.get(channel["id"], {})
        channel["state"] = state.get("state", "idle")
        channel["error"] = state.get("error", "")
        channel["buffered"] = state.get("buffered_seconds", 0)
        meta = state.get("meta") or {}
        age = state.get("meta_age")
        if not meta:
            # seurannan muisti on tyhjä (esim. juuri käynnistetty): käytä kirjattua
            # riviä, jotta käyttöliittymä näkee tiedon ja sen iän eikä luule,
            # ettei kanavalta ole koskaan tunnistettu mitään.
            row = db.one("SELECT title, artist, source, updated_at FROM nowplaying WHERE channel_id = ?",
                         (channel["id"],))
            if row:
                meta = {"title": row["title"], "artist": row["artist"], "song": row["title"]}
                age = round(time.time() - row["updated_at"], 1)
                state = {**state, "meta_source": row.get("source", "")}
        channel["now"] = meta
        channel["now_age"] = age
        # "icy" = kanavan oma nyt soi -tieto, "shazam" = tunnistettu äänestä
        channel["now_source"] = state.get("meta_source", "")
    return {"channels": channels, "monitor": monitor.running, "listening": demand.active()}


@app.post("/api/channels")
def add_channel(payload: dict = Body(...)) -> dict:
    url = (payload.get("url") or "").strip()
    name = (payload.get("name") or "").strip()
    if not url.startswith(("http://", "https://")):
        raise HTTPException(400, "Kanavan osoite pitää alkaa http")
    virhe = verkko.osoitevirhe(url)
    if virhe:
        raise HTTPException(400, virhe)
    if not name:
        name = url.rsplit("/", 1)[-1] or url
    existing = db.one("SELECT * FROM channels WHERE url = ?", (url,))
    if existing:
        db.execute("UPDATE channels SET enabled = 1 WHERE id = ?", (existing["id"],))
        # sama virta eri nimellä: käyttäjän antama nimi voittaa, mutta nimeäminen
        # kirjataan lokiin ettei olemassa oleva kanava vaihda nimeä huomaamatta
        renamed = False
        if payload.get("name") and name != existing["name"]:
            db.execute("UPDATE channels SET name = ? WHERE id = ?", (name, existing["id"]))
            db.log("info", f"Kanava nimettiin uudelleen: {existing['name']} → {name}")
            renamed = True
        registry.sync()
        return {**(db.one("SELECT * FROM channels WHERE id = ?", (existing["id"],)) or existing),
                "existing": True, "renamed": renamed}
    channel_id = db.execute(
        "INSERT INTO channels (name, url, genre, country, priority, created_at) VALUES (?,?,?,?,?,?)",
        (name, url, payload.get("genre", ""), payload.get("country", ""),
         int(payload.get("priority", 50)), time.time()),
    )
    db.log("info", f"Kanava lisätty: {name}")
    channel = db.one("SELECT * FROM channels WHERE id = ?", (channel_id,)) or {}
    registry.sync()
    return {**channel, "existing": False, "renamed": False}


@app.patch("/api/channels/{channel_id}")
def update_channel(channel_id: int, payload: dict = Body(...)) -> dict:
    channel = db.one("SELECT * FROM channels WHERE id = ?", (channel_id,))
    if not channel:
        raise HTTPException(404, "Kanavaa ei ole")
    for key in ("name", "priority", "note", "genre"):
        if key in payload:
            db.execute(f"UPDATE channels SET {key} = ? WHERE id = ?", (payload[key], channel_id))
    if "url" in payload:
        url = (payload["url"] or "").strip()
        if not url.startswith(("http://", "https://")):
            raise HTTPException(400, "Kanavan osoite pitää alkaa http")
        virhe = verkko.osoitevirhe(url)
        if virhe:
            raise HTTPException(400, virhe)
        toinen = db.one("SELECT id, name FROM channels WHERE url = ? AND id != ?", (url, channel_id))
        if toinen:
            raise HTTPException(409, f"Sama osoite on jo kanavalla {toinen['name']} (id {toinen['id']})")
        db.execute("UPDATE channels SET url = ? WHERE id = ?", (url, channel_id))
        # vanha "nyt soi" ei koske uutta virtaa
        db.execute("DELETE FROM nowplaying WHERE channel_id = ?", (channel_id,))
        # vanha lukija jäisi muuten soittamaan entistä virtaa: pysäytä ja anna synkin avata uusi
        tap = registry.taps.get(channel_id)
        if tap:
            tap.stop()
            with registry.lock:
                registry.taps.pop(channel_id, None)
    if "enabled" in payload:
        db.execute("UPDATE channels SET enabled = ? WHERE id = ?", (1 if payload["enabled"] else 0, channel_id))
    registry.sync()
    return db.one("SELECT * FROM channels WHERE id = ?", (channel_id,)) or {}


@app.delete("/api/channels/{channel_id}")
def delete_channel(channel_id: int) -> dict:
    tap = registry.taps.get(channel_id)
    if tap:
        tap.stop()
        registry.lock.acquire()
        registry.taps.pop(channel_id, None)
        registry.lock.release()
    row = db.one("SELECT name FROM channels WHERE id = ?", (channel_id,))
    if not row:
        raise HTTPException(404, "Kanavaa ei ole")
    db.execute("DELETE FROM nowplaying WHERE channel_id = ?", (channel_id,))
    db.execute("DELETE FROM channels WHERE id = ?", (channel_id,))
    db.log("info", f"Kanava poistettu: {row['name']}")
    return {"ok": True}


@app.post("/api/channels/search")
def channel_search(payload: dict = Body(...)) -> dict:
    term = (payload.get("term") or "").strip()
    if len(term) < 2:
        raise HTTPException(400, "Hakusana liian lyhyt")
    try:
        stations = radio.search_stations(term, limit=int(payload.get("limit", 30)),
                                        country=payload.get("country", ""))
    except radio.RadioError as exc:
        raise HTTPException(502, str(exc))
    known = {c["url"] for c in db.rows("SELECT url FROM channels")}
    # sama nimi eri virralla on tavallinen duplikaattiansa (esim. http- ja https-
    # peiliversio): kerrotaan siitä, jotta käyttäjä voi valita kumpaa haluaa
    by_name = {c["name"].casefold(): c["id"] for c in db.rows("SELECT id, name FROM channels")}
    for station in stations:
        station["added"] = station["url"] in known
        vanha = by_name.get(station["name"].casefold())
        # nimikaima voi olla eri virta: kerro vanhan id, jotta käyttäjä näkee
        # ettei kyseessä ole pelkkä duplikaatti vaan samanniminen toinen kanava
        station["same_name"] = None if station["added"] else vanha
    return {"results": stations}


@app.post("/api/channels/{channel_id}/probe")
def channel_probe(channel_id: int) -> dict:
    channel = db.one("SELECT * FROM channels WHERE id = ?", (channel_id,))
    if not channel:
        raise HTTPException(404, "Kanavaa ei ole")
    result = radio.probe_stream(channel["url"])
    if result.get("meta"):
        result["meta"] = radio.ChannelTap(channel)._strip_channel_prefix(result["meta"])
    db.log("info" if result["ok"] else "warn",
           f"Testi {channel['name']}: {result['bytes']} tavua, {'toimii' if result['ok'] else result['error']}")
    return result


@app.api_route("/api/channels/{channel_id}/now", methods=["GET", "POST"])
def channel_now(channel_id: int, force: int = Query(0)) -> dict:
    if not db.one("SELECT 1 FROM channels WHERE id = ?", (channel_id,)):
        raise HTTPException(404, "Kanavaa ei ole")
    return now_playing(channel_id, force=bool(force))


@app.get("/api/now")
def all_now() -> dict:
    rows = db.rows(
        "SELECT n.*, c.name AS channel FROM nowplaying n JOIN channels c ON c.id = n.channel_id "
        "WHERE c.enabled = 1 ORDER BY n.updated_at DESC LIMIT 20"
    )
    return {"now": rows}


# --------------------------------------------------------------------------
# Toiveet
# --------------------------------------------------------------------------
@app.get("/api/wishes")
def list_wishes(limit: int = 60) -> dict:
    rows = db.rows(
        "SELECT w.*, t.artist AS track_artist, t.title AS track_title, c.name AS channel_name "
        "FROM wishes w LEFT JOIN tracks t ON t.id = w.track_id LEFT JOIN channels c ON c.id = w.channel_id "
        "ORDER BY w.id DESC LIMIT ?",
        (limit,),
    )
    for row in rows:
        # odottavan toiveen tilanne muuttuu ajan kulumisesta, ei tallennuksesta
        row["wait_text"] = worker.waiting_text(row) if row["state"] == "waiting" else ""
    return {"wishes": rows, "queue": worker.wish_queue.state(), "downloads": lataus.status()}


@app.post("/api/wishes")
def add_wish(payload: dict = Body(...)) -> dict:
    _vaadi_nauhoitus()
    try:
        allow = payload.get("allow_download")
        wait = payload.get("radio_wait_hours")
        if wait is not None:
            try:
                wait = float(wait)
            except (TypeError, ValueError):
                raise ValueError("radio_wait_hours: ei numero")
            if not 0 <= wait <= 720:
                raise ValueError("radio_wait_hours: sallittu 0–720")
        wish = worker.create(
            payload.get("query", ""), payload.get("title", ""), payload.get("artist", ""),
            payload.get("channel_id"),
            allow_download=None if allow is None else bool(allow),
            radio_wait_hours=wait,
            origin=str(payload.get("origin") or ""),
        )
    except ValueError as exc:
        raise HTTPException(400, str(exc))
    worker.wish_queue.add(wish["id"])
    return wish


@app.post("/api/wishes/{wish_id}/retry")
def retry_wish(wish_id: int) -> dict:
    _vaadi_nauhoitus()
    wish = db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,))
    if not wish:
        raise HTTPException(404, "Toivetta ei ole")
    worker.restart(wish_id)
    return {"ok": True}


@app.post("/api/wishes/{wish_id}/download")
def wish_download_now(wish_id: int) -> dict:
    """Ohita radio-odotus ja hae netistä heti (päivän kiintiön puitteissa)."""
    _vaadi_nauhoitus()
    if not db.one("SELECT id FROM wishes WHERE id = ?", (wish_id,)):
        raise HTTPException(404, "Toivetta ei ole")
    try:
        return {"ok": True, "message": worker.download_now(wish_id)}
    except PermissionError as exc:
        raise HTTPException(403, str(exc))
    except ValueError as exc:
        raise HTTPException(409, str(exc))


@app.post("/api/wishes/{wish_id}/allow")
def wish_allow(wish_id: int, payload: dict = Body(default={})) -> dict:
    """Anna tai peru toiveen lupa nettihakuun (ylläpitäjän hyväksyntä)."""
    _vaadi_nauhoitus()
    if not db.one("SELECT id FROM wishes WHERE id = ?", (wish_id,)):
        raise HTTPException(404, "Toivetta ei ole")
    worker.set_allow(wish_id, bool(payload.get("allow", True)))
    return db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,)) or {}


@app.delete("/api/wishes/{wish_id}")
def delete_wish(wish_id: int) -> dict:
    if not db.one("SELECT id FROM wishes WHERE id = ?", (wish_id,)):
        raise HTTPException(404, "Toivetta ei ole")
    db.execute("DELETE FROM wishes WHERE id = ?", (wish_id,))
    return {"ok": True}


@app.get("/api/wishes/{wish_id}")
def get_wish(wish_id: int) -> dict:
    wish = db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,))
    if not wish:
        raise HTTPException(404, "Toivetta ei ole")
    if wish["track_id"]:
        wish["track"] = db.one("SELECT * FROM tracks WHERE id = ?", (wish["track_id"],))
    return wish


# --------------------------------------------------------------------------
# Haku nyt soivista / skannaus
# --------------------------------------------------------------------------
SKANNAUS_FRESH = 240.0  # sekunteja: näin tuore seurannan tieto kelpaa skannaukselle
# Skannauksen eteneminen: käyttöliittymä kysyy tätä, jotta pitkä Shazam-jono
# näkyy etenemisenä eikä vain kasvavana sekuntilaskurina.
SKANNAUS_TILA: dict = {"running": False, "total": 0, "done": 0, "found": 0, "phase": 1, "started": 0.0}


@app.get("/api/scan")
def scan_status() -> dict:
    tila = dict(SKANNAUS_TILA)
    tila["seconds"] = round(time.time() - tila.pop("started"), 1) if tila["running"] else 0.0
    return tila


def _odota_puskureita(seconds: float, budget: float) -> None:
    """Juuri avatut kanavat tarvitsevat hetken, ennen kuin niistä saa näytteen."""
    deadline = time.time() + budget
    while time.time() < deadline:
        kesken = False
        for tap in list(registry.taps.values()):
            thread = getattr(tap, "_thread", None)
            if not thread or not thread.is_alive() or getattr(tap, "state", "") == "retrying":
                continue  # ei käynnissä tai ei aukea: turha odottaa
            newest = tap.buffer.newest()
            if not newest or newest - tap.buffer.oldest() < seconds:
                kesken = True
                break
        if not kesken:
            return
        time.sleep(0.5)


@app.post("/api/scan")
def scan_now() -> dict:
    """Tunnista heti, mitä kanavilla soi.

    Seurannan tuore osuma kelpaa sellaisenaan; muut kanavat saavat yhden
    yrityksen 12 sekunnin näytteellä. Shazam sallii ~3 tunnistusta minuutissa,
    joten ilman seurannan apua 8 kanavaa veisi minuutteja.
    """
    _vaadi_tunnistus()
    found: list[dict] = []
    sound: list[str] = []      # kanava ei antanut ääntä lainkaan
    unmatched: list[str] = []  # ääntä oli, mutta Shazam ei tunnistanut
    channels = db.rows("SELECT * FROM channels WHERE enabled = 1")
    # toinen skannaus samaan aikaan tuplaisi Shazam-kutsut ja sotkisi etenemisen
    if SKANNAUS_TILA["running"]:
        raise HTTPException(409, "Skannaus on jo käynnissä")
    # tarpeen mukaan -tilassa kanavat eivät ole valmiiksi kuuntelussa: avataan ne
    # skannausta varten ja annetaan puskurin täyttyä näytteen verran
    lepo = not demand.active()
    demand.lease(len(channels) * 25.0 + 120.0 + float(config.get("demand_linger_seconds") or 0), "skannaus")
    registry.sync()
    if lepo:
        _odota_puskureita(12.0, 25.0)
    # kiintiö koko skannaukselle: pisin näyte on 20 s ja jokainen kanava voi
    # saada toisen yrityksen, joten varaa aikaa kanavien mukaan äläkä kiinteästi
    monitor.hold(len(channels) * 25.0 + 120.0)
    SKANNAUS_TILA.update(running=True, total=len(channels), done=0, found=0, phase=1, started=time.time())

    def monitor_hit(channel: dict) -> dict | None:
        """Seurannan tunnistama kappale: sama tieto ilman uutta Shazam-kutsua.

        Seuranta päivittää riviä muutaman sekunnin välein niin kauan kuin
        kappale soi, joten kirjattu rivikin on tuore.
        """
        tap = registry.taps.get(channel["id"])
        meta = tap.recent_meta(max_age=SKANNAUS_FRESH) if tap else {}
        if not meta.get("title"):
            row = db.one(
                "SELECT * FROM nowplaying WHERE channel_id = ? AND updated_at > ?",
                (channel["id"], time.time() - SKANNAUS_FRESH),
            )
            meta = row or {}
            if meta and not meta.get("song"):
                meta = {**meta, "song": meta.get("title", "")}
        if not meta.get("title"):
            return None
        hit = {"ok": True, "title": meta.get("song") or meta["title"],
               "artist": meta.get("artist", "")}
        if " - " in hit["title"]:
            hit["artist"], _, hit["title"] = hit["title"].partition(" - ")
        return hit

    def probe(channel: dict, seconds: float) -> tuple[dict, dict | None]:
        fresh = monitor_hit(channel)
        if fresh:
            db.log("info", f"skannaus: {channel['name']} seurannan osuma -> {fresh['title']}")
            return channel, fresh
        tap = registry.taps.get(channel["id"])
        if not tap or not tap.buffer.newest() or tap.buffer.newest() - tap.buffer.oldest() < 6:
            return channel, None
        end = tap.buffer.newest()
        start = max(tap.buffer.oldest(), end - seconds)
        data = tap.buffer.slice(start, end)
        if len(data) < 15_000:
            return channel, {}
        path = config.tmp_dir / f"scan-{channel['id']}-{int(time.time()*1000)}.wav"
        try:
            try:
                radio.to_wav(data, path, channels=1, sample_rate=22050)
            except radio.RadioError as exc:
                # yksi rikkinäinen näyte ei saa kaataa koko skannausta
                db.log("warn", f"skannaus: {channel['name']} näytteen kirjoitus epäonnistui: {exc}")
                return channel, {"ok": False, "error": "Näytteen kirjoitus epäonnistui"}
            # puskurista voi irrota sekunnin suttu vaikka pyyntö oli 12 s: alle
            # viiden sekunnin näyte menee harvoin osumaan, joten se on "ei ääntä"
            sample_seconds = radio.audio_seconds(str(path))
            if 0 < sample_seconds < 5:
                return channel, {}
            started = time.time()
            hit = recognize_file(path, priority=0)
            db.log("info", f"skannaus: {channel['name']} {time.time() - started:.1f} s "
                           f"-> {hit.get('title') or hit.get('error')}")
        finally:
            path.unlink(missing_ok=True)
        return channel, hit

    def _save_now(channel: dict, hit: dict) -> None:
        hit["channel"] = channel["name"]
        hit["channel_id"] = channel["id"]
        db.execute(
            "INSERT INTO nowplaying (channel_id, raw, title, artist, source, updated_at) VALUES (?,?,?,?,?,?) "
            "ON CONFLICT(channel_id) DO UPDATE SET title=excluded.title, artist=excluded.artist, "
            "source=excluded.source, updated_at=excluded.updated_at",
            (channel["id"], f"{hit['artist']} - {hit['title']}", hit["title"], hit["artist"], "shazam", time.time()),
        )

    try:
        _scan(channels, probe, found, sound, unmatched, _save_now)
    finally:
        SKANNAUS_TILA.update(running=False, done=SKANNAUS_TILA["total"], phase=0)
        monitor.release()
    return {"found": found, "silent": sound, "unmatched": unmatched}


def _scan(channels: list[dict], probe, found: list[dict], sound: list[str],
          unmatched: list[str], save_now) -> None:
    """Käy kanavat läpi rinnakkain; epäselvät saavat toisen, pidemmän näytteen.

    Kanavat erotellaan kahtia: `sound` (ei ääntä tai puskuria) ja `unmatched`
    (ääntä oli, mutta tunnistus ei osunut). Käyttöliittymä kertoo ne eri sanoin,
    ja vain jälkimmäiset ansaitsevat toisen yrityksen.
    """
    with ThreadPoolExecutor(max_workers=max(1, len(channels))) as pool:
        # valmiit vastaukset sitä mukaa kuin ne tulevat: eteneminen näkyy
        # käyttöliittymässä heti, ei vasta ensimmäisen hitaan kanavan jälkeen
        jobs = {pool.submit(probe, c, 12.0): c for c in channels}
        for future in as_completed(jobs):
            _kanava, hit = future.result()
            channel = jobs[future]
            SKANNAUS_TILA["done"] += 1
            if not hit or (not hit.get("ok") and not hit.get("error")):
                sound.append(channel["name"])
                continue
            if not hit.get("ok"):
                unmatched.append(channel["name"])
                continue
            save_now(channel, hit)
            found.append(hit)
            SKANNAUS_TILA["found"] += 1

        # puhe ja klassinen katoavat lyhyestä näytteestä: toinen, pidempi näyte
        retry = [c for c in channels if c["name"] in unmatched]
        # toinen kierros käy samat kanavat uudelleen: eteneminen alkaa alusta,
        # muuten laskuri näyttäisi valmista (16/16) vielä minuutin ajan
        SKANNAUS_TILA.update(done=0, total=len(retry) or SKANNAUS_TILA["total"], phase=2)
        jobs = {pool.submit(probe, c, 20.0): c for c in retry}
        for future in as_completed(jobs):
            _kanava, hit = future.result()
            channel = jobs[future]
            SKANNAUS_TILA["done"] += 1
            if not hit or not hit.get("ok"):
                continue
            unmatched.remove(channel["name"])
            save_now(channel, hit)
            found.append(hit)
            SKANNAUS_TILA["found"] += 1


@app.get("/api/radar")
def radar_status(term: str = Query(...), seconds: int = 45) -> dict:
    _vaadi_tunnistus()
    term = term.strip()
    if not term:
        raise HTTPException(400, "Kerro kappale")
    wish = {"query": term, "title": "", "artist": ""}
    if " - " in term:
        artist, _, title = term.partition(" - ")
        wish.update({"artist": artist.strip(), "title": title.strip()})
    else:
        wish["title"] = term
    # radar lukee seurannan tunnistuksia: kanavien pitää olla kuuntelussa sen ajan
    demand.lease(min(seconds, 90) + float(config.get("demand_linger_seconds") or 0), "haku")
    registry.sync()
    result = worker.radar(wish, wait_seconds=min(seconds, 90))
    if not result:
        return {"found": False}
    return {"found": True, "channel": result["channel"]["name"], "hit": result["hit"]}


@app.post("/api/recognize")
def recognize_upload(payload: dict = Body(default={})) -> dict:
    """Tunnista äänitetty näyte."""
    name = str(payload.get("file") or "")
    if not name:
        raise HTTPException(400, "Tiedostonimi puuttuu")
    if Path(name).name != name or name in (".", ".."):
        raise HTTPException(400, "Tiedostonimi ei kelpaa")  # ei polkuja: vain näytekansion tiedosto
    path = config.tmp_dir / name
    if not path.exists():
        raise HTTPException(404, "Näytettä ei ole")
    return recognize_file(path)


# --------------------------------------------------------------------------
# Kirjasto
# --------------------------------------------------------------------------
@app.get("/api/tracks")
def list_tracks(q: str = "", limit: int = 200) -> dict:
    sql = "SELECT * FROM tracks"
    params: list[Any] = []
    if q:
        sql += " WHERE lower(artist || ' ' || title) LIKE ?"
        params.append(f"%{q.lower()}%")
    sql += " ORDER BY id DESC LIMIT ?"
    params.append(limit)
    rows = db.rows(sql, params)
    for row in rows:
        # kadonnut tiedosto: käyttöliittymä merkitsee rivin eikä yritä toistaa
        try:
            row["missing"] = 0 if library.track_path(row).exists() else 1
        except (library.LibraryError, OSError):
            row["missing"] = 1
    return {"tracks": rows}


@app.get("/api/tracks/{track_id}")
def get_track(track_id: int) -> dict:
    track = db.one("SELECT * FROM tracks WHERE id = ?", (track_id,))
    if not track:
        raise HTTPException(404, "Kappaletta ei ole")
    return track


@app.patch("/api/tracks/{track_id}")
def edit_track(track_id: int, payload: dict = Body(...)) -> dict:
    track = db.one("SELECT * FROM tracks WHERE id = ?", (track_id,))
    if not track:
        raise HTTPException(404, "Kappaletta ei ole")
    fields = {k: payload[k] for k in ("title", "artist", "album", "year") if k in payload}
    if fields:
        sets = ", ".join(f"{k} = ?" for k in fields)
        db.execute(f"UPDATE tracks SET {sets} WHERE id = ?", (*fields.values(), track_id))
        try:
            path = library.track_path(track)
            merged = {"title": track["title"], "artist": track["artist"], "album": track.get("album", "")}
            merged.update(fields)
            library.write_tags(path, merged)
        except (library.LibraryError, OSError):
            pass
    return db.one("SELECT * FROM tracks WHERE id = ?", (track_id,)) or {}


@app.delete("/api/tracks/{track_id}")
def delete_track(track_id: int) -> dict:
    track = db.one("SELECT * FROM tracks WHERE id = ?", (track_id,))
    if not track:
        raise HTTPException(404, "Kappaletta ei ole")
    try:
        library.track_path(track).unlink(missing_ok=True)
    except library.LibraryError:
        pass
    db.execute("DELETE FROM tracks WHERE id = ?", (track_id,))
    # Toive ja soittolistarivit eivät saa jäädä osoittamaan poistettuun riviin
    db.execute("UPDATE wishes SET track_id = NULL WHERE track_id = ?", (track_id,))
    db.execute("UPDATE playlist_items SET track_id = NULL WHERE track_id = ?", (track_id,))
    return {"ok": True}


@app.get("/api/tracks/{track_id}/stream")
def stream_track(track_id: int, request: Request) -> Response:
    track = db.one("SELECT * FROM tracks WHERE id = ?", (track_id,))
    if not track:
        raise HTTPException(404, "Kappaletta ei ole")
    try:
        path = library.track_path(track)
    except library.LibraryError as exc:
        raise HTTPException(404, str(exc))
    size = path.stat().st_size
    range_header = request.headers.get("range", "")
    start, end = 0, size - 1
    if range_header.startswith("bytes="):
        raw = range_header.split("=", 1)[1].split(",")[0]
        first, _, last = raw.partition("-")
        try:
            start = int(first or 0)
            end = int(last) if last else size - 1
        except ValueError:
            start, end = 0, size - 1
        end = min(end, size - 1)
        if start > end:
            start = 0
    length = end - start + 1

    def chunks():
        with path.open("rb") as fh:
            fh.seek(start)
            remaining = length
            while remaining > 0:
                block = fh.read(min(1 << 16, remaining))
                if not block:
                    break
                remaining -= len(block)
                yield block

    headers = {
        "Content-Length": str(length),
        "Accept-Ranges": "bytes",
        "Content-Type": library.mime_for(path),
    }
    if range_header:
        headers["Content-Range"] = f"bytes {start}-{end}/{size}"
    return StreamingResponse(chunks(), status_code=206 if range_header else 200, headers=headers)


@app.api_route("/api/tracks/{track_id}/download", methods=["GET", "HEAD"])
def download_track(track_id: int) -> FileResponse:
    track = db.one("SELECT * FROM tracks WHERE id = ?", (track_id,))
    if not track:
        raise HTTPException(404, "Kappaletta ei ole")
    try:
        path = library.track_path(track)
    except library.LibraryError as exc:
        raise HTTPException(404, str(exc))
    name = f"{library.safe_name(track['artist'] + ' - ' + track['title'])}"
    return FileResponse(path, filename=name + path.suffix, media_type=library.mime_for(path))


@app.post("/api/tracks/{track_id}/copy")
def copy_track(track_id: int, target: str = Query("~/Downloads")) -> dict:
    """Kopioi kappale kansioon ja palauttaa polun.

    Oman selaimen lataukset eivät tallennu minnekään, joten käyttöliittymä
    tarjoaa suoran kopioinnin ja kertoo mihin tiedosto päätyi.
    """
    track = db.one("SELECT * FROM tracks WHERE id = ?", (track_id,))
    if not track:
        raise HTTPException(404, "Kappaletta ei ole")
    try:
        path = library.track_path(track)
    except library.LibraryError as exc:
        raise HTTPException(404, str(exc))
    if config.get("engine"):
        raise HTTPException(404, "Ei käytössä")  # toisen palvelun takana ei kopioida palvelimen levylle
    kohde = Path(target).expanduser()
    if not kohde.is_absolute():
        raise HTTPException(400, "Kansion pitää olla absoluuttinen polku")
    koti = Path.home().resolve()
    if koti not in (kohde.resolve(), *kohde.resolve().parents):
        raise HTTPException(400, "Kansion pitää olla kotikansion alla")
    if not kohde.is_dir():
        raise HTTPException(400, f"Kansiota ei ole: {kohde}")
    name = library.safe_name(track["artist"] + " - " + track["title"]) + path.suffix
    out = kohde / name
    if not out.exists() or out.stat().st_size != path.stat().st_size:
        shutil.copy2(path, out)
    return {"path": str(out)}


@app.get("/api/tracks/{track_id}/cover")
def track_cover(track_id: int) -> Response:
    """Kansikuva tiedostosta tai iTunes-haulla välimuistiin."""
    track = db.one("SELECT * FROM tracks WHERE id = ?", (track_id,))
    if not track:
        raise HTTPException(404, "Kappaletta ei ole")
    cache = config.path_for("covers") / f"{track_id}.jpg"
    if cache.exists():
        return FileResponse(cache, media_type="image/jpeg", headers={"Cache-Control": "max-age=86400"})
    # ei kansikuvaa -merkki estää iTunes-haun toistamisen joka sivulatauksella;
    # 404 välimuistiin myös selaimeen, ettei kuvaa pyydetä uudelleen turhaan
    miss = config.path_for("covers") / f"{track_id}.miss"
    headers = {"Cache-Control": "max-age=86400"}
    if miss.exists() and time.time() - miss.stat().st_mtime < 7 * 86400:
        return Response(status_code=404, headers=headers)
    cover = b""
    try:
        from mutagen import File as MutagenFile

        path = library.track_path(track)
        audio = MutagenFile(str(path))
        if getattr(audio, "tags", None):
            if path.suffix.lower() in (".m4a", ".mp4") and audio.tags.get("covr"):
                cover = bytes(audio.tags["covr"][0])
            else:
                for item in audio.tags.values():
                    if getattr(item, "data", None) and getattr(item, "FrameID", "") in ("APIC", "APIC:"):
                        cover = item.data
                        break
    except Exception:
        pass
    if not cover:
        cover, _ = library.fetch_cover(track["artist"], track["title"])
    if not cover:
        miss.write_bytes(b"")
        return Response(status_code=404, headers=headers)
    cache.write_bytes(cover)
    if miss.exists():
        miss.unlink()
    return Response(cover, media_type="image/jpeg", headers=headers)


# --------------------------------------------------------------------------
# Seuranta, loki ja asetukset
# --------------------------------------------------------------------------
def _seurannan_tila() -> dict:
    return {"monitor": monitor.running, "hits": monitor.hits, "mode": config.get("monitor_mode"),
            "listening": demand.active(), "reason": demand.reason()}


# --------------------------------------------------------------------------
# Live-radio ja opas (0.3)
# --------------------------------------------------------------------------
_kuuntelijoita = 0
_kuuntelu_lukko = threading.Lock()


@app.get("/api/guide")
def guide(rows: int = Query(8, ge=1, le=50)) -> dict:
    """Ohjelmaopas: päällä olevat kanavat, nyt soi ja äsken soineet."""
    _vaadi_live()
    from . import historia

    return {"channels": historia.opas(rows), "listening": demand.active()}


@app.post("/api/demand")
def lease_demand(payload: dict = Body(default={})) -> dict:
    """Kanavat kuunteluun hetkeksi (esim. opas on auki), jotta nyt soi -tieto pysyy tuoreena."""
    _vaadi_live()
    try:
        seconds = float(payload.get("seconds", 300))
    except (TypeError, ValueError):
        raise HTTPException(400, "seconds: luku")
    seconds = max(30.0, min(seconds, 900.0))
    demand.lease(seconds, str(payload.get("why") or "opas")[:40])
    threading.Thread(target=registry.sync, name="demand-sync", daemon=True).start()
    return {"listening": True, "seconds": seconds}


@app.get("/api/channels/{channel_id}/listen")
def listen(channel_id: int) -> StreamingResponse:
    """Kanavan suora lähetys sellaisenaan (metatiedot riisuttuina). Enintään `listen_max` yhtä aikaa."""
    global _kuuntelijoita
    _vaadi_live()
    channel = db.one("SELECT * FROM channels WHERE id = ?", (channel_id,))
    if not channel:
        raise HTTPException(404, "Kanavaa ei ole")
    with _kuuntelu_lukko:
        if _kuuntelijoita >= int(config.get("listen_max") or 4):
            raise HTTPException(429, "Liian monta kuuntelijaa yhtä aikaa")
        _kuuntelijoita += 1
    reader = radio.StreamReader(channel["url"], want_meta=True)
    try:
        reader.open()
    except Exception as exc:
        with _kuuntelu_lukko:
            _kuuntelijoita -= 1
        reader.close()
        raise HTTPException(502, f"Kanava ei vastaa: {exc}")

    def virta():
        global _kuuntelijoita
        try:
            for audio, _meta in reader.chunks():
                if audio:
                    yield audio
        except Exception:
            return
        finally:
            reader.close()
            with _kuuntelu_lukko:
                _kuuntelijoita -= 1

    return StreamingResponse(virta(), media_type=reader.content_type(),
                             headers={"Cache-Control": "no-store", "X-Content-Type-Options": "nosniff"})


@app.get("/api/monitor")
def monitor_status() -> dict:
    """Seurannan tila. Lukeminen ei muuta mitään: kytkentä tehdään POST-pyynnöllä."""
    return _seurannan_tila()


@app.post("/api/monitor")
def toggle_monitor(payload: dict = Body(default={})) -> dict:
    wanted = payload.get("on")
    if wanted is None:
        wanted = not monitor.running
    if wanted:
        monitor.start()
    else:
        monitor.stop()
    return _seurannan_tila()


@app.get("/api/status")
def status() -> dict:
    counts = {row["state"]: row["n"] for row in db.rows("SELECT state, COUNT(*) n FROM wishes GROUP BY state")}
    return {
        "monitor": monitor.running,
        "wishes": counts,
        "tracks": db.one("SELECT COUNT(*) n FROM tracks")["n"],
        "channels": db.one("SELECT COUNT(*) n FROM channels WHERE enabled = 1")["n"],
        "queue": worker.wish_queue.state(),
        "hits": monitor.hits,
        "version": VERSION,
        "engine": bool(config.get("engine")),
        "recording": bool(config.get("recording")),
        "shazam": bool(config.get("shazam")),
        "live": bool(config.get("live")),
        "podcast": bool(config.get("podcast")),
        "listening": demand.active(),
        "waiting": counts.get("waiting", 0),
        "downloads": lataus.status(),
        "playlists": api_lataus is not None,
    }


@app.get("/api/logs")
def get_logs(limit: int = 200) -> dict:
    return {"logs": db.logs(min(limit, int(config.get("log_lines"))))}


@app.get("/api/settings")
def get_settings() -> dict:
    return config.public()


@app.patch("/api/settings")
def patch_settings(payload: dict = Body(...)) -> dict:
    # Käyttöliittymä tarkistaa samat rajat, mutta rajapintaa voi kutsua suoraankin.
    # käynnistyksen asetuksia ja (toisen palvelun takana) polkuja ei muuteta täältä;
    # sama arvo kuin ennen kelpaa, jotta lomake voi lähettää kaikki kenttänsä
    lukitut = sorted(k for k in payload if config.locked(k) and payload[k] != config.get(k))
    if lukitut:
        raise HTTPException(403, f"Ei muutettavissa rajapinnasta: {', '.join(lukitut)}")
    if "monitor_mode" in payload and payload["monitor_mode"] not in ("demand", "always"):
        raise HTTPException(400, "monitor_mode: demand tai always")
    rajat = {
        "match_seconds": (1, 60),
        "match_retries": (0, 6),
        "wishlist_workers": (1, 6),
        "min_song_seconds": (20, 600),
        "max_song_seconds": (60, 1800),
        "radio_wait_hours": (0, 720),
        "wish_max_days": (0, 365),
        "download_daily_limit": (0, 100),
        "playlist_reserve": (0, 100),
        "icy_trust_seconds": (0, 3600),
        "demand_linger_seconds": (0, 3600),
    }
    for key, (ala, yla) in rajat.items():
        if key in payload:
            try:
                arvo = float(payload[key])
            except (TypeError, ValueError):
                raise HTTPException(400, f"{key}: ei numero")
            if not ala <= arvo <= yla:
                raise HTTPException(400, f"{key}: sallittu {ala}–{yla}")
    uusi_min = float(payload.get("min_song_seconds", config.get("min_song_seconds")))
    uusi_max = float(payload.get("max_song_seconds", config.get("max_song_seconds")))
    if uusi_min >= uusi_max:
        raise HTTPException(400, "Minimikesto on pidempi kuin maksimikesto")
    changed = config.update(payload)
    registry.sync()
    return {"changed": changed, "settings": config.public()}


@app.get("/api/health")
def health() -> dict:
    ok = bool(db.one("SELECT 1"))
    return {"ok": ok, "version": app.version}


@app.get("/api/stats")
def library_stats() -> dict:
    rows = db.rows("SELECT * FROM tracks")
    return {
        "tracks": len(rows),
        "seconds": sum(r.get("duration") or 0 for r in rows),
        "bytes": sum(r.get("size") or 0 for r in rows),
    }
