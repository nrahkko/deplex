"""Toiveiden käsittely: radio ensin, netti viimeisenä ja rajatusti.

Toiveen tilat:

    queued       jonossa, odottaa aloitusta
    waiting      odottaa radiosta: kun kappale alkaa soida jollain kanavalla,
                 se nauhoitetaan
    recording    nauhoitus käynnissä
    downloading  radio-odotus päättyi: haetaan netistä, jos se on toiveelle
                 sallittu ja päivän latauksia on jäljellä
    done / failed

Tilat kirjataan kantaan, jotta käyttöliittymä näkee edistymisen.
"""
from __future__ import annotations

import threading
import time

from . import capture, db, lataus, library
from .config import config
from .nimet import split_query
from .recorder import registry
from .virheet import DownloadError, QuotaFull

# nauhoitusyrityksen jäähdytys: sama kappale samalta kanavalta ei laukaise uutta yritystä heti
_last_grab: dict[str, float] = {}

WATCH_TICK = 20.0  # vahtikoiran tarkistusväli sekunteina

PHASE_TEXT = {
    "queued": "Jonossa",
    "waiting": "Odottaa radiosta",
    "searching": "Haetaan…",
    "probing": "Kokeillaan kanavia…",
    "recording": "Kuunnellaan kanavaa…",
    "cutting": "Leikataan…",
    "downloading": "Ladataan…",
    "tagging": "Tallennetaan kirjastoon…",
    "done": "Valmis",
    "failed": "Epäonnistui",
}


def set_state(wish_id: int, state: str, progress: str = "", **extra) -> None:
    fields = ["state = ?", "updated_at = ?", "progress = ?"]
    values: list = [state, time.time(), progress or PHASE_TEXT.get(state, "")]
    for key, value in extra.items():
        fields.append(f"{key} = ?")
        values.append(value)
    values.append(wish_id)
    db.execute(f"UPDATE wishes SET {', '.join(fields)} WHERE id = ?", values)


def strip_channel_name(artist: str) -> str:
    """Pudota esittäjästä kanavan nimi ("Kaaosradio - kappale" -> esittäjä tyhjä)."""
    name = (artist or "").strip()
    if len(name) < 4:
        return name
    for channel in db.rows("SELECT name FROM channels"):
        if (channel["name"] or "").strip().lower() == name.lower():
            return ""
    return name


def create(query: str, title: str = "", artist: str = "", channel_id: int | None = None, *,
           allow_download: bool | None = None, radio_wait_hours: float | None = None,
           origin: str = "") -> dict:
    """Luo toive.

    `allow_download`: saako toiveen hakea netistä, jos se ei soi radiossa.
    Omalla koneella oletus on kyllä (toivoja on itse ylläpitäjä); toisen
    palvelun takana (moottoritila) oletus on ei, ja luvan antaa se palvelu.
    `radio_wait_hours`: kauanko radiosta odotetaan ennen nettihakua.
    """
    if not (query.strip() or title.strip()):
        raise ValueError("Kerro kappaleen nimi tai esittäjä")
    if not title:
        guess_artist, guess_title = split_query(query)
        title = guess_title
        artist = artist or guess_artist
    artist = strip_channel_name(artist)
    if allow_download is None:
        allow_download = not config.get("engine")
    wait = config.get("radio_wait_hours") if radio_wait_hours is None else radio_wait_hours
    try:
        wait = max(0.0, float(wait or 0))
    except (TypeError, ValueError):
        wait = 0.0
    now = time.time()
    wish_id = db.execute(
        "INSERT INTO wishes (query, title, artist, state, channel_id, created_at, updated_at, progress, "
        "allow_download, radio_until, started_at, origin) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
        (query.strip(), title.strip(), artist.strip(), "queued", channel_id, now, now, "Jonossa",
         1 if allow_download else 0, now + wait * 3600.0, now, origin[:40]),
    )
    db.log("info", f"Toive: {query} (id {wish_id})")
    return db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,)) or {}


# --------------------------------------------------------------------------
# Kanavat ja nyt soi -tieto toivetta varten
# --------------------------------------------------------------------------
def channel_plan(wish: dict | None = None, exclude: set[int] | None = None) -> list[dict]:
    """Kanavat järjestyksessä: tuore nyt-soi -osuma, toivottu kanava, muut."""
    from .library import matches_wish

    rows = db.rows("SELECT * FROM channels WHERE enabled = 1 ORDER BY priority DESC, id")
    if exclude:
        rows = [r for r in rows if r["id"] not in exclude]
    if not wish:
        return rows

    hot: list[dict] = []
    now = time.time()
    for channel in rows:
        row = db.one("SELECT * FROM nowplaying WHERE channel_id = ?", (channel["id"],))
        if not row or not row.get("title"):
            continue
        if now - float(row.get("updated_at") or 0) > 300:
            continue
        if matches_wish(wish, {"title": row["title"], "artist": row.get("artist", "")})[0]:
            hot.append(channel)
    if not hot:
        wanted = wish.get("channel_id")
        if wanted:
            hot = [c for c in rows if c["id"] == wanted]
    rest = [c for c in rows if c not in hot]
    return hot + rest


LIVE_HIT_MAX_AGE = 90.0  # sekunteja: tätä vanhempi tieto ei enää tarkoita, että soi


def _hit_from_meta(meta: dict) -> dict | None:
    """Muunna nyt soi -tieto vertailukelpoiseksi osumaksi (myös "esittäjä - kappale")."""
    if not meta.get("title"):
        return None
    hit = {"title": meta.get("song") or meta["title"], "artist": meta.get("artist", "")}
    if not hit["artist"] and " - " in hit["title"]:
        hit["artist"], _, hit["title"] = hit["title"].partition(" - ")
    return hit


def live_hit(wish: dict) -> tuple[dict, dict, dict] | None:
    """Etsi jo käynnissä oleva tunnistus toiveelle (seurannan tuoreet tulokset)."""
    from .library import matches_wish

    cutoff = time.time() - LIVE_HIT_MAX_AGE
    for channel in db.rows("SELECT * FROM channels WHERE enabled = 1 AND priority > -100"):
        row = db.one(
            "SELECT * FROM nowplaying WHERE channel_id = ? AND updated_at > ?",
            (channel["id"], cutoff),
        )
        hit = _hit_from_meta(row or {})
        if not hit:
            continue
        ok, _ = matches_wish(wish, hit)
        if ok:
            return channel, {**row, **hit}, {"matched": True}
    return None


RADAR_MAX_AGE = 600.0  # sekunteja: näin kauan seurannan tunnistus kelpaa radarille


def radar(wish: dict, wait_seconds: float = 45.0) -> dict | None:
    """Odota, että jokin kanava soittaa toivottua kappaletta.

    Tieto luetaan seurannan kirjaamasta nyt soi -rivistä: Shazam ei tunnista
    samaa kappaletta joka kierroksella, mutta rivi pysyy voimassa, kunnes
    kanavalta tunnistetaan seuraava kappale.
    """
    from .library import matches_wish

    deadline = time.time() + wait_seconds
    cutoff = time.time() - RADAR_MAX_AGE
    while True:
        for channel in db.rows("SELECT * FROM channels WHERE enabled = 1"):
            tap = registry.taps.get(channel["id"])
            if not tap or tap.state != "live":
                continue
            hit = _hit_from_meta(tap.recent_meta(max_age=30))
            if not hit:
                row = db.one(
                    "SELECT * FROM nowplaying WHERE channel_id = ? AND updated_at > ?",
                    (channel["id"], cutoff),
                )
                hit = _hit_from_meta(row or {})
            if not hit:
                continue
            ok, _ = matches_wish(wish, hit)
            if ok:
                return {"channel": channel, "hit": hit}
        if time.time() >= deadline:
            return None
        time.sleep(2)


# --------------------------------------------------------------------------
# Radio-odotus
# --------------------------------------------------------------------------
def _song_key(wish: dict) -> str:
    return f"{(wish.get('artist') or '').lower()}|{(wish.get('title') or wish.get('query') or '').lower()}"


def _grab_allowed(wish: dict, channel_id: int) -> bool:
    cooldown = float(config.get("auto_grab_cooldown_minutes") or 0) * 60.0
    return time.time() - _last_grab.get(f"{_song_key(wish)}|{channel_id}", 0) > cooldown


def downloads_possible(wish: dict) -> bool:
    """Saako tämän toiveen hakea netistä, jos radio ei tuota tulosta?"""
    return bool(wish.get("allow_download")) and lataus.available()


def _when(ts: float) -> str:
    t, today = time.localtime(ts), time.localtime()
    tomorrow = time.localtime(time.time() + 86400)
    if (t.tm_year, t.tm_yday) == (today.tm_year, today.tm_yday):
        day = "tänään"
    elif (t.tm_year, t.tm_yday) == (tomorrow.tm_year, tomorrow.tm_yday):
        day = "huomenna"
    else:
        day = f"{t.tm_mday}.{t.tm_mon}."
    return f"{day} klo {t.tm_hour}.{t.tm_min:02d}"


def waiting_text(wish: dict) -> str:
    """Mitä odottavasta toiveesta kerrotaan käyttäjälle."""
    if not downloads_possible(wish):
        return PHASE_TEXT["waiting"]
    until = float(wish.get("radio_until") or 0)
    if until > time.time():
        return f"Haetaan netistä {_when(until)}, jos kappale ei sitä ennen soi radiossa"
    if lataus.left("wish") <= 0:
        return f"Päivän lataukset ({lataus.limit()}) on käytetty: netistä haetaan aikaisintaan huomenna"
    return "Vuorossa nettihakuun"


def _wake_radio() -> None:
    """Toive odottaa radiosta: kanavat kuunteluun heti, ei vasta seurannan seuraavalla kierroksella."""
    try:
        registry.sync()
    except Exception as exc:
        db.log("warn", f"Kanavien käynnistys ei onnistunut: {exc}")


def _to_waiting(wish_id: int, note: str = "") -> None:
    wish = db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,))
    if not wish or wish["state"] in ("done", "failed"):
        return
    set_state(wish_id, "waiting", waiting_text(wish), last_error=note)
    _wake_radio()


def on_now_playing(tap, meta: dict, source: str = "") -> None:
    """Kanavalla vaihtui kappale: jos joku odottaa sitä, nauhoitus alkaa heti.

    Kutsutaan kanavan lukusäikeestä (kanavan oma tieto) ja seurannan
    näytesäikeestä (Shazam), joten tämä vain vertaa ja lisää työn jonoon.
    """
    try:
        if not config.get("auto_grab") or not config.get("recording"):
            return
        hit = _hit_from_meta(meta or {})
        channel = getattr(tap, "channel", None) or {}
        if not hit or not channel.get("id"):
            return
        for wish in db.rows("SELECT * FROM wishes WHERE state = 'waiting' ORDER BY id"):
            ok, _ = library.matches_wish(wish, hit)
            if ok and _grab_allowed(wish, channel["id"]):
                db.log("info", f"Toive {wish['id']} soi kanavalla {channel.get('name', '')}: nauhoitetaan")
                wish_queue.add_capture(wish["id"], channel["id"])
    except Exception as exc:  # lukusäie ei saa kaatua toiveiden takia
        try:
            db.log("warn", f"Toiveiden tarkistus ei onnistunut: {exc}")
        except Exception:
            pass


# --------------------------------------------------------------------------
# Yhden toiveen työt: aloitus, nauhoitus, lataus
# --------------------------------------------------------------------------
def _capture(wish: dict, channel: dict) -> bool:
    """Yksi nauhoitusyritys kanavalta. True, jos toive valmistui."""
    wish_id = wish["id"]
    _last_grab[f"{_song_key(wish)}|{channel['id']}"] = time.time()
    set_state(wish_id, "recording", f"Soi kanavalla {channel['name']}",
              attempts=int(wish.get("attempts") or 0) + 1)
    try:
        result = capture.attempt(
            wish["title"] or wish["query"], wish["artist"], channel["id"],
            wish_id=wish_id, channel_name=channel["name"],
        )
    except capture.CaptureError as exc:
        # nauhoitus ei onnistunut tällä kertaa: toive jää odottamaan seuraavaa soittoa
        _to_waiting(wish_id, str(exc)[:160])
        return False
    kind = result.get("kind")
    if kind == "ok":
        finish(wish_id, result)
        return True
    if kind == "library":
        set_state(wish_id, "done", "Löytyi jo kirjastosta",
                  track_id=result["track"]["id"], last_error="")
        return True
    _to_waiting(wish_id, result.get("error") or "Ei osumaa")
    return False


def run_wish(wish_id: int) -> None:
    """Toiveen aloitus.

    Jos kappale on jo kirjastossa, toive on valmis. Jos se soi juuri nyt
    jollain kanavalla tai toivoja nimesi kanavan, yritetään nauhoitusta heti.
    Muuten toive jää odottamaan radiosta; nettihaun vuoro tulee vasta, kun
    radio-odotus on päättynyt (ks. WishQueue._tick_waiting).
    """
    try:
        wish = db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,))
        if not wish or wish["state"] in ("done", "failed"):
            return
        if wish["artist"] and wish["title"]:
            have = library.already_have(wish["artist"], wish["title"])
            if have:
                set_state(wish_id, "done", "Löytyi jo kirjastosta", track_id=have["id"], last_error="")
                return
        if not db.one("SELECT 1 ok FROM channels WHERE enabled = 1 LIMIT 1"):
            if not downloads_possible(wish):
                raise capture.CaptureError("Ei käytössä olevia kanavia. Lisää kanava asetuksissa.")
            # ei kanavia, joilta odottaa: suoraan nettihaun vuoroon
            db.execute("UPDATE wishes SET radio_until = ? WHERE id = ?", (time.time(), wish_id))
            _to_waiting(wish_id)
            return
        target = None
        if config.get("auto_grab"):
            find = live_hit(wish)
            if find and _grab_allowed(wish, find[0]["id"]):
                target = find[0]
        if not target and wish["channel_id"] and int(wish["attempts"] or 0) == 0:
            # toivoja nimesi kanavan ("soi nyt tällä kanavalla"): yksi yritys heti
            target = capture.resolve_channel(wish["channel_id"])
        if target:
            _capture(wish, target)  # epäonnistunut yritys jättää toiveen odottamaan
        else:
            _to_waiting(wish_id)
    except Exception as exc:
        fail(wish_id, exc)


def run_capture(wish_id: int, channel_id: int | None) -> None:
    """Toivottu kappale alkoi soida kanavalla: nauhoita se."""
    try:
        wish = db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,))
        if not wish or wish["state"] != "waiting":
            return
        channel = db.one("SELECT * FROM channels WHERE id = ?", (channel_id,)) if channel_id else None
        if not channel:
            return
        _capture(wish, channel)
    except Exception as exc:
        fail(wish_id, exc)


def run_download(wish_id: int) -> None:
    """Radio-odotus päättyi: hae kappale netistä, jos päivän kiintiötä on jäljellä."""
    try:
        wish = db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,))
        if not wish or wish["state"] in ("done", "failed"):
            return
        if not downloads_possible(wish):
            _to_waiting(wish_id)
            return
        set_state(wish_id, "downloading", "Ei soinut radiossa, haetaan netistä", last_error="")
        try:
            result = lataus.fetch(
                "wish",
                query=wish["query"] or f"{wish['artist']} {wish['title']}",
                title=wish["title"], artist=wish["artist"], wish_id=wish_id, source="download",
            )
        except QuotaFull:
            _to_waiting(wish_id)  # joku ehti ensin: jatketaan radion kuuntelua huomiseen
            return
        except DownloadError as exc:
            raise capture.CaptureError(f"Ei löytynyt radiosta eikä lataamalla ({exc})")
        finish(wish_id, result)
    except Exception as exc:
        fail(wish_id, exc)


def download_now(wish_id: int) -> str:
    """Ohita radio-odotus: toive nettihaun vuoroon heti. Palauttaa selityksen."""
    wish = db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,))
    if not wish:
        raise ValueError("Toivetta ei ole")
    if wish["state"] in ("done", "failed"):
        raise ValueError("Toive on jo päättynyt")
    if not downloads_possible(wish):
        raise PermissionError("Tälle toiveelle ei ole sallittu nettihakua")
    db.execute("UPDATE wishes SET radio_until = ? WHERE id = ?", (time.time(), wish_id))
    if lataus.left("wish") <= 0:
        return f"Päivän lataukset ({lataus.limit()}) on käytetty: haetaan heti, kun kiintiötä vapautuu"
    if wish["state"] == "waiting":
        wish_queue.add_download(wish_id)
    return "Haetaan netistä"


def set_allow(wish_id: int, allow: bool) -> None:
    """Anna tai peru toiveen lupa nettihakuun."""
    db.execute("UPDATE wishes SET allow_download = ? WHERE id = ?", (1 if allow else 0, wish_id))
    wish = db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,))
    if wish and wish["state"] == "waiting":
        db.execute("UPDATE wishes SET progress = ? WHERE id = ?", (waiting_text(wish), wish_id))


def restart(wish_id: int) -> None:
    """Aloita toive alusta (Yritä-nappi): uusi radio-odotus tästä hetkestä."""
    now = time.time()
    wait = max(0.0, float(config.get("radio_wait_hours") or 0))
    db.execute(
        "UPDATE wishes SET state = 'queued', attempts = 0, last_error = '', progress = 'Jonossa', "
        "updated_at = ?, started_at = ?, radio_until = ? WHERE id = ?",
        (now, now, now + wait * 3600.0, wish_id),
    )
    wish_queue.add(wish_id)


def fail(wish_id: int, error: Exception | str) -> None:
    text = str(error)
    set_state(wish_id, "failed", text[:160], last_error=text[:400])
    db.log("error", f"Toive {wish_id} epäonnistui: {text}")


def finish(wish_id: int, result: dict) -> None:
    track = result.get("track") or {}
    review = track.get("review") or ""
    set_state(wish_id, "done", f"Valmis, tarkista: {review}" if review else "Valmis",
              track_id=track.get("id"), last_error="")
    db.log("info", f"Toive {wish_id} valmis: {track.get('artist','')} – {track.get('title','')}")


# --------------------------------------------------------------------------
# Jono
# --------------------------------------------------------------------------
class WishQueue:
    """Toiveiden työjono ja vahtikoira.

    Töitä on kolmea lajia: aloitus (`add`), nauhoitus (`add_capture`) ja
    nettihaku (`add_download`). Nauhoitus menee jonon kärkeen, koska kappale
    soi juuri nyt. Yhdellä toiveella on kerrallaan korkeintaan yksi työ.
    """

    def __init__(self) -> None:
        self.queue: list[tuple[str, int, int | None]] = []
        self.running = 0
        self.lock = threading.Lock()
        self._pending: set[int] = set()
        self._started: dict[int, float] = {}
        self._watchdog: threading.Thread | None = None
        self._halt = threading.Event()
        self._serve_waiting = False

    def start(self) -> None:
        """Ota odottavat toiveet hoitoon: vahtikoira käyntiin, vaikka jono olisi tyhjä."""
        with self.lock:
            self._serve_waiting = True
            self._ensure_watch()

    def stop(self) -> None:
        """Pysäytä vahtikoira (palvelun sammutus)."""
        self._serve_waiting = False
        self._halt.set()

    def _ensure_watch(self) -> None:
        if self._halt.is_set():
            self._halt.clear()
        if not self._watchdog or not self._watchdog.is_alive():
            self._watchdog = threading.Thread(target=self._watch, name="wish-watchdog", daemon=True)
            self._watchdog.start()

    def add(self, wish_id: int) -> None:
        self._push("start", wish_id)

    def add_capture(self, wish_id: int, channel_id: int) -> None:
        self._push("capture", wish_id, channel_id, front=True)

    def add_download(self, wish_id: int) -> None:
        self._push("download", wish_id)

    def _push(self, kind: str, wish_id: int, channel_id: int | None = None, front: bool = False) -> None:
        with self.lock:
            if wish_id in self._pending:
                return
            self._pending.add(wish_id)
            job = (kind, wish_id, channel_id)
            if front:
                self.queue.insert(0, job)
            else:
                self.queue.append(job)
            self._ensure_watch()
        self._pump()

    def _watch(self) -> None:
        """Vahtikoira: keskeytä jumiin jäänyt työ ja hoida odottavien toiveiden vuorot."""
        while not self._halt.wait(WATCH_TICK):
            try:
                self._check_stalled()
                if self._serve_waiting:
                    self._tick_waiting()
            except Exception as exc:  # kanta voi olla hetken poissa; vahtikoira ei saa kuolla
                try:
                    db.log("warn", f"Toiveiden vahtikoira: {exc}")
                except Exception:
                    pass

    def _check_stalled(self) -> None:
        """Keskeytä työ, joka ei etene mihinkään aikarajaan: se ei saa jäädä jumiin.

        Aikaraja lasketaan viimeisimmästä tilanmuutoksesta, ei työn alusta:
        hidas mutta etenevä työ (esim. lataus, joka yrittää useita asiakkaita)
        saa jatkaa. Ajon säiettä ei voi tappaa, mutta toive merkitään
        epäonnistuneeksi ja vapautetaan jonosta, jolloin käyttäjä voi yrittää
        uudelleen. Jos kesken jäänyt ajo vielä onnistuu, se kirjaa tilan
        valmiiksi — sekään ei haittaa.
        """
        limit = float(config.get("wish_timeout_seconds") or 0)
        if limit <= 0:
            return
        now = time.time()
        with self.lock:
            started = dict(self._started)
        for wish_id, started_at in started.items():
            row = db.one("SELECT updated_at FROM wishes WHERE id = ?", (wish_id,))
            moved = max(started_at, float((row or {}).get("updated_at") or 0))
            if now - moved <= limit:
                with self.lock:
                    if wish_id in self._started:
                        self._started[wish_id] = moved
                continue
            with self.lock:
                self._started.pop(wish_id, None)
                self._pending.discard(wish_id)
            fail(wish_id, f"Aikakatkaisu: toive ei edennyt {int(limit)} s")
            self._pump()

    def _tick_waiting(self) -> None:
        """Odottavat toiveet: nettihaun vuoro, kun radio-odotus on päättynyt, ja vanheneminen."""
        now = time.time()
        max_age = float(config.get("wish_max_days") or 0) * 86400.0
        budget: int | None = None
        for wish in db.rows("SELECT * FROM wishes WHERE state = 'waiting' ORDER BY id"):
            wish_id = wish["id"]
            with self.lock:
                if wish_id in self._pending:
                    continue  # työ on jo jonossa tai ajossa
            due = float(wish.get("radio_until") or 0) <= now
            if due and downloads_possible(wish):
                if budget is None:
                    budget = lataus.left("wish")
                if budget > 0:
                    budget -= 1
                    self.add_download(wish_id)
                    continue
            started = float(wish.get("started_at") or 0) or float(wish.get("created_at") or 0)
            if max_age > 0 and now - started > max_age:
                fail(wish_id, f"Ei soinut radiossa {int(max_age // 86400)} vuorokaudessa")
                continue
            text = waiting_text(wish)
            if text != (wish.get("progress") or ""):
                db.execute("UPDATE wishes SET progress = ? WHERE id = ?", (text, wish_id))

    def _pump(self) -> None:
        with self.lock:
            workers = int(config.get("wishlist_workers"))
            if self.running >= workers or not self.queue:
                return
            job = self.queue.pop(0)
            self.running += 1
            self._started[job[1]] = time.time()
        threading.Thread(target=self._work, args=(job,), daemon=True).start()

    def _work(self, job: tuple[str, int, int | None]) -> None:
        kind, wish_id, channel_id = job
        try:
            if kind == "capture":
                run_capture(wish_id, channel_id)
            elif kind == "download":
                run_download(wish_id)
            else:
                run_wish(wish_id)
        finally:
            with self.lock:
                self.running -= 1
                self._pending.discard(wish_id)
                self._started.pop(wish_id, None)
            self._pump()

    def state(self) -> dict:
        return {"queued": len(self.queue), "running": self.running}


wish_queue = WishQueue()
