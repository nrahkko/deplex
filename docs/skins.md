# Looks (skins)

A *look* changes Deplex's colours and layout. Each profile chooses its own under **Settings → Profile and appearance → Look**.
The administrator can choose one look for everyone under **Administration → Server settings → Looks**; profiles
keep their own choice and get it back when the administrator removes it.

Built-in looks:

| Look | Layout |
|---|---|
| **Deplex** (default) | The original look. Only this look uses the themes (Night, Polar night, landscapes, your own colour). |
| **Theatre** | Black screen, tall featured title, wide (16:9) cards, red accent. |
| **Amber** | Sidebar on wide screens, grey gradient background, amber accent, posters. |
| **Midnight** | Midnight blue gradient, framed featured title, library tiles, rounded wide cards. |
| **Turquoise** | Black top bar, charcoal background, turquoise accent, wide cards. |

Text size and card density (Settings → Profile and appearance) work with every look.

## Making your own look

A look is a folder with a `manifest.json` and, if you like, a CSS file, images and fonts. **There is no JavaScript**:
a look can only change how Deplex looks, not what it does. A complete example is in
[`docs/skin-example/`](skin-example/).

```
tunturi/
├── manifest.json
├── ulkoasu.css        (optional)
├── tausta.webp        (optional: images .png .jpg .webp)
└── fontti.woff2       (optional: fonts .woff2)
```

### manifest.json

```json
{
  "id": "tunturi",
  "nimi": { "en": "Fell", "fi": "Tunturi" },
  "kuvaus": { "en": "Slate background, lichen green accent." },
  "tekija": "Your name",
  "versio": "1.0.0",
  "pohja": "tumma",
  "varit": { "tausta": "#14181b", "korostus": "#8fd19e", "korostusteksti": "#0c1a10" },
  "asettelu": { "navigaatio": "yla", "nosto": "kehys", "kortit": "vaaka", "otsikkofontti": "sans", "pyoristys": 10, "kirjastoruudut": true },
  "css": "ulkoasu.css"
}
```

| Field | Required | Value |
|---|---|---|
| `id` | yes | 2–32 characters: lower-case letters a–z, digits and `-`. A look with the same id replaces the old one. The built-in ids (`deplex`, `teatteri`, `meripihka`, `keskiyo`, `turkoosi`) are reserved. |
| `nimi` | yes | Name shown in the settings: text, or per language `{ "en": …, "fi": … }` (up to 40 characters). |
| `kuvaus` | | One line under the name (up to 160 characters), text or per language. |
| `tekija`, `versio` | | Author and version, shown to the administrator. |
| `pohja` | | `tumma` (dark, default) or `vaalea` (light). |
| `varit` | | Colours as `#rrggbb` (below). Colours you leave out come from the Deplex look. |
| `asettelu` | | Layout choices (below). |
| `css` | | Name of the CSS file in the folder. |

**Colours** (`varit`) and the CSS variables they set:

| Key | Variable | Used for |
|---|---|---|
| `tausta` | `--night-0` | page background |
| `pinta`, `pinta2`, `pinta3` | `--night-1` … `--night-3` | panels, cards, buttons (lightest last) |
| `viiva` | `--line` | borders and dividers |
| `teksti` | `--snow` | text |
| `teksti2` | `--frost` | secondary text |
| `himmea` | `--mist` | faint text |
| `korostus` | `--sun` | accent: main buttons, focus ring, progress, selections |
| `korostusteksti` | `--sun-ink` | text on the accent colour |
| `vaara` | `--lingon` | warnings and errors |

Keep text readable: at least 4.5:1 contrast between `teksti` and `tausta`, and between `korostusteksti` and `korostus`
(check with any contrast checker).

**Layout** (`asettelu`):

| Key | Values | Default |
|---|---|---|
| `navigaatio` | `yla` top bar, `sivu` sidebar on screens at least 1000 px wide (top bar on phones) | `yla` |
| `nosto` | featured title on the home page: `koko` full width, `kehys` in a rounded frame, `ei` none | `koko` |
| `kortit` | cards in home rows: `pysty` posters, `vaaka` wide 16:9 images (library pages keep posters) | `pysty` |
| `otsikkofontti` | `oletus` the serif title font, `sans` bold interface font | `oletus` |
| `pyoristys` | corner radius 0–24 px | 6 |
| `kirjastoruudut` | `true` shows the libraries as large tiles under the featured title | `false` |

### CSS

The CSS file can change anything the colours and layout choices don't cover. Start every rule with
`:root[data-ulkoasu='<your id>']` so it only applies while your look is chosen:

```css
:root[data-ulkoasu='tunturi'] [data-osa='rivi'] h2 {
	text-transform: uppercase;
	letter-spacing: 0.14em;
}
```

Stable hooks you can rely on between versions:

| Selector | What |
|---|---|
| `:root[data-ulkoasu]`, `[data-nav]`, `[data-nosto]`, `[data-kortit]`, `[data-otsikkofontti]` | the chosen look and layout (on `<html>`) |
| `[data-osa='ylapalkki']` | top bar (sidebar with `data-nav='sivu'`) |
| `[data-osa='navigaatio']` | main menu links |
| `[data-osa='nosto']` | featured title on the home page |
| `[data-osa='kirjastoruudut']` | library tiles |
| `[data-osa='rivi']` | a row on the home page (`h2` is its title) |
| `[data-osa='kortti']` | a card (`.art` is the image) |
| `[data-osa='palvelut']` | the Services section |
| `.btn`, `.btn.primary` | buttons |

Other class names can change between versions.

Images and fonts are referred to by file name only: `url(tausta.webp)` or `url('./fontti.woff2')`.

```css
@font-face {
	font-family: 'Oma fontti';
	src: url(fontti.woff2) format('woff2');
}
:root[data-ulkoasu='tunturi'] {
	--font-ui: 'Oma fontti', system-ui, sans-serif;
}
```

Check the font's licence allows you to share it with your look.

### What is not allowed

Deplex checks the look when it is added and refuses it if:

- there are other files than `manifest.json`, `.css`, `.png`, `.jpg`/`.jpeg`, `.webp` and `.woff2` (no SVG, no scripts), or
  file names with other characters than lower-case letters, digits, `.`, `-` and `_`;
- the CSS has `@import`, `@namespace`, a backslash, `javascript:`, `expression(`, `behavior:` or `-moz-binding`;
- the CSS refers with `url()` to anything other than the look's own files (no web addresses, no `data:`);
- a file's content does not match its type (for example a web page renamed `.png`);
- the look is too large: up to 30 files, 2 MB per image or font, 200 kB of CSS and 4 MB in all.

The browser also blocks a look from loading anything from other addresses (the page's content security policy),
so a look cannot send information anywhere.

## Adding a look

**From the interface** (main profile of an administrator account): Administration → Server settings → Looks →
*Choose folder* (or *Choose files* and pick every file of the look) → *Add look*. If something is wrong, the
message says which file and why.

**By hand:** copy the folder into the `deplex-data` volume as `ulkoasut/<id>/` (inside the container
`/data/ulkoasut/<id>/`, i.e. `<DEPLEX_DATA_DIR>/ulkoasut/<id>/`) and restart Deplex:

```sh
docker exec deplex mkdir -p /data/ulkoasut
docker cp tunturi deplex:/data/ulkoasut/
docker exec -u 0 deplex chown -R 10001:10001 /data/ulkoasut/tunturi
docker restart deplex
``` A look that fails the checks is skipped and the reason is in the log
(Administration → Status → Log).

**Removing** a look (Administration → Server settings → Looks → Remove) moves the profiles that used it back to the
Deplex look and clears the "same look for everyone" choice if it pointed to it.

## Testing your look

1. Add it and choose it under Settings → Profile and appearance → Look.
2. Look at the home page, a library, a title page, the player and the settings, on a wide screen and on a phone.
3. Change the CSS and add the folder again (same `id`): the old version is replaced. Reload the page.
