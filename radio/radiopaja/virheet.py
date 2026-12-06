"""Yhteiset virheluokat."""
from __future__ import annotations


class DownloadError(RuntimeError):
    """Netistä lataus epäonnistui tai ei ole käytössä."""


class QuotaFull(DownloadError):
    """Päivän latauskiintiö on käytetty."""
