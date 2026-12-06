"""Kanavan oman tunnuksen siivous ICY-otsikosta."""
from radiopaja.radio import ChannelTap


def tap(name: str) -> ChannelTap:
    return ChannelTap({"id": 1, "name": name, "url": "http://x"})


def test_kanavatunnus_poistuu_otsikosta():
    meta = {
        "title": "Kaaosradio 24h Su Hard Techno/ Trance Freeform - 6head slug - Forgotten",
        "artist": "Kaaosradio 24h Su Hard Techno/ Trance Freeform",
        "song": "6head slug - Forgotten",
    }
    out = tap("Kaaosradio")._strip_channel_prefix(meta)
    assert out["title"] == "6head slug - Forgotten"
    assert out["song"] == "Forgotten"


def test_muu_otsikko_sailyy_ennallaan():
    meta = {"title": "Katy Perry - Last Friday Night", "artist": "Katy Perry"}
    assert tap("Kaaosradio")._strip_channel_prefix(meta) == meta


def test_pelkkä_tunnus_ei_jata_tyhjaa():
    meta = {"title": "Kaaosradio", "artist": ""}
    assert tap("Kaaosradio")._strip_channel_prefix(meta) == meta
