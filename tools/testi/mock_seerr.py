#!/usr/bin/env python3
"""Testi-Seerr (beta.18): haku, toiveet, käyttäjälista, trailerit ja TMDb-julisteet.

Portti 9400. Vain kehitys. Ohjaus:
  GET  /_test/state   kirjatut pyynnöt (toiveet X-Api-User-otsakkeineen, hakujen raakakyselyt, laskurit)
  POST /_test/reset   tila alkuun
  POST /_test/fail    {"on": true} = kaikki Seerr-kutsut vastaavat 500
  POST /_test/media   {"key": "movie:1001", "status": 5} = median tila (5 = saatavilla)
  POST /_test/decide  {"id": 1, "status": 2|3} = pyyntö hyväksytty tai hylätty suoraan Seerrissä
beta.19: pyynnöillä on numero ja tila (1 odottaa, 2 hyväksytty, 3 hylätty); /request/{id},
/request/{id}/approve|decline ja movie|tv-tiedot (nimi, juliste, mediaInfo pyyntöineen).
"""
import json
import re
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit

API_KEY = "testi-seerr-avain"
def make_jpeg():
    """Pieni oikea JPEG-juliste (2:3), jotta selaintestin kuvakaappaus näyttää julisteen."""
    try:
        import io

        from PIL import Image, ImageDraw
        img = Image.new("RGB", (120, 180), (32, 64, 110))
        d = ImageDraw.Draw(img)
        d.rectangle([10, 120, 110, 170], fill=(224, 188, 104))
        out = io.BytesIO()
        img.save(out, "JPEG", quality=80)
        return out.getvalue()
    except Exception:  # noqa: BLE001
        return b"\xff\xd8\xff\xd9"


JPEG = make_jpeg()


def fresh():
    # Pyyntö 900: joku muu toivoi "Jo pyydetty" (1003) aiemmin, odottaa hyväksyntää.
    return {"requests": [], "requested": ["movie:1003"], "queries": [], "user_calls": 0, "movie_calls": {}, "tv_calls": {},
            "fail": False, "bad_keys": 0, "fail_decide": False,
            "req": {"900": {"id": 900, "status": 1, "key": "movie:1003", "user": "3"}},
            "media": {"movie:1003": 2, "movie:1004": 5}, "decisions": []}


def media_info(key):
    reqs = [{"id": r["id"], "status": r["status"]} for r in S["req"].values() if r["key"] == key]
    status = S["media"].get(key)
    if status is None and not reqs:
        return None
    return {"status": status or 1, "requests": reqs}


TITLES = {"7001": ("Kotikokki", "2010-01-01", "/kk1.jpg"), "613009": ("Top Gun: Maverick", "2023-01-01", None), "1001": ("Toivottu elokuva", "2023-05-01", "/abcDEF123.jpg"), "2002": ("Pohjoinen sarja", "2019-01-10", None),
          "1003": ("Jo pyydetty", "2024-02-02", None), "1004": ("Kirjastossa oleva", "2024-03-03", None)}


# beta.61: tallenteiden tunnistus. Haku "top gun" ja "beck" palauttavat omat tuloksensa, ja elokuvilla 613001–613003
# on täydet tiedot (kuvaus, lajityypit, tekijät, kuvat).
TALLENNEHAUT = {
    "top gun": [
        {"id": 613002, "mediaType": "movie", "title": "Top Gun", "originalTitle": "Top Gun", "releaseDate": "1986-05-16", "posterPath": "/tg86.jpg"},
        {"id": 613001, "mediaType": "movie", "title": "Top Gun: Maverick", "originalTitle": "Top Gun: Maverick",
         "releaseDate": "2022-05-24", "overview": "Maverick palaa.", "posterPath": "/tgm1.jpg"},
        {"id": 613009, "mediaType": "tv", "name": "Top Gun: Maverick", "firstAirDate": "2023-01-01"},
    ],
    # 1.12.0: sama nimi elokuvana ja sarjana (laji ratkaisee).
    "kotikokki": [
        {"id": 7002, "mediaType": "movie", "title": "Kotikokki", "originalTitle": "Kotikokki", "releaseDate": "2001-01-01"},
        {"id": 7001, "mediaType": "tv", "name": "Kotikokki", "originalName": "Kotikokki", "firstAirDate": "2010-01-01", "posterPath": "/kk1.jpg"},
    ],
    "beck": [
        {"id": 613003, "mediaType": "movie", "title": "Beck 31 – Kartelli", "originalTitle": "Beck 31 - Steinar",
         "releaseDate": "2015-01-01", "posterPath": "/beck31.jpg"},
    ],
}
TAYDET = {
    "613001": {"id": 613001, "title": "Top Gun: Maverick", "originalTitle": "Top Gun: Maverick", "releaseDate": "2022-05-24",
             "overview": "Yli kolmenkymmenen vuoden jälkeen Maverick kouluttaa uuden sukupolven.", "tagline": "Tunne tarve.",
             "voteAverage": 8.2, "posterPath": "/tgm1.jpg", "backdropPath": "/tgmtausta.jpg",
             "genres": [{"id": 28, "name": "Toiminta"}, {"id": 18, "name": "Draama"}],
             "credits": {"cast": [{"name": "Tom Cruise", "character": "Pete Mitchell", "profilePath": "/tc1.jpg"},
                                  {"name": "Miles Teller", "character": "Rooster", "profilePath": None}],
                         "crew": [{"name": "Joseph Kosinski", "job": "Director"}, {"name": "Leikkaaja", "job": "Editor"}]}},
    "613002": {"id": 613002, "title": "Top Gun", "originalTitle": "Top Gun", "releaseDate": "1986-05-16", "overview": "Alkuperäinen.",
             "voteAverage": 7.0, "posterPath": "/tg86.jpg", "genres": [{"id": 28, "name": "Toiminta"}], "credits": {"cast": [], "crew": []}},
    "613003": {"id": 613003, "title": "Beck 31 – Kartelli", "originalTitle": "Beck 31 - Steinar", "releaseDate": "2015-01-01",
             "overview": "Ravintoloitsijan murha.", "voteAverage": 6.1, "posterPath": "/beck31.jpg", "genres": [{"id": 80, "name": "Rikos"}],
             "credits": {"cast": [{"name": "Peter Haber", "character": "Martin Beck", "profilePath": None}], "crew": []}},
}


S = fresh()


def results():
    return [
        {"id": 1001, "mediaType": "movie", "title": "Toivottu elokuva", "originalTitle": "Wished Film",
         "releaseDate": "2023-05-01", "overview": "Elokuva, jota kirjastossa ei ole.", "posterPath": "/abcDEF123.jpg"},
        {"id": 2002, "mediaType": "tv", "name": "Pohjoinen sarja", "originalName": "Pohjoinen sarja",
         "firstAirDate": "2019-01-10", "overview": "Sarja, josta osa on kirjastossa.", "posterPath": None,
         "mediaInfo": {"status": 4}},
        {"id": 1003, "mediaType": "movie", "title": "Jo pyydetty", "releaseDate": "2024-02-02", "mediaInfo": {"status": 2}},
        {"id": 1004, "mediaType": "movie", "title": "Kirjastossa oleva", "releaseDate": "2024-03-03",
         "mediaInfo": {"status": 5, "jellyfinMediaId": "TO-BE-SET"}},
        {"id": 5, "mediaType": "person", "name": "Näyttelijä"},
        {"id": 1006, "mediaType": "movie", "title": "Aikuisviihde", "adult": True},
    ]


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):
        pass

    def send(self, code, body=None, ctype="application/json", raw=None):
        data = raw if raw is not None else (b"" if body is None else json.dumps(body).encode())
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def body(self):
        n = int(self.headers.get("Content-Length") or 0)
        return json.loads(self.rfile.read(n) or b"null") if n else None

    def authorized(self):
        if self.headers.get("X-Api-Key") != API_KEY:
            S["bad_keys"] += 1
            self.send(401, {"message": "Unauthorized"})
            return False
        if S["fail"]:
            self.send(500, {"message": "testivika"})
            return False
        return True

    def do_GET(self):
        u = urlsplit(self.path)
        path, q = u.path, parse_qs(u.query)
        if path == "/_test/state":
            return self.send(200, S)
        if path.startswith("/tmdb/t/p/"):
            m = re.fullmatch(r"/tmdb/t/p/(w185|w342|w780|w1280)/([A-Za-z0-9]+\.(jpg|png))", path)
            if not m:
                return self.send(404, {"message": "ei"})
            if m.group(2) == "html.jpg":
                return self.send(200, raw=b"<html>ei kuva</html>", ctype="text/html")
            if m.group(2) == "puuttuu.jpg":
                return self.send(404, raw=b"", ctype="text/plain")
            return self.send(200, raw=JPEG, ctype="image/jpeg")
        m = re.fullmatch(r"/vi/([A-Za-z0-9_-]{11})/mqdefault\.jpg", path)
        if m:
            # 1.5: YouTube-pikkukuvat (i.ytimg.com); "puuttuu____" = 404 kuten YouTubella, "htmlsivu___" = väärä tyyppi.
            S.setdefault("kuvahaut", []).append(m.group(1))
            if m.group(1) == "puuttuu____":
                return self.send(404, raw=b"", ctype="text/plain")
            if m.group(1) == "htmlsivu___":
                return self.send(200, raw=b"<html>ei kuva</html>", ctype="text/html")
            return self.send(200, raw=JPEG, ctype="image/jpeg")
        if not path.startswith("/api/v1/"):
            return self.send(404, {"message": "ei"})
        if not self.authorized():
            return None
        if path == "/api/v1/status":
            # beta.33: Asetukset → Liitännäiset näyttää version.
            return self.send(200, {"version": "2.7.3", "commitTag": "testi"})
        if path == "/api/v1/search":
            S["queries"].append(u.query)
            query = q.get("query", [""])[0]
            if "tyhjä" in query:
                return self.send(200, {"page": 1, "totalPages": 1, "totalResults": 0, "results": []})
            for avain, tulokset in TALLENNEHAUT.items():
                if avain in query.lower():
                    return self.send(200, {"page": 1, "totalPages": 1, "totalResults": len(tulokset), "results": tulokset})
            res = results()
            res[3]["mediaInfo"]["jellyfinMediaId"] = S.get("library_item", "")
            return self.send(200, {"page": 1, "totalPages": 1, "totalResults": len(res), "results": res})
        if path == "/api/v1/user":
            S["user_calls"] += 1
            return self.send(200, {"pageInfo": {"pages": 1, "results": 3}, "results": [
                {"id": 1, "email": "Aino@Example.test", "permissions": 2},
                {"id": 3, "email": "juhni@example.test", "permissions": 32},
                {"id": 7, "email": "media-toiveet@example.test", "permissions": 32},
            ]})
        m = re.fullmatch(r"/api/v1/request/(\d+)", path)
        if m:
            r = S["req"].get(m.group(1))
            if not r:
                return self.send(404, {"message": "Request not found."})
            kind, tmdb = r["key"].split(":")
            return self.send(200, {"id": r["id"], "status": r["status"], "type": kind,
                                   "media": {"tmdbId": int(tmdb), "status": S["media"].get(r["key"], 2)}})
        m = re.fullmatch(r"/api/v1/collection/(\d+)", path)
        if m:
            # 1.2: TMDb-kokoelma (nimi, kuvaus, kuvat).
            S.setdefault("collection_calls", {})[m.group(1)] = S.get("collection_calls", {}).get(m.group(1), 0) + 1
            if m.group(1) == "9999":
                return self.send(404, {"message": "Collection not found."})
            if m.group(1) == "777":
                # 1.2.1: kuten Seerr, kun TMDb vastaa 404: 500 eikä 404.
                return self.send(500, {"message": "Unable to retrieve collection."})
            return self.send(200, {"id": int(m.group(1)), "name": f"Testikokoelma {m.group(1)}", "overview": "Kokoelman kuvaus.",
                                   "posterPath": "/kok1.jpg", "backdropPath": "/koktausta.jpg", "parts": []})
        m = re.fullmatch(r"/api/v1/(movie|tv)/(\d+)", path)
        if m:
            kind, tmdb = m.group(1), m.group(2)
            calls = S["movie_calls" if kind == "movie" else "tv_calls"]
            calls[tmdb] = calls.get(tmdb, 0) + 1
            if kind == "movie" and tmdb in TAYDET:
                return self.send(200, dict(TAYDET[tmdb], mediaInfo=None, relatedVideos=[]))
            if kind == "movie" and tmdb == "613999":
                return self.send(404, {"message": "Movie not found."})
            title, date, poster = TITLES.get(tmdb, (f"TMDb {tmdb}", "2020-01-01", None))
            base = {"id": int(tmdb), "posterPath": poster, "mediaInfo": media_info(f"{kind}:{tmdb}")}
            base.update({"title": title, "releaseDate": date} if kind == "movie" else {"name": title, "firstAirDate": date})
            videos = []
            if kind == "movie" and tmdb == "4242":
                videos = [
                    {"site": "YouTube", "type": "Teaser", "key": "aaaaaaaaaaa", "name": "Teaser"},
                    {"site": "YouTube", "type": "Trailer", "key": "bbbbbbbbbbb", "name": "Virallinen traileri"},
                    # 1.5: lisämateriaalit (Vimeo ja tuntematon tyyppi jäävät pois).
                    {"site": "YouTube", "type": "Clip", "key": "fffffffffff", "name": "Kohtaus tunturilla"},
                    {"site": "YouTube", "type": "Featurette", "key": "ddddddddddd", "name": "Revontulten tekeminen"},
                    {"site": "Vimeo", "type": "Featurette", "key": "123456", "name": "Vimeo-video"},
                    {"site": "YouTube", "type": "Behind the Scenes", "key": "eeeeeeeeeee", "name": "Kuvauksissa Inarissa"},
                    {"site": "YouTube", "type": "Recap", "key": "ggggggggggg", "name": "Tuntematon tyyppi"},
                ]
            if kind == "tv" and tmdb == "5151":
                videos = [{"site": "YouTube", "type": "Trailer", "key": "ccccccccccc", "name": "Sarjan traileri"}]
            base["relatedVideos"] = videos
            return self.send(200, base)
        return self.send(404, {"message": "ei"})

    def do_POST(self):
        path = urlsplit(self.path).path
        b = self.body()
        if path == "/_test/reset":
            S.clear()
            S.update(fresh())
            S["library_item"] = (b or {}).get("library_item", "")
            return self.send(200, {"ok": True})
        if path == "/_test/fail":
            S["fail"] = bool((b or {}).get("on"))
            return self.send(200, {"ok": True})
        if path == "/_test/media":
            S["media"][(b or {})["key"]] = (b or {}).get("status")
            return self.send(200, {"ok": True})
        if path == "/_test/decide":
            r = S["req"][str((b or {})["id"])]
            r["status"] = (b or {})["status"]
            if r["status"] == 2:
                S["media"][r["key"]] = 3
            return self.send(200, {"ok": True})
        if path == "/_test/fail_decide":
            S["fail_decide"] = bool((b or {}).get("on"))
            return self.send(200, {"ok": True})
        if path == "/_test/library":
            S["library_item"] = (b or {}).get("id", "")
            return self.send(200, {"ok": True})
        m = re.fullmatch(r"/api/v1/request/(\d+)/(approve|decline)", path)
        if m:
            if not self.authorized():
                return None
            if self.headers.get("X-Api-User"):
                return self.send(400, {"message": "päätös ylläpitäjän avaimella ilman X-Api-User-otsaketta"})
            if S["fail_decide"]:
                return self.send(500, {"message": "testivika"})
            r = S["req"].get(m.group(1))
            if not r:
                return self.send(404, {"message": "Request not found."})
            r["status"] = 2 if m.group(2) == "approve" else 3
            if r["status"] == 2:
                S["media"][r["key"]] = 3
            S["decisions"].append({"id": r["id"], "what": m.group(2)})
            return self.send(200, {"id": r["id"], "status": r["status"]})
        if path != "/api/v1/request":
            return self.send(404, {"message": "ei"})
        if not self.authorized():
            return None
        user = self.headers.get("X-Api-User")
        S["requests"].append({"user": user, "body": b})
        key = f"{b.get('mediaType')}:{b.get('mediaId')}"
        if key in S["requested"]:
            return self.send(409, {"message": "Request for this media already exists."})
        S["requested"].append(key)
        status = 2 if user == "1" else 1
        rid = 1 + len([k for k in S["req"] if int(k) < 900])
        S["req"][str(rid)] = {"id": rid, "status": status, "key": key, "user": user}
        S["media"].setdefault(key, 3 if status == 2 else 2)
        return self.send(201, {"id": rid, "status": status, "type": b.get("mediaType")})


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", 9400), H).serve_forever()
