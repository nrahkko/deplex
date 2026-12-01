#!/usr/bin/env python3
"""README screenshots (docs/images/) from a fresh demo instance.

Start the demo first (separate terminals):
  python3 tools/docs/demo_jellyfin.py
  sh tools/docs/demo_core.sh            # fresh DEMO_DATA directory and an empty database
Then: python3 tools/docs/screenshots.py
"""
import io
import json
import os
import sys
import time
from pathlib import Path

from PIL import Image
from playwright.sync_api import sync_playwright

BASE = os.environ.get("DEMO_URL", "http://localhost:8080")
DATA = Path(os.environ.get("DEMO_DATA", "/tmp/deplex-demo-data"))
OUT = Path(__file__).resolve().parents[2] / "docs" / "images"
DESKTOP = {"width": 1440, "height": 900}
PHONE = {"width": 390, "height": 844}


def api(page, method, path, body=None, csrf=None, extra=None):
    headers = {"Content-Type": "application/json"}
    if csrf:
        headers["X-CSRF-Token"] = csrf
    headers.update(extra or {})
    r = page.request.fetch(BASE + path, method=method, headers=headers, data=json.dumps(body) if body is not None else None)
    if not r.ok:
        sys.exit(f"{method} {path}: {r.status} {r.text()[:200]}")
    return r.json() if r.text() else None


def settle(page, ms=900):
    page.wait_for_load_state("networkidle")
    page.wait_for_timeout(ms)


def shot(page, name, height=None):
    """Screenshot saved as WebP (quality 88): a tenth of the PNG size without banding in the blurred backdrops."""
    OUT.mkdir(parents=True, exist_ok=True)
    vp = page.viewport_size
    clip = {"x": 0, "y": 0, "width": vp["width"], "height": height} if height else None
    png = page.screenshot(clip=clip)
    path = OUT / f"{name}.webp"
    Image.open(io.BytesIO(png)).convert("RGB").save(path, quality=88, method=6)
    print("  ", path, path.stat().st_size // 1024, "kB")


def main():
    token = (DATA / "secrets" / "setup-token").read_text().strip()
    with sync_playwright() as p:
        browser = p.chromium.launch()

        # 1. Setup wizard: first screen on a phone and on a desktop.
        phone = browser.new_context(viewport=PHONE, device_scale_factor=2, locale="en-US")
        pg = phone.new_page()
        pg.goto(BASE + "/setup")
        settle(pg)
        shot(pg, "setup-phone")
        phone.close()

        ctx = browser.new_context(viewport=DESKTOP, locale="en-US")
        page = ctx.new_page()
        page.goto(BASE + "/setup")
        settle(page)
        shot(page, "setup")

        # 2. Finish setup through the same API the wizard uses.
        hdr = {"X-Setup-Token": token}
        api(page, "POST", "/api/setup/start", {"token": token})
        api(page, "POST", "/api/setup/admin",
            {"name": "Alex", "username": "alex", "password": "demo-password-123"}, extra=hdr)
        csrf = api(page, "GET", "/api/me")["csrf"]  # the admin session from the previous step
        api(page, "POST", "/api/setup/finish", {}, csrf=csrf)
        main_profile = api(page, "GET", "/api/profiles")["profiles"][0]
        api(page, "POST", "/api/session/profile", {"profileId": main_profile["id"]}, csrf=csrf)
        api(page, "POST", f"/api/profiles/{main_profile['id']}/pin", {"pin": "2468"}, csrf=csrf)
        api(page, "POST", "/api/profiles",
            {"name": "Kids", "kind": "child", "maxRating": "7", "avatarColor": "#4caf50"}, csrf=csrf)
        api(page, "POST", "/api/profiles", {"name": "Sam", "kind": "adult", "avatarColor": "#e07a5f"}, csrf=csrf)
        time.sleep(1.5)  # library scan in the demo engine

        # 3. Profile picker ("Who's watching?").
        api(page, "DELETE", "/api/session/profile", csrf=csrf)
        page.goto(BASE + "/")
        settle(page)
        shot(page, "profiles")

        # 4. Home, library and a title as the main profile.
        api(page, "POST", "/api/session/profile", {"profileId": main_profile["id"], "pin": "2468"}, csrf=csrf)
        page.goto(BASE + "/")
        settle(page, 1500)
        shot(page, "home")

        libs = api(page, "GET", "/api/libraries")["libraries"]
        movies = next(l for l in libs if l["name"] == "Movies")
        page.goto(f"{BASE}/kirjasto/{movies['id']}")
        settle(page, 1500)
        shot(page, "library")

        items = api(page, "GET", f"/api/items?parentId={movies['id']}&limit=20")
        first = next(i for i in items.get("items", []) if i["name"] == "The Long Polar Night")
        page.goto(f"{BASE}/kohde/{first['id']}")
        settle(page, 1500)
        shot(page, "title", height=620)  # hero only; the details list shows test metadata
        ctx.close()
        browser.close()


if __name__ == "__main__":
    main()
