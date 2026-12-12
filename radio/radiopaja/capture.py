"""Nauhoitus: tunnista kanava, paikanna kappaleen alku ja leikkaa puskurista.

Shazamin osumassa on kappaleen sisäinen sijainti (`song_offset`). Kun näyte
otetaan hetkellä T ja osuman sijainti kappaleessa on P, kappale alkoi noin
T - P. Useampi näyte eri kohdista antaa kolme arviota, joiden mediaani
kelpaa aluksi. Alku tarkennetaan hiljaisuudesta ja leikkaus varmistetaan
tunnistamalla leikatun pätkän alku uudelleen.

Yksi kutsu vastaa yhtä yritystä. Lopputulos on "ok", "nomatch", "library" tai
"partial" (leike jäi niin vajaaksi, ettei sitä tallennettu).
"""
from __future__ import annotations

import contextlib
import hashlib
import statistics
import threading
import time

from . import audio, db, library, radio
from .config import config

PROBE_SECONDS = 12.0
PROBE_GAP = 11.0
PROBE_COUNT = 2
ACCEPT_SPREAD = 6.0    # arvioiden suurin sallittu hajonta sekunteina
HEARTBEAT_SECONDS = 5.0


class CaptureError(RuntimeError):
    pass


def attempt(
    title: str,
    artist: str,
    channel_id: int | None,
    *,
    wish_id: int | None = None,
    before: float | None = None,
    channel_name: str = "",
) -> dict:
    """Yritä nauhoittaa kappale kanavalta."""
    with heartbeat(wish_id):
        return _attempt(title, artist, channel_id, wish_id=wish_id, before=before,
                        channel_name=channel_name)


def _attempt(
    title: str,
    artist: str,
    channel_id: int | None,
    *,
    wish_id: int | None = None,
    before: float | None = None,
    channel_name: str = "",
) -> dict:
    channel = None
    if channel_id:
        channel = db.one("SELECT * FROM channels WHERE id = ?", (channel_id,))
    if not channel:
        channel = resolve_channel(None)
    if not channel:
        raise CaptureError("Ei käytössä olevia kanavia")

    tap = radio_tap(channel)
    if before and before > time.time():
        time.sleep(min(before - time.time(), 300))

    need = PROBE_SECONDS + PROBE_GAP * (PROBE_COUNT - 1) + float(config.get("pre_roll_seconds")) / 2
    _wait_for(tap, need, 75)
    if not tap.buffer.newest():
        raise CaptureError(f"Kanava ei anna ääntä ({channel['name']})")

    newest = tap.buffer.newest()
    probes = []
    for index in range(PROBE_COUNT):
        end = newest - index * PROBE_GAP
        start = end - PROBE_SECONDS
        if start < tap.buffer.oldest():
            break
        probes.append((start, end))
    if not probes:
        raise CaptureError(f"Kanavalla ei ole tarpeeksi ääntä puskurissa ({channel['name']})")

    first_hit: dict | None = None
    starts: list[float] = []
    for start, end in probes:
        sample = tap.buffer.slice(start, end)
        if len(sample) < 12_000:
            continue
        path = config.tmp_dir / f"probe-{channel['id']}-{int(start)}.wav"
        try:
            radio.to_wav(sample, path)
            hit = audio.recognize(path, priority=0)  # toive menee seurannan edelle
        finally:
            path.unlink(missing_ok=True)
        if not hit.get("ok"):
            continue
        if float(hit.get("score") or 0) < float(config.get("match_min_score") or 0):
            continue  # liian heikko osuma: kutsutaan eri kappaleeksi
        hit["matched"], hit["reason"] = _judge(hit, title, artist, wish_id)
        first_hit = first_hit or hit
        # hetki näytteen keskellä, osuman sijainti siitä taaksepäin
        middle = (start + end) / 2
        starts.append(middle - float(hit.get("song_offset") or 0.0))

    if not first_hit:
        return {"kind": "nomatch", "hit": {}, "channel": channel, "error": "Ei osumaa"}

    if first_hit.get("matched") is False:
        return {
            "kind": "nomatch", "hit": first_hit, "channel": channel,
            "error": first_hit.get("reason", "eri kappale"),
        }

    existing = library.already_have(first_hit["artist"], first_hit["title"])
    if existing:
        return {"kind": "library", "hit": first_hit, "track": existing, "channel": channel}

    if not starts:
        raise CaptureError("Kappaleen alkua ei voitu paikantaa")
    if len(starts) > 1 and max(starts) - min(starts) > ACCEPT_SPREAD:
        # toinen näyte osui jo seuraavaan kappaleeseen: käytä tuoreinta
        guess = starts[0]
        how_extra = "alku yhdestä näytteestä"
    else:
        guess = statistics.median(starts)
        how_extra = ""

    start, how = _refine_start(tap, guess)
    how = (how_extra + ", " if how_extra else "") + how
    if guess - float(config.get("pre_roll_seconds")) < tap.buffer.oldest():
        # ääntä ei vielä ole tarpeeksi taaksepäin: odota, että puskuri kasvaa
        want = tap.buffer.newest() - guess + float(config.get("pre_roll_seconds"))
        _wait_for(tap, want + 2, 120)
        start, how = _refine_start(tap, guess)
        if start <= tap.buffer.oldest() + 0.6:
            how = "alku puskurin ulkopuolella, " + how

    end, tail = _refine_end(tap, start)
    how += ", " + tail
    if end - start < float(config.get("min_song_seconds")):
        how += ", lyhyt pätkä"

    data = tap.buffer.slice(max(start, tap.buffer.oldest()), end)
    if len(data) < 20_000:
        raise CaptureError("Leikattavaa ääntä ei saatu")

    final = config.tmp_dir / f"song-{channel['id']}-{int(time.time()*1000)}.wav"
    radio.to_wav(data, final)

    seconds = radio.audio_seconds(str(final))
    max_len = float(config.get("max_song_seconds"))
    if seconds > max_len:
        radio.to_wav(tap.buffer.slice(max(start, tap.buffer.oldest()), start + max_len), final)
        how += ", katkaistu"

    db.log(
        "info",
        f"{channel['name']}: nauhoitettu {first_hit['artist']} – {first_hit['title']} "
        f"({radio.audio_seconds(str(final)):.0f} s, {how})",
    )
    raw = config.tmp_dir / f"raw-{final.name}"
    final.replace(raw)
    try:
        track = library.save_track(
            raw, title=first_hit["title"], artist=first_hit["artist"],
            source_channel=channel["name"], source_kind="radio", wish_id=wish_id,
        )
    except library.TooShort as exc:
        # leike jäi kesken (kappale oli jo pitkällä tai katkesi): ei kirjastoon,
        # toive jää odottamaan seuraavaa soittokertaa
        db.log("info", f"{channel['name']}: {first_hit['artist']} – {first_hit['title']} hylättiin: {exc}")
        return {"kind": "partial", "hit": first_hit, "channel": channel, "error": str(exc)}
    return {"kind": "ok", "hit": first_hit, "track": track, "channel": channel, "how": how,
            "start": start, "end": end}


def _judge(hit: dict, title: str, artist: str, wish_id: int | None) -> tuple[bool, str]:
    if wish_id:
        wish = db.one("SELECT * FROM wishes WHERE id = ?", (wish_id,))
        if wish:
            return library.matches_wish(wish, hit)
    return library.matches_wish({"title": title, "artist": artist, "query": title}, hit)


def _wait_for(tap: radio.ChannelTap, seconds: float, budget: float) -> None:
    deadline = time.time() + budget
    while tap.buffer.newest() - tap.buffer.oldest() < seconds:
        if time.time() > deadline:
            return
        time.sleep(0.5)


def _refine_start(tap: radio.ChannelTap, guess: float) -> tuple[float, str]:
    """Tarkenna alkuhetki: viimeinen hiljaisuus ennen arviota on kappaleen alku.

    Jos arvio on puskurin alkuhetkeä aiemmin, kappale on alkanut ennen
    nauhoituksen alkua: silloin otetaan puskurin alusta *ensimmäinen*
    hiljaisuus, jotta edellisen kappaleen häntä jää pois.
    """
    lead = float(config.get("lead_seconds"))
    oldest = tap.buffer.oldest()
    if guess <= oldest + 1.0:
        pcm = radio.decode_pcm(tap.buffer.slice(oldest, min(oldest + 45.0, tap.buffer.newest())))
        quiet = radio.find_quiet(
            pcm,
            minimum=float(config.get("quiet_span_seconds")),
            threshold=float(config.get("quiet_threshold_db")),
        )
        if quiet:
            return oldest + quiet[0][1] - lead, "alku puskurin alusta, hiljaisuus"
        return oldest, "alku puskurin alusta"
    lo = max(oldest, guess - float(config.get("pre_roll_seconds")))
    hi = guess + 8.0
    pcm = radio.decode_pcm(tap.buffer.slice(lo, hi))
    quiet = radio.find_quiet(
        pcm,
        minimum=float(config.get("quiet_span_seconds")),
        threshold=float(config.get("quiet_threshold_db")),
    )
    candidates = [q for q in quiet if q[1] <= max(0.0, guess - lo) + 2.0]
    if candidates:
        return lo + candidates[-1][1] - lead, "alku hiljaisuudesta"
    return max(oldest, guess - lead), "alku arviosta"


def _refine_end(tap: radio.ChannelTap, start: float) -> tuple[float, str]:
    """Etsi kappaleen loppu: seuraava pitkä hiljaisuus tai aikakatkaisu."""
    min_len = float(config.get("min_song_seconds"))
    max_len = float(config.get("max_song_seconds"))
    trail = float(config.get("trail_seconds"))
    floor = start + min_len
    ceiling = min(start + max_len, tap.buffer.newest())

    remaining = floor + float(config.get("silence_scan_seconds")) - time.time()
    _wait_for(tap, max(0.0, floor - tap.buffer.oldest()), max(5.0, remaining))

    pcm = radio.decode_pcm(tap.buffer.slice(floor, min(start + max_len, tap.buffer.newest())))
    quiet = radio.find_quiet(
        pcm,
        minimum=float(config.get("quiet_span_seconds")),
        threshold=float(config.get("quiet_threshold_db")),
    )
    if quiet:
        return min(floor + quiet[0][0] + trail, ceiling), "loppu hiljaisuudesta"
    return min(ceiling, start + max_len), "loppu näytteen päästä"


def _beat(wish_id: int | None) -> None:
    """Pidä toive tuoreena: vahtikoira katsoo viimeisintä updated_at-aikaleimaa.

    Yksi nauhoitusyritys voi odottaa puskuria ja kysyä Shazamilta kymmeniä
    sekunteja. Ilman tätä vahtikoira luulisi toivetta jumiin jääneeksi ja
    katkaisisi sen kesken, vaikka se etenisi koko ajan.
    """
    if wish_id:
        db.execute("UPDATE wishes SET updated_at = ? WHERE id = ?", (time.time(), wish_id))


@contextlib.contextmanager
def heartbeat(wish_id: int | None, every: float | None = None):
    """Päivitä toiveen aikaleimaa taustalla koko lohkon ajan."""
    if not wish_id:
        yield
        return
    interval = every or HEARTBEAT_SECONDS
    stop = threading.Event()

    def run() -> None:
        while not stop.wait(interval):
            try:
                _beat(wish_id)
            except Exception:  # sydämenlyönti ei saa kaataa nauhoitusta
                pass

    thread = threading.Thread(target=run, name=f"beat-{wish_id}", daemon=True)
    thread.start()
    try:
        _beat(wish_id)
        yield
    finally:
        stop.set()
        # Odota käynnissä oleva kirjoitus loppuun: lohkon jälkeen aikaleimaa ei saa enää päivittää.
        thread.join(timeout=max(1.0, interval * 2))


def radio_tap(channel: dict) -> radio.ChannelTap:
    from .recorder import registry

    tap = registry.ensure(channel)
    if tap.state in ("idle", "retrying") or not tap.buffer.newest():
        tap.start()
    return tap


def resolve_channel(channel_id: int | None) -> dict | None:
    from .recorder import resolve_channel as _resolve

    return _resolve(channel_id)


def signature(channel_id: int, before: float | None) -> str:
    return hashlib.sha1(f"{channel_id}:{int(before or 0)}".encode()).hexdigest()[:12]
