"""Asetukset: JSON-tiedosto + ympäristömuuttujat.

Kaikki polut ovat oletuksena tämän kansiorakenteen alla. Datakansio voidaan
siirtää muualle asetuksella `data_dir` tai ympäristömuuttujalla RADIOPAJA_DATA.

Ympäristömuuttujat (käytetään kontissa, eivät tallennu config.jsoniin):
    RADIOPAJA_CONFIG        asetustiedoston polku
    RADIOPAJA_DATA          datakansio
    RADIOPAJA_LIBRARY       kirjastokansio (esim. Jellyfinin musiikkikansio)
    RADIOPAJA_PODCASTS      podcastien jaksojen kansio (oletus data_dir/podcastit)
    RADIOPAJA_ENGINE=1      moottoritila: palvelu toimii toisen palvelun takana
    RADIOPAJA_UI=0          oma selainsivu pois
    RADIOPAJA_API_KEY_FILE  tiedosto, jossa rajapinnan avain
"""
from __future__ import annotations

import copy
import json
import os
from pathlib import Path
from typing import Any

BASE_DIR = Path(__file__).resolve().parent.parent
CONFIG_PATH = Path(os.environ.get("RADIOPAJA_CONFIG", BASE_DIR / "config.json"))

DEFAULTS: dict[str, Any] = {
    "port": 8787,
    "host": "127.0.0.1",
    "data_dir": str(BASE_DIR / "data"),
    "log_lines": 400,
    # Hakutyön kulku
    "wishlist_workers": 2,
    "match_seconds": 12,          # näytteen pituus sekunteina
    "match_min_score": 0.55,      # paras match-score jonka alle ei hyväksytä
    "match_retries": 2,           # uusi yritys eri kohdasta nauhaa
    "match_retry_delay_seconds": 25,
    "scan_loop_seconds": 6,
    "wish_timeout_seconds": 600,   # kauanko yksittäinen työ saa olla etenemättä ennen keskeytystä
    "scan_once_per_match": True,  # sama kanava korkeintaan kerran per haku
    # Toiveen kulku: radio ensin, netti viimeisenä
    "radio_wait_hours": 24.0,     # kauanko toive odottaa radiosta ennen kuin haetaan netistä
    "wish_max_days": 14,          # toive, jota ei saatu tässä ajassa, päättyy (0 = ei rajaa)
    # Kappaleen rajaus
    "min_song_seconds": 55,
    "max_song_seconds": 480,
    "lead_seconds": 1.0,
    "trail_seconds": 1.5,
    "pre_roll_seconds": 20.0,     # kuinka kauas taaksepäin alusta voi hakea
    "capture_format": "m4a",      # m4a | mp3 | wav
    "quiet_threshold_db": -45.0,  # hiljaisuuden raja (dBFS)
    "quiet_span_seconds": 1.2,
    "silence_scan_seconds": 420,
    "nowplaying_poll_seconds": 25,
    "quality_check": True,        # vertaa radioleikkeen kestoa kappaleen tunnettuun kestoon
    # Lataus netistä
    "download": True,             # False -> netistä ei ladata koskaan
    "download_daily_limit": 5,    # enintään näin monta latausta vuorokaudessa (0 = ei rajaa)
    "playlist_reserve": 1,        # näin monta päivän latausta jää aina toiveille
    "download_dir": None,         # None -> data_dir/downloads
    "download_format": "best",
    "download_timeout_seconds": 300,
    "radio_recorder_base": None,  # esim. http://recorder.local:4711
    "radio_quality": "hifi",      # hifi | norm | low (jos palvelin tukee)
    "radio_only_default": False,  # True -> äänitetään aina radiosta
    # Kirjasto
    "library": True,
    "library_dir": None,          # None -> data_dir/tracks ja downloads; muuten Esittäjä/Kappale tähän kansioon
    "auto_grab": True,            # nauhoita heti, kun toivottu kappale alkaa soida jollain kanavalla
    "auto_grab_cooldown_minutes": 40,
    # Seuranta
    "monitor_on_start": True,     # käynnistä seuranta heti
    "monitor_mode": "demand",     # demand = kuuntele vain tarpeen mukaan | always = jatkuvasti
    "demand_linger_seconds": 300,  # kuinka kauan kuuntelu jatkuu viimeisen tarpeen jälkeen
    "icy_trust_seconds": 420,     # näin tuore kanavan oma tieto korvaa Shazam-näytteen (0 = ei koskaan)
    "watcher": True,              # soittolistojen seuraus
    # Live-radio ja soittohistoria (0.3)
    "history_days": 7,            # kanavien soittohistoria säilyy näin monta päivää
    "listen_max": 4,              # yhtä aikaa välitettäviä live-kuunteluja
    # Podcastit (0.3)
    "podcasts_dir": None,         # None -> data_dir/podcastit
    "podcast_poll_hours": 3.0,    # syötteiden tarkistusväli
    "podcast_keep": 10,           # uusimmat jaksot, jotka pidetään ladattuina podcastia kohden
    "podcast_max_mb": 500,        # yhden jakson enimmäiskoko
    "seen_retention_days": 60,
    # Toisen palvelun takana
    "recording": True,            # 0.4: kappaletoiveet ja nauhoitus kanavalta (False = vain live-radio ja podcastit)
    "shazam": True,               # 0.4: tunnistus Shazamilla (False = vain kanavan oma kappaletieto)
    "live": True,                 # 0.5: live-radion kuuntelu ja opas (False = ei kuuntelua eikä opasta)
    "podcast": True,              # 0.5: podcastit (False = ei tilauksia, syötteitä ei haeta)
    "engine": False,              # moottoritila: tiukemmat tarkistukset, ks. README
    "ui": True,                   # oma selainsivu
    "allowed_hosts": "",          # moottoritilassa sallitut sisäverkon isännät pilkuilla (esim. oma Icecast)
    "contact": "",                # yhteystieto radioasemille User-Agent-otsakkeeseen
}

# Näitä ei muuteta rajapinnasta koskaan: ne ovat käynnistyksen asetuksia.
STARTUP_ONLY = {"data_dir", "host", "port", "engine", "ui", "allowed_hosts"}
# Moottoritilassa lukitut: polut ja osoitteet, joilla palvelin saataisiin
# kirjoittamaan tai ottamaan yhteyttä muualle kuin on tarkoitus.
ENGINE_LOCKED = {"download_dir", "library_dir", "podcasts_dir", "radio_recorder_base", "contact"}

CHANNEL_DEFAULTS: dict[str, Any] = {
    "enabled": True,
    "priority": 50,
    "note": "",
}


def _truthy(value: str) -> bool:
    return value.strip().lower() in ("1", "true", "yes", "on", "kyllä")


class Config:
    def __init__(self, path: Path = CONFIG_PATH) -> None:
        self.path = path
        self._data: dict[str, Any] = {}

    # --- lataus ja tallennus -------------------------------------------------
    def load(self) -> None:
        data = copy.deepcopy(DEFAULTS)
        if self.path.exists():
            try:
                stored = json.loads(self.path.read_text(encoding="utf-8"))
                if isinstance(stored, dict):
                    data.update({k: v for k, v in stored.items() if k in DEFAULTS or k.startswith("_")})
                    if "channels" in stored:
                        data["channels"] = stored["channels"]
            except (OSError, json.JSONDecodeError):
                pass
        if os.environ.get("RADIOPAJA_DATA"):
            data["data_dir"] = os.environ["RADIOPAJA_DATA"]
        elif os.environ.get("PYTEST_CURRENT_TEST"):
            # config.json voi jäädä testiajosta osoittamaan väliaikaiseen
            # kansioon, joka on jo poistettu; silloin oletusdata on oikeampi.
            data_dir = Path(str(data.get("data_dir") or ""))
            if not data_dir.is_dir():
                data["data_dir"] = DEFAULTS["data_dir"]
        for key, value in self._env().items():
            data[key] = value
        self._data = data

    @staticmethod
    def _env() -> dict[str, Any]:
        """Ympäristöstä tulevat asetukset: voittavat tiedoston eivätkä tallennu siihen."""
        out: dict[str, Any] = {}
        if os.environ.get("RADIOPAJA_LIBRARY"):
            out["library_dir"] = os.environ["RADIOPAJA_LIBRARY"]
        if os.environ.get("RADIOPAJA_PODCASTS"):
            out["podcasts_dir"] = os.environ["RADIOPAJA_PODCASTS"]
        if os.environ.get("RADIOPAJA_ENGINE"):
            out["engine"] = _truthy(os.environ["RADIOPAJA_ENGINE"])
        if os.environ.get("RADIOPAJA_UI"):
            out["ui"] = _truthy(os.environ["RADIOPAJA_UI"])
        # 0.4: kytkimet, joita asetussivu ei voi ohittaa, kun ne tulevat ympäristöstä (esim. Deplexin asennus)
        if os.environ.get("RADIOPAJA_RECORDING"):
            out["recording"] = _truthy(os.environ["RADIOPAJA_RECORDING"])
        if os.environ.get("RADIOPAJA_SHAZAM"):
            out["shazam"] = _truthy(os.environ["RADIOPAJA_SHAZAM"])
        # 0.5: ominaisuudet valittavissa erikseen (Deplexin asennus: nauhoitin, live-radio, podcastit)
        if os.environ.get("RADIOPAJA_LIVE"):
            out["live"] = _truthy(os.environ["RADIOPAJA_LIVE"])
        if os.environ.get("RADIOPAJA_PODCAST"):
            out["podcast"] = _truthy(os.environ["RADIOPAJA_PODCAST"])
        return out

    def save(self) -> None:
        self.path.parent.mkdir(parents=True, exist_ok=True)
        data = dict(self._data)
        if os.environ.get("RADIOPAJA_DATA"):
            # testiajo ei saa jättää config.jsoniin väliaikaista datakansiota
            data.pop("data_dir", None)
        for key in self._env():
            data.pop(key, None)
        tmp = self.path.with_suffix(".json.tmp")
        tmp.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8")
        tmp.replace(self.path)

    # --- lukeminen ------------------------------------------------------------
    def get(self, key: str) -> Any:
        if not self._data:
            self.load()
        return self._data.get(key, DEFAULTS.get(key))

    def set(self, key: str, value: Any) -> None:
        if key not in DEFAULTS:
            raise KeyError(key)
        self._data[key] = value
        self.save()

    def update(self, values: dict[str, Any]) -> dict[str, Any]:
        """Aseta vain tunnetut avaimet, palauta asetetut."""
        changed = {}
        for key, value in values.items():
            if key in DEFAULTS:
                self.set(key, value)
                changed[key] = value
        return changed

    def locked(self, key: str) -> bool:
        """Saako asetusta muuttaa rajapinnasta?"""
        return key in STARTUP_ONLY or (bool(self.get("engine")) and key in ENGINE_LOCKED)

    def channels(self) -> list[dict[str, Any]]:
        return self._data.get("channels", [])

    def set_channels(self, channels: list[dict[str, Any]]) -> None:
        self._data["channels"] = channels
        self.save()

    # --- polut ----------------------------------------------------------------
    @property
    def data_dir(self) -> Path:
        path = Path(self.get("data_dir")).expanduser().resolve()
        path.mkdir(parents=True, exist_ok=True)
        return path

    def path_for(self, name: str) -> Path:
        path = self.data_dir / name
        path.mkdir(parents=True, exist_ok=True)
        return path

    @property
    def db_path(self) -> Path:
        return self.data_dir / "radiopaja.sqlite3"

    @property
    def track_dir(self) -> Path:
        return self.path_for("tracks")

    @property
    def download_dir(self) -> Path:
        if self.get("download_dir"):
            path = Path(self.get("download_dir")).expanduser().resolve()
            path.mkdir(parents=True, exist_ok=True)
            return path
        return self.path_for("downloads")

    @property
    def podcasts_dir(self) -> Path:
        """Podcastien jaksot: oma kansio, ei musiikkikirjastoon."""
        raw = self.get("podcasts_dir")
        path = Path(str(raw)).expanduser().resolve() if raw else self.data_dir / "podcastit"
        path.mkdir(parents=True, exist_ok=True)
        return path

    @property
    def library_dir(self) -> Path | None:
        """Yhteinen kirjastokansio, jos sellainen on asetettu."""
        if not self.get("library_dir"):
            return None
        path = Path(str(self.get("library_dir"))).expanduser().resolve()
        path.mkdir(parents=True, exist_ok=True)
        return path

    @property
    def tmp_dir(self) -> Path:
        return self.path_for("tmp")

    @property
    def api_key(self) -> str:
        """Rajapinnan avain tiedostosta. Tyhjä = avainta ei vaadita.

        Jos tiedosto on määritelty mutta sitä ei voi lukea, palautetaan arvo,
        jota mikään pyyntö ei voi antaa: virhe sulkee oven, ei avaa sitä.
        """
        path = os.environ.get("RADIOPAJA_API_KEY_FILE")
        if not path:
            return ""
        try:
            key = Path(path).read_text(encoding="utf-8").strip()
        except OSError:
            key = ""
        return key or "\0ei-luettavissa"

    def public(self) -> dict[str, Any]:
        """Asetukset ilman salaisuuksia, selainta varten."""
        out = {k: self._data.get(k) for k in DEFAULTS}
        out.pop("data_dir", None)
        out["data_dir"] = str(self.data_dir)
        return out


config = Config()
config.load()
