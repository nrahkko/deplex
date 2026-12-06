"""Skannauksen ja radarin keräämä tieto ei saa jäädä elämään omaa elämäänsä."""
from radiopaja import db  # noqa: F401


def test_clean_meta_title_sailyttaa_kanavatunnuksen_jalkeisen_osan():
    from radiopaja.radio import clean_meta_title

    assert clean_meta_title("Musiikkia, nu spelas Katy Perry - Last Friday Night") == (
        "Katy Perry - Last Friday Night"
    )
    # Tuntematon etuliite säilyy, jotta kappale ei katoa
    assert clean_meta_title("Uutiset: jotain muuta") == "Uutiset: jotain muuta"
