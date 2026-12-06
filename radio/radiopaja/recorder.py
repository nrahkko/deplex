"""Kanavien kuuntelu, nyt soi -tiedot ja seuranta.

Kanavia kuunnellaan vain tarpeen mukaan (`monitor_mode = demand`): kun toive
odottaa radiosta tai kun joku kysyy, mitä kanavilla soi. Ilman tarvetta yhtään
virtaa ei pidetä auki eikä Shazamilta kysytä mitään. Asetuksella
`monitor_mode = always` kuuntelu on jatkuvaa, kuten versiossa 0.1.
"""
from __future__ import annotations

import sqlite3
import threading
import time
from typing import Any, Callable

from . import audio, db, radio
from .audio import recognize
from .config import config

# Toiveen tilat, joissa radiota tarvitaan (downloading ei tarvitse).
RADIO_STATES = ("queued", "waiting", "probing", "searching", "recording", "cutting", "tagging")


def resolve_channel(channel_id: int | None) -> dict | None:
    """Palauttaa kanavan. Ilman id:tä painotettu satunnaisvalinta päällä olevista."""
    if channel_id:
        return db.one("SELECT * FROM channels WHERE id = ?", (channel_id,))
    rows = db.rows("SELECT * FROM channels WHERE enabled = 1 ORDER BY priority DESC, id")
    if not rows:
        return None
    import random

    weights = [max(1, float(row["priority"]) + 1) for row in rows]
    return random.choices(rows, weights=weights, k=1)[0]


# --------------------------------------------------------------------------
# Tarve: milloin kanavia ylipäätään kuunnellaan
# --------------------------------------------------------------------------
class Demand:
    """Kuuntelun tarve: avoin toive, tuore pyyntö tai jatkuva tila."""

    def __init__(self) -> None:
        self._until = 0.0
        self._why = ""

    def lease(self, seconds: float, why: str = "pyyntö") -> None:
        """Pidä kuuntelu päällä vähintään näin kauan (esim. skannauksen ajan)."""
        until = time.time() + max(0.0, float(seconds))
        if until > self._until:
            self._until, self._why = until, why

    def clear(self) -> None:
        self._until, self._why = 0.0, ""

    def reason(self) -> str:
        """Miksi kuunnellaan juuri nyt; tyhjä, jos ei tarvetta."""
        if str(config.get("monitor_mode") or "demand") == "always":
            return "jatkuva"
        try:
            marks = ",".join("?" for _ in RADIO_STATES)
            row = db.one(f"SELECT COUNT(*) n FROM wishes WHERE state IN ({marks})", RADIO_STATES)
        except sqlite3.Error:
            row = None
        if row and row["n"]:
            # toiveen valmistuttua kuuntelu jatkuu vielä hetken: seuraava toive
            # saa valmiin puskurin eikä kanavia avata ja suljeta vuorotellen
            self.lease(float(config.get("demand_linger_seconds") or 0), "toive")
            return "toive"
        if time.time() < self._until:
            return self._why or "pyyntö"
        return ""

    def active(self) -> bool:
        return bool(self.reason())


demand = Demand()


class ChannelRegistry:
    """Ylläpitää yhtä lukijaa per kuunneltava kanava."""

    def __init__(self) -> None:
        self.taps: dict[int, radio.ChannelTap] = {}
        self.lock = threading.Lock()

    def ensure(self, channel: dict) -> radio.ChannelTap:
        with self.lock:
            tap = self.taps.get(channel["id"])
            if tap is None:
                tap = radio.ChannelTap(channel)
                self.taps[channel["id"]] = tap
            return tap

    def sync(self) -> None:
        """Käynnistä tarvittavat lukijat, pysäytä muut.

        Kun kuuntelulle ei ole tarvetta, kaikki lukijat pysäytetään.
        """
        wanted: dict[int, dict] = {}
        if demand.active():
            wanted = {row["id"]: row for row in db.rows("SELECT * FROM channels WHERE enabled = 1")}
        stopped = []
        with self.lock:
            for channel_id in list(self.taps):
                if channel_id not in wanted:
                    stopped.append(self.taps.pop(channel_id))
            for channel_id, channel in wanted.items():
                self.taps.setdefault(channel_id, radio.ChannelTap(channel)).start()
        for tap in stopped:
            # ei odoteta säikeitä lukon sisällä: 17 kanavan pysäytys veisi minuutteja
            getattr(tap, "halt", tap.stop)()

    def snapshots(self) -> list[dict[str, Any]]:
        with self.lock:
            return [tap.snapshot() for tap in self.taps.values()]


registry = ChannelRegistry()


# --------------------------------------------------------------------------
# Nyt soi
# --------------------------------------------------------------------------
def now_playing(channel_id: int, force: bool = False) -> dict[str, Any]:
    """Lue kanavan tuore nyt soi -tieto. Tarvittaessa lyhyt kuuntelu.

    Kanavaa ei jätetä kuunteluun: jos lukija ei ole jo käynnissä, virrasta
    luetaan vain alku, josta kanavan oma tieto (ICY) löytyy.
    """
    channel = db.one("SELECT * FROM channels WHERE id = ?", (channel_id,))
    if not channel:
        return {"ok": False, "channel_id": channel_id, "error": "Kanavaa ei löytynyt"}
    tap = registry.taps.get(channel_id) or radio.ChannelTap(channel)
    age = float(config.get("nowplaying_poll_seconds"))
    meta = {} if force else tap.recent_meta(max_age=age)
    if not meta:
        reader = radio.StreamReader(channel["url"])
        try:
            reader.open()
            deadline = time.time() + 12
            for chunk, found in reader.chunks():
                if found.get("title"):
                    meta = found
                    break
                if time.time() > deadline:
                    break
        except radio.RadioError as exc:
            return {"ok": False, "channel_id": channel_id, "channel": channel["name"],
                    "state": tap.state, "error": str(exc)}
        finally:
            reader.close()
    if meta.get("title"):
        tap._store_meta(meta, source="icy")
    row = db.one("SELECT * FROM nowplaying WHERE channel_id = ?", (channel_id,)) or {}
    return {
        "ok": bool(row.get("title")),
        "channel_id": channel_id,
        "channel": channel["name"],
        "state": tap.state,
        "title": row.get("title", ""),
        "artist": row.get("artist", ""),
        "updated_at": row.get("updated_at", 0),
        "error": "" if row.get("title") else "Kanava ei kerro soittolistaa",
    }


# --------------------------------------------------------------------------
# Seuranta: tunnista mitä kanavilla soi
# --------------------------------------------------------------------------
MAX_PENDING = 4        # yli tämän jonossa seuranta ei tee uusia näytteitä
MAX_INFLIGHT = 2       # yhtä aikaa käynnissä olevat näytteet (sama kuin Shazamin purske)
LONG_WINDOW = 22.0     # pidempi näyte kanavalle, jota Shazam ei tahdo tunnistaa
LONGEST_WINDOW = 40.0  # vielä pidempi: puheohjelma ei mahdu 22 sekuntiin
FAILS_BEFORE_LONG = 2  # kuinka monen peräkkäisen epäonnistumisen jälkeen näyte pitenee
FAILS_BEFORE_LONGEST = 5  # puhekanavalla näyte pitenee toisen kerran
SWEEP_SECONDS = 120.0  # kuinka usein seuranta siivoaa omat näytteensä
SAMPLE_MAX_AGE = 600.0  # sekunteja: näyte ei ole enää hyödyllinen tämän jälkeen


def icy_fresh(tap: Any, trust: float | None = None) -> bool:
    """Kertooko kanava itse, mitä juuri nyt soi?

    Silloin Shazam-näytettä ei tarvita. Tiedon pitää olla kanavalta itseltään,
    tuore, ja muotoa "esittäjä - kappale": pelkkä kanavan nimi tai ohjelman
    otsikko ei kelpaa. Kun tieto vanhenee (kanava ei päivitä sitä), kanava
    palaa Shazam-näytteiden piiriin.
    """
    if trust is None:
        trust = float(config.get("icy_trust_seconds") or 0)
    if trust <= 0 or getattr(tap, "meta_source", "") != "icy":
        return False
    meta = getattr(tap, "last_meta", None) or {}
    if not meta.get("artist") or not meta.get("song"):
        return False
    return time.time() - float(getattr(tap, "meta_ts", 0) or 0) <= trust


class Monitor:
    """Kuuntelee kanavia, tunnistaa kappaleita ja kirjaa ne muistiin."""

    def __init__(self, on_detect: Callable[[dict, dict, dict], None] | None = None) -> None:
        self.running = False
        self._stop = threading.Event()
        self._thread: threading.Thread | None = None
        self._seen: dict[tuple[int, str], float] = {}
        self._busy: set[int] = set()
        self._last_sample: dict[int, float] = {}
        self._fails: dict[int, int] = {}
        self._logged: dict[int, float] = {}
        self._hold_until = 0.0
        self._swept = 0.0
        self._listening = False
        self._lock = threading.Lock()
        self.on_detect = on_detect
        self.hits = 0

    def start(self) -> None:
        if self.running:
            return
        self.running = True
        self._stop.clear()
        self._thread = threading.Thread(target=self._loop, name="monitor", daemon=True)
        self._thread.start()
        db.log("info", "Seuranta käynnistetty")

    def stop(self) -> None:
        self.running = False
        self._stop.set()
        if self._thread:
            self._thread.join(timeout=10)
        db.log("info", "Seuranta pysäytetty")

    def _loop(self) -> None:
        while not self._stop.is_set():
            try:
                registry.sync()
                why = demand.reason()
                if bool(why) != self._listening:
                    self._listening = bool(why)
                    db.log("info", f"Kanavat kuunteluun ({why})" if why else "Kanavat lepoon: ei avoimia toiveita")
                if why:
                    self._tick()
                else:
                    self._sweep()
            except Exception as exc:
                db.log("error", f"Seurannan kierros epäonnistui: {exc}")
            self._stop.wait(float(config.get("scan_loop_seconds")))

    def hold(self, seconds: float = 120.0) -> None:
        """Vapauta Shazam-kiintiö hetkeksi muuhun työhön (esim. skannaus)."""
        self._hold_until = max(self._hold_until, time.time() + seconds)

    def release(self) -> None:
        self._hold_until = 0.0

    def held(self) -> bool:
        return time.time() < self._hold_until

    def _tick(self) -> None:
        self._sweep()
        if not config.get("shazam"):
            return  # 0.4: ilman Shazamia kanavan oma kappaletieto riittää; näytteitä ei oteta
        if self.held():
            return  # joku muu käyttää kiintiötä: älä ruuhkuta jonoa
        if audio.pending() >= MAX_PENDING:
            return  # jono on täynnä: turha tehdä lisää näytteitä
        window = float(config.get("match_seconds"))
        trust = float(config.get("icy_trust_seconds") or 0)
        enabled = db.rows("SELECT * FROM channels WHERE enabled = 1")
        # Shazamia tarvitsevat vain kanavat, jotka eivät kerro kappaletta itse.
        need = [c for c in enabled
                if (t := registry.taps.get(c["id"])) and t.state == "live" and not icy_fresh(t, trust)]
        # Shazam sallii BURST kutsua ikkunassa: näytteitä otetaan sen verran harvemmin,
        # ettei jono kasva loputtomiin. Muuten tunnistus jää jälkeen ja nyt soi -tieto
        # vanhenee, vaikka kanavia olisi enemmän kuin kiintiöön mahtuu. Katto on
        # neljä minuuttia: kymmenen kanavaa mahtuu vielä kiintiöön (10 / 240 s =
        # 2,5 kutsua minuutissa, kun raja on 3 / 62 s).
        interval = min(240.0, max(window, len(need) * audio.WINDOW / audio.BURST))
        # Kierrä kauimmin näytteistämättömästä: kun kerralla saa lähteä vain
        # MAX_INFLIGHT, listan loppupää ei saa jäädä järjestyksen vuoksi nälkään.
        need.sort(key=lambda c: self._last_sample.get(c["id"], 0))
        for channel in need:
            tap = registry.taps.get(channel["id"])
            if not tap or tap.state != "live":
                continue
            newest = tap.buffer.newest()
            newest_any = newest or time.time()
            if newest_any - self._last_sample.get(channel["id"], 0) < interval:
                continue
            if newest_any - tap.buffer.oldest() < window:
                continue
            with self._lock:
                if channel["id"] in self._busy or len(self._busy) >= MAX_INFLIGHT:
                    break  # käynnissä jo tarpeeksi: loput ehtivät seuraavalla kierroksella
                self._busy.add(channel["id"])
            self._last_sample[channel["id"]] = newest_any
            # Klassinen ja puhe katoavat lyhyestä näytteestä: jos kanava ei ole
            # auennut pariin kertaan, näyte pitenee. Pidempi näyte ei maksa
            # lisäkutsuja, vain hieman purkuaikaa.
            window_now = window
            fails = self._fails.get(channel["id"], 0)
            if fails >= FAILS_BEFORE_LONGEST:
                window_now = max(window, LONGEST_WINDOW)
            elif fails >= FAILS_BEFORE_LONG:
                window_now = max(window, LONG_WINDOW)
            threading.Thread(
                target=self._sample, args=(channel, tap, window_now), daemon=True
            ).start()

    def _sweep(self) -> None:
        """Siivoa tmp-kansiosta seurannan vanhat näytteet (kaatunut työ jättää niitä)."""
        now = time.time()
        if now - self._swept < SWEEP_SECONDS:
            return
        self._swept = now
        days = float(config.get("seen_retention_days") or 0)
        if days > 0:
            limit = now - days * 86400.0
            with self._lock:
                for key, seen in list(self._seen.items()):
                    if seen < limit:
                        self._seen.pop(key, None)
        cutoff = now - SAMPLE_MAX_AGE
        for path in config.tmp_dir.glob("mon-*.wav"):
            try:
                if path.stat().st_mtime < cutoff:
                    path.unlink(missing_ok=True)
            except OSError:
                pass

    def _sample(self, channel: dict, tap: radio.ChannelTap, window: float) -> None:
        from .config import config as cfg

        path = cfg.tmp_dir / f"mon-{channel['id']}-{int(time.time())}.wav"
        try:
            end = tap.buffer.newest()
            data = tap.buffer.slice(end - window, end)
            if len(data) < 20_000:
                with self._lock:
                    self._fails[channel["id"]] = self._fails.get(channel["id"], 0) + 1
                return
            try:
                radio.to_wav(data, path, channels=1, sample_rate=22050)
            except radio.RadioError as exc:
                db.log("warn", f"seuranta: {channel['name']} näytteen kirjoitus epäonnistui: {exc}")
                return
            result = recognize(path)
            if not result.get("ok"):
                with self._lock:
                    self._fails[channel["id"]] = self._fails.get(channel["id"], 0) + 1
                reason = result.get("error") or ""
                if reason and reason != "Ei osumaa":
                    db.log("warn", f"seuranta: {channel['name']} tunnistus ei onnistunut: {reason}")
                elif window >= LONGEST_WINDOW and time.time() - self._logged.get(channel["id"], 0) > 600:
                    # pitkä näytekin huti: kanavalla on puhetta tai muuta, mitä Shazam
                    # ei tunne. Puhekanavalla tämä toistuisi joka kierros: kirjataan
                    # kanavalta korkeintaan kymmenen minuutin välein.
                    self._logged[channel["id"]] = time.time()
                    db.log("info", f"seuranta: {channel['name']} ei tunnistunut {window:.0f} s näytteestä")
                return
            with self._lock:
                self._fails[channel["id"]] = 0
            # nyt soi -tieto pidetään tuoreena myös silloin, kun sama kappale soi
            # edelleen: muuten vanhentunut aikaleima katkaisisi radar-haun.
            tap._store_meta({
                "title": f"{result['artist']} - {result['title']}",
                "artist": result["artist"],
                "song": result["title"],
            }, source="shazam")
            key = f"{result['artist']}|{result['title']}".lower()
            with self._lock:
                last = self._seen.get((channel["id"], key), 0)
                if time.time() - last < 240:
                    return
                self._seen[(channel["id"], key)] = time.time()
            self.hits += 1
            db.log("hit", f"{channel['name']}: {result['artist']} – {result['title']} (shazam)")
            if self.on_detect:
                self.on_detect(channel, tap, result)
        finally:
            try:
                path.unlink(missing_ok=True)  # näyte on käytetty, turha säilyttää
            except OSError:
                pass
            with self._lock:
                self._busy.discard(channel["id"])


monitor = Monitor()
