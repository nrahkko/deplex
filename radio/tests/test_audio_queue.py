"""Tunnistusjono: kiireellisyys, vanhentuminen ja vastauksen perille meno."""
from __future__ import annotations

import queue
import time

from radiopaja import audio


def job(priority: int, seq: int, name: str, deadline: float | None = None):
    box: queue.Queue = queue.Queue(maxsize=1)
    if deadline is None:
        deadline = time.time() + 60
    # määräaika on listana, jotta rajoitusodotus voi siirtää sitä (ks. _extend_monitors)
    return (priority, seq, name, box, [deadline]), box


def test_toive_menee_seurannan_ohi():
    worker = audio._Worker()
    worker._queue.put(job(1, 1, "/tmp/mon1.wav")[0])
    worker._queue.put(job(0, 2, "/tmp/probe.wav")[0])
    assert worker._queue.get()[2] == "/tmp/probe.wav"
    assert worker._queue.get()[2] == "/tmp/mon1.wav"


def test_sama_kiireellisyys_sailyy_saapumisjarjestyksessa():
    worker = audio._Worker()
    for index in range(3):
        worker._queue.put(job(1, index, f"/tmp/m{index}.wav")[0])
    assert [worker._queue.get()[2] for _ in range(3)] == ["/tmp/m0.wav", "/tmp/m1.wav", "/tmp/m2.wav"]


def test_close_havaitaan_jonosta():
    worker = audio._Worker()
    worker.close()
    assert worker._queue.get()[2] is None


def test_put_ei_kaadu_taysiin_jonoon():
    taysi: queue.Queue = queue.Queue(maxsize=1)
    taysi.put("ensimmäinen")
    audio._Worker._put(taysi, "toinen")
    assert taysi.get() == "ensimmäinen"


def test_vanhentunut_seurantakutsu_ohitetaan_ilman_kutsua():
    """Jono ei pysähdy vanhentuneeseen näytteeseen."""
    worker = audio._Worker()
    työ, vastaus = job(1, 1, "/tmp/olematon.wav", deadline=time.time() - 1)
    worker._queue.put(työ)
    worker._ensure()
    try:
        assert vastaus.get(timeout=30) == {"ok": False, "error": "Ohitettu"}
    finally:
        worker.close()


def test_puuttunut_nayte_ei_kaada_tyota():
    """Kysyjä ehti siivota näytteen: jono vastaa FileNotFoundErrorilla."""
    worker = audio._Worker()
    työ, vastaus = job(1, 1, "/tmp/ei-ole-tallaista.wav")
    worker._queue.put(työ)
    worker._ensure()
    try:
        tulos = vastaus.get(timeout=30)
        assert isinstance(tulos, FileNotFoundError)
    finally:
        worker.close()

    # recognize tunnistaa saman syyn ja kertoo sen siististi
    assert audio.recognize("/tmp/ei-ole-tallaista.wav") == {"ok": False, "error": "Näytettä ei ole"}


def test_jonon_pituus_luetaan_oikein():
    worker = audio._Worker()
    assert worker.pending() == 0
    worker._queue.put(job(1, 1, "/tmp/a.wav")[0])
    worker._queue.put(job(1, 2, "/tmp/b.wav")[0])
    assert worker.pending() == 2


def test_rajoitusodotus_siirtaa_seurannan_maaraikaa():
    """Rajoituksen aikana jonossa odottava seurantanäyte ei saa vanhentua."""
    worker = audio._Worker()
    mon = job(1, 1, "/tmp/mon.wav", deadline=time.time() + 10)
    toive = job(0, 2, "/tmp/probe.wav", deadline=time.time() + 10)
    worker._queue.put(mon[0])
    worker._queue.put(toive[0])
    worker._extend_monitors(70)
    assert worker._queue.get()[4][0] < time.time() + 15  # toive (0) tulee ensin, ei siirretty
    assert worker._queue.get()[4][0] > time.time() + 70  # seuranta siirtyi odotuksen verran
