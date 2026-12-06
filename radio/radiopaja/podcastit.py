"""Podcastit (0.3, 6.12.2026: tilaukset RSS-osoitteella).

Podcast lisätään syötteen osoitteella. Radiopaja lukee syötteen `podcast_poll_hours` välein ja lataa uusimmat
`podcast_keep` jaksoa omaan kansioonsa (`podcasts_dir`, ei musiikkikirjastoon). Vanhemmat ladatut jaksot poistetaan,
kun uusia tulee (tilaus on "pidä uusimmat N"). Jaksot välitetään kuunneltaviksi rajapinnan kautta.

Moottoritilassa jokainen haettava osoite (syöte, uudelleenohjaukset, jaksot, kansikuva) tarkistetaan kuten kanavat:
ei sisäverkkoon (verkko.osoitevirhe). Syöte enintään 5 Mt, kansikuva 5 Mt, jakso `podcast_max_mb`.
"""
from __future__ import annotations

import email.utils
import re
import shutil
import threading
import time
import xml.etree.ElementTree as ET
from html import unescape
from pathlib import Path
from urllib.parse import urljoin

import requests
from fastapi import APIRouter, Body, Depends, HTTPException, Query
from fastapi.responses import FileResponse

from . import db, verkko
from .config import config
from .library import safe_name
from .radio import user_agent

ITUNES = "{http://www.itunes.com/dtds/podcast-1.0.dtd}"
ATOM = "{http://www.w3.org/2005/Atom}"
SYOTE_MAX = 5 * 1024 * 1024
KANSI_MAX = 5 * 1024 * 1024
OHJAUKSIA = 5
AANI = re.compile(r"^audio/|^video/mp4$|^application/octet-stream$")
PAATTEET = {"audio/mpeg": ".mp3", "audio/mp3": ".mp3", "audio/mp4": ".m4a", "audio/x-m4a": ".m4a", "audio/aac": ".aac",
            "audio/ogg": ".ogg", "audio/opus": ".opus", "video/mp4": ".m4a"}

def _vaadi_podcast() -> None:
    """0.5: podcastit vain, kun ne ovat käytössä (podcast)."""
    if not config.get("podcast"):
        raise HTTPException(403, "Podcastit ovat pois käytöstä")


router = APIRouter(dependencies=[Depends(_vaadi_podcast)])


class PodcastVirhe(RuntimeError):
    pass


# ------------------------------------------------------------------ verkko

def hae(url: str, max_tavua: int, virta: bool = False) -> requests.Response:
    """GET, jossa jokainen uudelleenohjaus tarkistetaan (ei sisäverkkoon moottoritilassa)."""
    for _ in range(OHJAUKSIA + 1):
        if not url.startswith(("http://", "https://")):
            raise PodcastVirhe("Osoite ei ole http(s)")
        virhe = verkko.osoitevirhe(url)
        if virhe:
            raise PodcastVirhe(virhe)
        try:
            r = requests.get(url, headers={"User-Agent": user_agent()}, timeout=(8, 30), stream=True, allow_redirects=False)
        except requests.RequestException as exc:
            raise PodcastVirhe(f"Ei yhteyttä: {exc.__class__.__name__}") from exc
        if r.status_code in (301, 302, 303, 307, 308) and r.headers.get("location"):
            url = urljoin(url, r.headers["location"])
            r.close()
            continue
        if r.status_code != 200:
            r.close()
            raise PodcastVirhe(f"Palvelin vastasi {r.status_code}")
        pituus = r.headers.get("content-length")
        if pituus and pituus.isdigit() and int(pituus) > max_tavua:
            r.close()
            raise PodcastVirhe("Tiedosto on liian suuri")
        if not virta:
            data = bytearray()
            for pala in r.iter_content(65536):
                data.extend(pala)
                if len(data) > max_tavua:
                    r.close()
                    raise PodcastVirhe("Tiedosto on liian suuri")
            r._content = bytes(data)  # noqa: SLF001 — luettu rajattuna
            r._content_consumed = True  # noqa: SLF001
        return r
    raise PodcastVirhe("Liian monta uudelleenohjausta")


# ------------------------------------------------------------------ syöte

def _teksti(el: ET.Element | None, limit: int = 2000) -> str:
    if el is None or el.text is None:
        return ""
    t = unescape(re.sub(r"<[^>]+>", " ", el.text))
    return re.sub(r"\s+", " ", t).strip()[:limit]


def kesto(raw: str) -> float:
    """itunes:duration: sekunteja, MM:SS tai HH:MM:SS."""
    raw = (raw or "").strip()
    if not raw:
        return 0.0
    try:
        osat = [float(x) for x in raw.split(":")]
    except ValueError:
        return 0.0
    s = 0.0
    for o in osat:
        s = s * 60 + o
    return s


def _aika(raw: str) -> float:
    try:
        return email.utils.parsedate_to_datetime(raw.strip()).timestamp()
    except (TypeError, ValueError, IndexError):
        pass
    try:
        from datetime import datetime

        return datetime.fromisoformat(raw.strip().replace("Z", "+00:00")).timestamp()
    except ValueError:
        return 0.0


def jasenna(xml: bytes) -> tuple[dict, list[dict]]:
    """RSS 2.0 (+ iTunes) tai Atom. Palauttaa (podcast, jaksot uusin ensin)."""
    try:
        juuri = ET.fromstring(xml)
    except ET.ParseError as exc:
        raise PodcastVirhe("Osoite ei ole podcast-syöte (XML ei kelpaa)") from exc
    jaksot: list[dict] = []
    if juuri.tag == f"{ATOM}feed":
        tiedot = {"title": _teksti(juuri.find(f"{ATOM}title"), 300), "author": _teksti(juuri.find(f"{ATOM}author/{ATOM}name"), 200),
                  "description": _teksti(juuri.find(f"{ATOM}subtitle")), "image_url": ""}
        for e in juuri.findall(f"{ATOM}entry"):
            liite = next((l for l in e.findall(f"{ATOM}link") if l.get("rel") == "enclosure"), None)
            if liite is None or not liite.get("href"):
                continue
            jaksot.append({"guid": _teksti(e.find(f"{ATOM}id"), 500) or liite.get("href"), "title": _teksti(e.find(f"{ATOM}title"), 300),
                           "description": _teksti(e.find(f"{ATOM}summary")), "published": _aika(_teksti(e.find(f"{ATOM}updated"), 100)),
                           "duration": 0.0, "enclosure_url": liite.get("href"), "mime": (liite.get("type") or "").lower(),
                           "size": int(liite.get("length") or 0) if (liite.get("length") or "").isdigit() else 0})
    else:
        kanava = juuri.find("channel")
        if kanava is None:
            raise PodcastVirhe("Osoite ei ole podcast-syöte")
        kuva = kanava.find(f"{ITUNES}image")
        kuva_url = (kuva.get("href") if kuva is not None else "") or _teksti(kanava.find("image/url"), 1000)
        tiedot = {"title": _teksti(kanava.find("title"), 300), "author": _teksti(kanava.find(f"{ITUNES}author"), 200),
                  "description": _teksti(kanava.find("description")) or _teksti(kanava.find(f"{ITUNES}summary")),
                  "image_url": kuva_url}
        for i in kanava.findall("item"):
            liite = i.find("enclosure")
            if liite is None or not liite.get("url"):
                continue
            pituus = liite.get("length") or ""
            jaksot.append({"guid": _teksti(i.find("guid"), 500) or liite.get("url"), "title": _teksti(i.find("title"), 300),
                           "description": _teksti(i.find("description")) or _teksti(i.find(f"{ITUNES}summary")),
                           "published": _aika(_teksti(i.find("pubDate"), 100)),
                           "duration": kesto(_teksti(i.find(f"{ITUNES}duration"), 20)),
                           "enclosure_url": liite.get("url"), "mime": (liite.get("type") or "").lower(),
                           "size": int(pituus) if pituus.isdigit() else 0})
    if not tiedot["title"]:
        raise PodcastVirhe("Syötteellä ei ole nimeä")
    jaksot.sort(key=lambda j: j["published"], reverse=True)
    return tiedot, jaksot


# ------------------------------------------------------------------ tallennus

def kansio(podcast: dict) -> Path:
    polku = config.podcasts_dir / f"{podcast['id']} {safe_name(podcast['title'] or 'podcast', 60)}"
    polku.mkdir(parents=True, exist_ok=True)
    return polku


def pidettavia(podcast: dict) -> int:
    return max(1, int(podcast.get("keep") or config.get("podcast_keep") or 10))


def _kansikuva(podcast: dict) -> None:
    if not podcast.get("image_url"):
        return
    try:
        r = hae(podcast["image_url"], KANSI_MAX)
    except PodcastVirhe:
        return
    tyyppi = (r.headers.get("content-type") or "").split(";")[0].strip().lower()
    if tyyppi not in ("image/jpeg", "image/png", "image/webp"):
        return
    kohde = kansio(podcast) / "kansi"
    kohde.write_bytes(r.content)
    (kansio(podcast) / "kansi.tyyppi").write_text(tyyppi, encoding="utf-8")
    db.execute("UPDATE podcasts SET has_cover = 1 WHERE id = ?", (podcast["id"],))


def _lataa(podcast: dict, jakso: dict) -> None:
    max_tavua = int(config.get("podcast_max_mb") or 500) * 1024 * 1024
    db.execute("UPDATE episodes SET state = 'downloading', error = '' WHERE id = ?", (jakso["id"],))
    try:
        r = hae(jakso["enclosure_url"], max_tavua, virta=True)
    except PodcastVirhe as exc:
        db.execute("UPDATE episodes SET state = 'failed', error = ? WHERE id = ?", (str(exc)[:300], jakso["id"]))
        return
    tyyppi = (r.headers.get("content-type") or jakso.get("mime") or "").split(";")[0].strip().lower()
    if not AANI.match(tyyppi):
        r.close()
        db.execute("UPDATE episodes SET state = 'failed', error = ? WHERE id = ?", (f"Ei äänitiedosto ({tyyppi})", jakso["id"]))
        return
    paate = PAATTEET.get(tyyppi) or (Path(jakso["enclosure_url"].split("?")[0]).suffix.lower()[:6] or ".mp3")
    paiva = time.strftime("%Y-%m-%d", time.localtime(jakso["published"] or time.time()))
    nimi = f"{paiva} {safe_name(jakso['title'] or 'jakso', 80)} [{jakso['id']}]{paate}"
    kohde = kansio(podcast) / nimi
    osa = kohde.with_name(kohde.name + ".part")
    koko = 0
    try:
        with open(osa, "wb") as f:
            for pala in r.iter_content(262144):
                koko += len(pala)
                if koko > max_tavua:
                    raise PodcastVirhe("Jakso on liian suuri")
                f.write(pala)
        osa.replace(kohde)
    except (OSError, PodcastVirhe, requests.RequestException) as exc:
        osa.unlink(missing_ok=True)
        db.execute("UPDATE episodes SET state = 'failed', error = ? WHERE id = ?", (str(exc)[:300], jakso["id"]))
        return
    finally:
        r.close()
    db.execute("UPDATE episodes SET state = 'ready', rel_path = ?, size = ?, mime = ? WHERE id = ?",
               (str(kohde.relative_to(config.podcasts_dir)), koko, tyyppi, jakso["id"]))
    db.log("info", f"Podcast: ladattu {podcast['title']}: {jakso['title']}")


def paivita(podcast_id: int) -> dict:
    """Syöte uudelleen, uudet jaksot kantaan, uusimmat ladataan ja vanhat (yli N) poistetaan."""
    podcast = db.one("SELECT * FROM podcasts WHERE id = ?", (podcast_id,))
    if not podcast:
        raise PodcastVirhe("Podcastia ei ole")
    try:
        tiedot, jaksot = jasenna(hae(podcast["url"], SYOTE_MAX).content)
    except PodcastVirhe as exc:
        db.execute("UPDATE podcasts SET checked_at = ?, last_error = ? WHERE id = ?", (time.time(), str(exc)[:300], podcast_id))
        raise
    db.execute("UPDATE podcasts SET title = ?, author = ?, description = ?, image_url = ?, checked_at = ?, last_error = '' WHERE id = ?",
               (tiedot["title"], tiedot["author"], tiedot["description"], tiedot["image_url"], time.time(), podcast_id))
    podcast = db.one("SELECT * FROM podcasts WHERE id = ?", (podcast_id,)) or podcast
    for j in jaksot[:200]:
        db.execute(
            "INSERT INTO episodes (podcast_id, guid, title, description, published, duration, enclosure_url, mime, size, created_at) "
            "VALUES (?,?,?,?,?,?,?,?,?,?) ON CONFLICT(podcast_id, guid) DO UPDATE SET title = excluded.title, "
            "description = excluded.description, duration = excluded.duration, enclosure_url = excluded.enclosure_url",
            (podcast_id, j["guid"], j["title"], j["description"], j["published"], j["duration"], j["enclosure_url"], j["mime"],
             j["size"], time.time()),
        )
    if not podcast.get("has_cover"):
        _kansikuva(podcast)
    n = pidettavia(podcast)
    uusimmat = db.rows("SELECT * FROM episodes WHERE podcast_id = ? ORDER BY published DESC, id DESC LIMIT ?", (podcast_id, n))
    for j in uusimmat:
        if j["state"] in ("new", "downloading") or (j["state"] == "failed" and not j["rel_path"]):
            _lataa(podcast, j)
    vanhat = db.rows("SELECT * FROM episodes WHERE podcast_id = ? AND state = 'ready' ORDER BY published DESC, id DESC LIMIT -1 OFFSET ?",
                     (podcast_id, n))
    for j in vanhat:
        (config.podcasts_dir / j["rel_path"]).unlink(missing_ok=True)
        db.execute("UPDATE episodes SET state = 'removed', rel_path = '' WHERE id = ?", (j["id"],))
    return podcast


class Ajastin:
    """Syötteiden tarkistus taustalla; `heraa()` tarkistaa heti (lisäys, päivityspyyntö)."""

    def __init__(self) -> None:
        self._stop = threading.Event()
        self._heratys = threading.Event()
        self._thread: threading.Thread | None = None
        self._jono: list[int] = []
        self._lukko = threading.Lock()

    def start(self) -> None:
        if self._thread and self._thread.is_alive():
            return
        self._stop.clear()
        self._thread = threading.Thread(target=self._loop, name="podcastit", daemon=True)
        self._thread.start()

    def stop(self) -> None:
        self._stop.set()
        self._heratys.set()

    def heraa(self, podcast_id: int | None = None) -> None:
        if podcast_id is not None:
            with self._lukko:
                if podcast_id not in self._jono:
                    self._jono.append(podcast_id)
        self._heratys.set()

    def _loop(self) -> None:
        while not self._stop.is_set():
            with self._lukko:
                jono, self._jono = self._jono, []
            vali = float(config.get("podcast_poll_hours") or 3) * 3600
            erantyneet = [r["id"] for r in db.rows("SELECT id FROM podcasts WHERE checked_at < ?", (time.time() - vali,))]
            for pid in dict.fromkeys(jono + erantyneet):
                if self._stop.is_set():
                    return
                try:
                    paivita(pid)
                except Exception as exc:  # yksi syöte ei kaada muita
                    db.log("warn", f"Podcast {pid}: {exc}")
            self._heratys.wait(60)
            self._heratys.clear()


ajastin = Ajastin()


# ------------------------------------------------------------------ rajapinta

def _julkinen(p: dict) -> dict:
    valmiita = db.one("SELECT COUNT(*) n FROM episodes WHERE podcast_id = ? AND state = 'ready'", (p["id"],))["n"]
    return {k: p[k] for k in ("id", "url", "title", "author", "description", "has_cover", "added_at", "checked_at", "last_error")} | {
        "ready": valmiita, "keep": pidettavia(p)}


@router.get("/api/podcasts")
def lista() -> dict:
    return {"podcasts": [_julkinen(p) for p in db.rows("SELECT * FROM podcasts ORDER BY title COLLATE NOCASE")]}


@router.post("/api/podcasts")
def lisaa(payload: dict = Body(...)) -> dict:
    url = str(payload.get("url") or "").strip()
    if not url.startswith(("http://", "https://")) or len(url) > 2000:
        raise HTTPException(400, "Syötteen osoite pitää alkaa http:// tai https://")
    olemassa = db.one("SELECT * FROM podcasts WHERE url = ?", (url,))
    if olemassa:
        return _julkinen(olemassa) | {"existing": True}
    try:
        tiedot, jaksot = jasenna(hae(url, SYOTE_MAX).content)
    except PodcastVirhe as exc:
        raise HTTPException(400, str(exc))
    keep = payload.get("keep")
    try:
        keep = max(1, min(int(keep), 100)) if keep is not None else 0
    except (TypeError, ValueError):
        raise HTTPException(400, "keep: 1–100")
    pid = db.execute("INSERT INTO podcasts (url, title, author, description, image_url, keep, added_at) VALUES (?,?,?,?,?,?,?)",
                     (url, tiedot["title"], tiedot["author"], tiedot["description"], tiedot["image_url"], keep, time.time()))
    db.log("info", f"Podcast lisätty: {tiedot['title']} ({len(jaksot)} jaksoa syötteessä)")
    ajastin.heraa(pid)
    return _julkinen(db.one("SELECT * FROM podcasts WHERE id = ?", (pid,)) or {}) | {"existing": False, "episodes": len(jaksot)}


@router.delete("/api/podcasts/{podcast_id}")
def poista(podcast_id: int) -> dict:
    p = db.one("SELECT * FROM podcasts WHERE id = ?", (podcast_id,))
    if not p:
        raise HTTPException(404, "Podcastia ei ole")
    polku = kansio(p)
    if config.podcasts_dir in polku.resolve().parents:
        shutil.rmtree(polku, ignore_errors=True)
    db.execute("DELETE FROM episodes WHERE podcast_id = ?", (podcast_id,))
    db.execute("DELETE FROM podcasts WHERE id = ?", (podcast_id,))
    db.log("info", f"Podcast poistettu: {p['title']}")
    return {"ok": True}


@router.post("/api/podcasts/{podcast_id}/refresh")
def paivitys(podcast_id: int) -> dict:
    if not db.one("SELECT id FROM podcasts WHERE id = ?", (podcast_id,)):
        raise HTTPException(404, "Podcastia ei ole")
    ajastin.heraa(podcast_id)
    return {"ok": True}


@router.get("/api/podcasts/{podcast_id}/episodes")
def jaksot(podcast_id: int, limit: int = Query(50, ge=1, le=200)) -> dict:
    if not db.one("SELECT id FROM podcasts WHERE id = ?", (podcast_id,)):
        raise HTTPException(404, "Podcastia ei ole")
    rivit = db.rows("SELECT id, podcast_id, title, description, published, duration, size, state, error FROM episodes "
                    "WHERE podcast_id = ? ORDER BY published DESC, id DESC LIMIT ?", (podcast_id, limit))
    return {"episodes": rivit}


@router.get("/api/podcasts/{podcast_id}/cover")
def kansi(podcast_id: int) -> FileResponse:
    p = db.one("SELECT * FROM podcasts WHERE id = ?", (podcast_id,))
    if not p or not p["has_cover"]:
        raise HTTPException(404, "Ei kansikuvaa")
    kuva = kansio(p) / "kansi"
    tyyppi = (kansio(p) / "kansi.tyyppi")
    if not kuva.is_file():
        raise HTTPException(404, "Ei kansikuvaa")
    return FileResponse(kuva, media_type=tyyppi.read_text(encoding="utf-8") if tyyppi.is_file() else "image/jpeg",
                        headers={"Cache-Control": "max-age=86400"})


@router.get("/api/episodes/{episode_id}/audio")
def aani(episode_id: int) -> FileResponse:
    j = db.one("SELECT * FROM episodes WHERE id = ?", (episode_id,))
    if not j or j["state"] != "ready" or not j["rel_path"]:
        raise HTTPException(404, "Jakso ei ole ladattu")
    polku = (config.podcasts_dir / j["rel_path"]).resolve()
    if config.podcasts_dir.resolve() not in polku.parents or not polku.is_file():
        raise HTTPException(404, "Jakso ei ole ladattu")
    return FileResponse(polku, media_type=j["mime"] or "audio/mpeg")
