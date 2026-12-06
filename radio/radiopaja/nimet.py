"""Kappaleen nimen ja esittäjän siistiminen hakusanasta tai otsikosta."""
from __future__ import annotations

import re


def split_query(query: str) -> tuple[str, str]:
    """'Esittäjä - Kappale' / 'Esittäjä – Kappale' -> (esittäjä, kappale)."""
    for dash in (" - ", " – ", " — ", " -", "–"):
        if dash in query:
            artist, _, title = query.partition(dash)
            return artist.strip(), title.strip()
    return "", query.strip()


OFFICIAL = re.compile(
    r"(\s*[\(\[]\s*([^\)\]]*?)\s*[\)\]])|(\b(official|oficial|visualizer|lyric|audio|mv|m/v|performance|hq|hd|remaster(ed)?)\b)",
    re.I,
)
KEY = re.compile(
    r"\b(official|oficial|visualizer|lyric|audio|mv|m/v|video|performance|hq|hd|remaster(ed)?)\b", re.I
)
# monisanainen koriste, joka pitää pudottaa kokonaan ("Performance Video")
PHRASE = re.compile(r"\b(official\s+|oficial\s+)?(music|performance|lyric(al)?|dance)\s+video\b", re.I)


def clean_title(title: str) -> str:
    """Pudota videon otsikon koristeet: "(Official Video)", "[Lyric Video]" jne."""
    def drop(m: re.Match) -> str:
        inner = m.group(2)
        if inner is None:              # paljas avainsana
            return " " if KEY.fullmatch(m.group(0).strip()) else m.group(0)
        return " " if KEY.search(inner) and not re.search(r"\b(remix|feat|ft\.|live)\b", inner, re.I) else m.group(0)

    text = PHRASE.sub(" ", title)
    text = OFFICIAL.sub(drop, text)
    text = re.sub(r"@[\w.]+", " ", text)            # @kanavatunniste
    text = re.sub(r"\(\s*\)|\[\s*\]", " ", text)
    text = re.sub(r"[\u200b-\u200d\u2060\ufeff\u00ad]", "", text)   # näkymättömät merkit
    text = re.sub(r"\s+", " ", text).strip(" -–—|\"'’")
    # koristeiden pudotus voi jättää parittoman lainausmerkin: pudota ylimääräinen.
    # Heittomerkki sanan sisällä tai lopussa (Don't, Cryin') jää paikoilleen.
    for quote in ('"', "“", "”", "‘", "’"):
        if text.count(quote) % 2:
            head, _, tail = text.rpartition(quote)
            text = (head + tail).strip()
    if text.count("'") % 2:
        text = re.sub(r"(^|\s)'", r"\1", text)          # avaava lainaus
        if text.count("'") % 2 and text.endswith("'"):
            text = text[:-1]                             # vastaava sulkeva lainaus
    return text.strip(" -–—\"'’")
