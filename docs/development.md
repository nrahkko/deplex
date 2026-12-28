# Development

Deplex started as one family's media server and was opened up later, so most code comments, commit history and the
integration test suite are in Finnish. New contributions are welcome in English.

## Repository layout

| Path | Contents |
|---|---|
| `crates/core-api/` | The core (`deplex` binary): Rust, axum, sqlx, PostgreSQL. Database migrations in `migrations/`, query cache in `.sqlx/`. |
| `web/` | Web UI: SvelteKit (static build, Svelte 5). Texts in `src/lib/i18n.ts` and `src/lib/i18n/*.ts`. |
| `tv/` | Android TV app: Kotlin, Compose for TV, Media3. See [tv-app.md](tv-app.md). |
| `deploy/` | `compose.yaml`, the Traefik overlay, `.env.example`, the Portainer template, live TV containers (`livetv/epg`, `livetv/opas`). |
| `Dockerfile` | The core image: web build → Rust build → distroless runtime (uid 10001, read-only root). |
| `tools/testi/` | Integration tests in Python against stand-in servers (OIDC, Jellyfin, Seerr, OpenSubtitles, Matrix, Cast, IPTV, guide). |
| `tools/docs/` | Demo catalogue and the script that takes the screenshots in `docs/images/`. |
| `tools/epg/hakemisto.py` | Builds `crates/core-api/assets/epg_hakemisto.tsv`, the iptv-org guide catalogue used for own channels. |
| `tools/paketti/rakenna_kuva.py` | Builds a core image without Docker (docker-archive tarball). |
| `.github/workflows/ci.yml` | Tests, the TV app build and the images. |

## Building

```sh
# Core (Rust stable). SQLX_OFFLINE uses the query cache, so no database is needed to compile.
SQLX_OFFLINE=true cargo build -p core-api --bin deplex
SQLX_OFFLINE=true cargo test --locked -p core-api

# Web UI (Node 22)
cd web && npm ci && npm run check && npm run build

# Images (what CI does)
docker build -t deplex .
docker build -t deplex-epg deploy/livetv/epg
docker build -t deplex-epg-fi deploy/livetv/opas

# Android TV app
cd tv && ./gradlew assembleRelease
```

On ARM hosts, build the images yourself and set `DEPLEX_IMAGE_BASE` and `DEPLEX_VERSION` to the local names.

## Database changes

- Add a new file `crates/core-api/migrations/NNNN_name.sql`. The core runs migrations on start.
- **Never edit a migration that has been released.** sqlx stores a checksum (SHA-384 of the file) for every applied
  migration and refuses to start when a file changes, comments included.
- After changing queries, refresh the offline cache against a database with all migrations applied:
  `DATABASE_URL=postgres://… cargo sqlx prepare` in `crates/core-api` (sqlx-cli 0.8), and commit `.sqlx/`.

## Types shared with the web app

Request bodies the core reads (`Json<T>`) carry
`#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]`, and their TypeScript types are
committed in `web/src/lib/gen/` (do not edit them by hand). The release build does not include ts-rs.

- After changing such a struct: `sh tools/kehitys/tyypit.sh`, then commit `web/src/lib/gen/`.
- CI runs `sh tools/kehitys/tyypit.sh --check` and fails when the committed types differ from the core, and
  `npm run check` then shows every place in the web app that no longer matches.
- New request body: add the same `cfg_attr` line. If its name is used in another module too, add
  `rename = "ModuleName"` so the generated names stay unique.

## Running locally

`tools/docs/demo_jellyfin.py` and `tools/docs/demo_core.sh` start the core with local accounts against a stand-in
Jellyfin with an invented catalogue, at `http://localhost:8080`. You need a local PostgreSQL (see the variables at the
top of `demo_core.sh`) and the built core and web UI. The setup token is printed in the core's log.

`python3 tools/docs/screenshots.py` takes the README screenshots from such a fresh instance.

## Tests

- **Unit tests:** `cargo test` (core) and `npm run check` (types in the web UI). CI runs both.
- **Integration tests:** `sh tools/testi/aja_testit.sh` runs the API and browser tests (Playwright) against the
  stand-in servers, each group on a fresh database. It expects a local PostgreSQL with a `media` role (password
  `kehitys`), Chromium for Playwright and the binaries built first (`cargo build -p core-api -p deplex-teksti -p deplex-matka`;
  the web UI with `npm run build` in `web/`). The stand-ins reproduce behaviour measured from real Jellyfin, Chromecast
  and provider responses, but they do not replace a first real playback test.
- **With the real Jellyfin:** `tools/testi/oikea_jellyfin_testi.py` runs against a fresh installation made with
  `install.sh` (`tools/testi/asennus_ci.sh` in CI). It goes through the setup, plays a film with four audio tracks and
  several subtitles, and listens to and looks at what the stream contains. With `--televisio app-debug.apk` it runs
  the Android TV app in an emulator instead (`tools/testi/android_tv_e2e.py`): pairing, library, tracks, a slow
  connection and search, all with the remote's buttons. CI runs both before every release.

## Translations

The web UI has seven languages; Finnish (`fi`) is the base dictionary, the others are complete dictionaries of the
same shape. North Sámi (`se`) is kept in two files: `i18n/se.ts` holds the strings a native speaker has reviewed and
`i18n/se-luonnos.ts` holds draft translations (reviewed glossary, unreviewed sentences). Reviewed strings win, drafts
fill the rest, and a string in neither file falls back to Finnish. Move a string to `se.ts` when it has been reviewed.
Where North Sámi has no established word, the drafts use the English term. `tools/kaannos/vertaa.ts` prints a review
table of the reviewed strings. The TV and phone apps' texts are in `ui/Teksti.kt` / `ui/Tekstit.kt` and
`ui/TekstitKielet.kt` under `tv/` and `mobile/`, the desktop app's own pages in `desktop/ui/*.js`, and the Sailfish
app's in `sailfish/qml/js/tekstit.js`; all of them include North Sámi.

## Releases

Pushing a tag `vX.Y.Z` builds and signs the images (`X.Y.Z`, `X.Y`, `X`, `latest`); pre-release tags such as
`v0.3.0-beta.1` get only their own tag. Update [CHANGELOG.md](../CHANGELOG.md) in the same change.
