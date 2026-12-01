# Channel logo tiles

Deplex does not ship channel logos: they are the broadcasters' trademarks and are not covered by the AGPL.
Without a logo a channel is shown with its number and short name, which works everywhere.

To use logos with your own M3U list (`tvg-logo="/livetv/logos/<file>.png"`, see `docs/live-tv.md`), make the tiles
yourself. `tyokalut/logolahteet.tsv` lists public sources for common Nordic and European channels
(`<id><TAB><url>`); `tyokalut/tee_laatat.py` turns the downloads into uniform 480×270 tiles on a light background, so
they look the same on the web, the TV app and Chromecast.

```sh
cd deploy/livetv/logot
mkdir -p raw v1
grep -v '^#' tyokalut/logolahteet.tsv | while IFS="$(printf '\t')" read -r id url; do
  curl -fsSL "$url" -o "raw/$id.png" || echo "failed: $id"
done
python3 tyokalut/tee_laatat.py raw/ v1/   # needs Pillow (pip install pillow)
```

Copy the tiles from `v1/` into the `logos/` folder of your live TV directory (the one mounted at `/livetv`) and point
`tvg-logo` at them.

Check each logo's licence yourself before publishing the tiles anywhere; for use on your own server you only
display them to your household.
