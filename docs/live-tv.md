# Live TV, recordings and Chromecast

Live TV is optional. Jellyfin does the tuning, guide matching and recording; Deplex configures Jellyfin from
environment variables on every start, decides who may watch, and shows the channels, the guide and the recordings
in the web UI and the TV app. Changes made by hand in Jellyfin's live TV settings are replaced on the next start,
so keep the configuration in the variables.

Adult profiles see live TV by default. Kids' profiles see it only when it is allowed in the profile's settings;
age ratings apply to programmes and recordings as well.

## Without a tuner device

A tuner device is not needed: live TV and recording work with a channel list (M3U) alone. In
**Administration → Server settings → Channel sources** add a row: a name, the type *Channel list (M3U)*, the list's address
(http(s) or a file in the live TV folder), how many streams may play at once and, optionally, the source's own
programme guide (XMLTV). A shared guide for all sources can be set below the rows. The setup wizard asks the same in
its *Live TV* step.

### Example channel (EbS)

The wizard offers one example channel, selected by default: **EbS**, the European Union's TV service run by the
European Commission (press conferences, European Parliament sessions and other EU events; audio in 27 languages,
Finnish and Swedish included). It is added as an **ordinary row in Channel sources**, set up exactly like your own
list, so you can see how a source is made and change it:

| Field | Value |
|---|---|
| Name | `EbS` |
| Type | Channel list (M3U) |
| Address | `http://deplex:8080/api/livetv/esimerkki.m3u`: one channel and the address of its stream |
| Streams | `2` |
| Guide | `http://deplex:8080/api/livetv/esimerkki.xml` |

Deplex serves these two files itself because the Commission publishes no ready-made M3U list or XMLTV guide; open
them from the row (*Open file*) to see what an M3U list and an XMLTV guide look like. The Commission's schedule lists
only the day's live programmes, so the gaps are filled hour by hour with *EbS – EU news and recorded events*. Watching,
the guide and recording work as for any other channel; it gets channel number 99.

- **Network:** the stream comes from the Commission's server (`streams.prd.commavservices.eu`) when someone watches
  or records; the core fetches the guide from the Commission's schedule at most every six hours. Nothing is fetched
  when the row is removed (the list file stays viewable; it fetches nothing). The browser receives the Commission's stream as it is, with all audio tracks.
- **Licence:** the Commission's Audiovisual Service licenses EU-owned content under
  [CC BY 4.0](https://audiovisual.ec.europa.eu/en/conditions-of-use); the credit
  “© European Union, <year>, licensed under CC BY 4.0” is shown in the guide and in *Channel sources*. Logos and
  names are not covered, so the channel has no logo. Content owned by third parties (for example music) is not
  covered either.
- **Change or remove** the row like any other and save. Updates never add it back; *Add example channel (EbS)*
  restores it. Installations from 0.6 and 0.7 show their example as such a row and keep it when saved.
- The media engine fetches the list and the guide from the core at `DEPLEX_INTERNAL_URL` (default
  `http://deplex:8080`); change it only if you renamed the `deplex` service.

## Files: the live TV folder

Channel lists and guide files live in one folder, mounted as `/livetv` in Jellyfin (read-only) and in the
`deplex-epg-fi` guide container. By default it is the Docker volume `deplex-livetv`. To use a host folder, set
`DEPLEX_LIVETV_PATH=/srv/livetv`; paths in the variables below are then `/livetv/<file>`.

## Tuners

`DEPLEX_LIVETV_TUNERS` *stack* lists the tuners, separated by `;`:

```
Name|type|source|streams[|guide]
```

| Field | |
|---|---|
| Name | Shown in the channel list's group header, 1–60 characters. |
| type | `m3u` (a playlist file or URL) or `hdhomerun` (address of an HDHomeRun-compatible device). |
| source | `/livetv/antenna.m3u`, `https://…/list.m3u` or `http://192.168.1.60`. |
| streams | How many channels may play at the same time (1–16), e.g. the number of physical tuners. |
| guide | Optional: this source's own XMLTV guide, `/livetv/<file>.xml` or an http(s) address. |

Example: `Antenna|hdhomerun|http://192.168.1.60|4;Web|m3u|/livetv/web.m3u|2`

A place is freed when the viewer changes channel or stops. If the player disappears in the middle (the television is
switched off, the connection breaks), Deplex closes the channel after three minutes without a viewer (0.42.3).

An M3U line can carry `tvg-id` (matches the guide), `tvg-chno` (channel number) and `tvg-logo`
(`/livetv/logos/<file>.png` or an https URL).

| Variable | |
|---|---|
| `DEPLEX_LIVETV_GUIDE` *stack* | XMLTV guide: `/livetv/guide.xml` or a URL. Channels are matched by `tvg-id`. |
| `DEPLEX_RECORDINGS_PATH` *stack* | Host folder for recordings. Recording is on whenever tuners are set; default storage is the `deplex-recordings` volume. Jellyfin writes to the folder as user 10002: on Linux run `sudo chown 10002:10002 <folder>` first. |
| `DEPLEX_LIVETV_PASSTHROUGH` | Advanced: comma-separated host names whose HLS streams the core passes to the browser as they are (all qualities, audio tracks and subtitles), instead of Jellyfin re-encoding them. Only https sources on these hosts. |
| `DEPLEX_LIVETV_FALLBACK` | Advanced: backup channels, `channel=backup, …` by channel number, e.g. `1=901, 2=902`. If channel 1 (say, a web stream) does not start, the viewer gets channel 901 (the same channel from the antenna) instead, still labelled as channel 1. Backup channels are hidden from the channel list and the guide. |

Recording: open a programme in the guide → **Record** or **Record series**. The **Recordings** tab lists recordings,
scheduled recordings and series rules. Adult profiles manage recordings; kids' profiles can only watch them. On Android
TV, press OK twice on an upcoming programme in the guide; recordings are under Live TV → **Recordings** (0.44.0).

## Finnish guide (`compose.livetv-fi.yaml`)

For Finnish channels, the `deplex-epg-fi` container fetches an 8-day guide from telkku.com with XMLTV's
`tv_grab_fi` once a day at 03.15 (`TZ`, default Europe/Helsinki) and writes `/livetv/opas.xml`.

1. Add the overlay `deploy/compose.livetv-fi.yaml` (Portainer: *Additional paths*). It also sets
   `DEPLEX_LIVETV_GUIDE=/livetv/opas.xml`.
2. On the first start the container copies its default channel list (19 channels) to `/livetv/tv_grab_fi.conf`.
   Edit that file to change the channels (`channel <id> <name>`), then restart `deplex-epg-fi`.
3. In your M3U, set each channel's `tvg-id` to the same id, e.g. `yle-tv-1.peruskanavat.telkku.com`.

A failed or partial fetch never replaces a working guide; the status is in `/livetv/opas.tila`. The container is
unhealthy when the guide is older than 50 hours. Check telkku.com's terms of use before enabling this; the grabber's
origin is in [deploy/livetv/opas/tv_grab_fi/SOURCE.md](../deploy/livetv/opas/tv_grab_fi/SOURCE.md).

## Users' own channels

Main profiles can add their own M3U lists in **Live TV → My channels** and choose which channels to show. These
channels get numbers 500–699 and are visible to the adult profiles of that account only.

- **Streaming servers are approved by an administrator.** The first time a list points to a new server, the channel
  stays off until an administrator approves the server in **Administration → Content → Channel sources**.
  Lists may only point to public addresses: IP literals, private networks and your own domain are refused
  (`DEPLEX_LIVETV_OMAT_ESTETYT` adds more blocked domains).
- **Private channels** are hidden behind a separate PIN and lock again after 30 minutes.
- **Sharing:** an owner can propose a channel for everyone; an administrator approves it, and it appears to all
  accounts' adult profiles with a number from 700–799.
- `DEPLEX_LIVETV_OMAT=0` turns the feature off.

### Guide for own channels (`compose.livetv.yaml`)

The `deplex-epg` container runs the [iptv-org/epg](https://github.com/iptv-org/epg) grabber. For each own channel
the user picks a guide source from iptv-org's catalogue (**My channels → Programme guide**); the core writes the
selection to the shared `deplex-livetv-epg` volume, and the container fetches within a minute and then three times a
day. Add the overlay `deploy/compose.livetv.yaml` (Portainer: *Additional paths*); it starts the container and
points the core at it (`DEPLEX_LIVETV_OMAT_OPAS=http://deplex-epg:3000`).

Administrators see the fetch status in **Administration → Content → Channel sources → Guides**.

### Recording own channels (0.21.0)

With the guide overlay, programmes on own and shared channels that have a guide can be recorded like antenna
channels: open a programme in the guide and choose **Record**, or **Record series** to record every new episode of a
programme on that channel (reruns are skipped when the guide describes the episode; up to ten upcoming recordings
per series at a time). Rules are listed under **Live TV → Recordings → Series being recorded**; removing a rule
cancels its upcoming recordings. Recordings appear under **Recordings** and can be identified as a film or a series.

- **How it works:** the core adds a tuner *Own channels (recording)* to the media engine. Its channel list holds the
  own and shared channels that have a guide (not private ones, not ones marked broken, and only from approved
  servers), numbered from 10000; they do not show twice in the channel list or the guide. The engine never gets a
  channel's own address: every stream goes through the core, with the same protection against home-network
  addresses as when watching, and only the engine container may open it. The best quality up to 1080p is recorded.
- **Who sees what:** recordings and timers of an own channel are visible to the adults of the owner's account; on a
  shared channel to the adults of every account; never to kids' profiles.
- `DEPLEX_LIVETV_OMAT_TALLENNUS` (overlay default `3`) is the number of recordings at the same time, `0` turns
  recording off and removes the tuner. `DEPLEX_LIVETV_OMAT_TALLENNUS_ESTETYT` (comma-separated host names) leaves
  channels from those streaming servers out. Recording needs own channels (`DEPLEX_LIVETV_OMAT=1`); without them
  it stays off.
- A new channel or guide becomes recordable once the engine has read the list again (within about ten minutes).
  Channels without a guide cannot be recorded: choose a guide for them first.

## Commercial breaks (`compose.adbreaks.yaml`)

The optional `deplex-adbreaks` container finds commercial breaks in finished recordings with
[comskip](https://github.com/erikkaashoek/Comskip) and writes `.edl` files. The web player then shows *Skip ad* at
each break; each profile chooses under **Settings → Playback** whether to show the button, skip automatically or do
nothing. A second setting does the same for intros and end credits, when a Jellyfin plugin (e.g. Intro Skipper)
marks them as media segments. The TV app does not skip yet.

- Add `deploy/compose.adbreaks.yaml` to the stack. It needs recordings, so `DEPLEX_LIVETV_TUNERS` must be set.
- Every 30 minutes the container goes through recordings that have not changed for 15 minutes. A two-hour HD
  recording takes about a quarter of an hour on a 35 W desktop CPU; the container runs at the lowest priority with
  two CPU cores (`DEPLEX_ADBREAKS_CPUS`).
- It has no network at all and reads recordings read-only. The results live in the `deplex-adbreaks` volume; the core
  reads them read-only.
- Detection relies mainly on the channel logo disappearing during breaks and keeps a break only when comskip's own
  analysis agrees or the break is long, so it rather misses a break than skips programme. The settings in
  `deploy/adbreaks/comskip.ini` were tuned on Finnish DVB-T2 channels; other countries may need adjusting.
- A file that fails is retried after seven days. Turning the overlay off keeps the results; players simply stop
  offering skips for new recordings.

### Commercial breaks during live TV

While watching a live channel, the viewer can open the *Commercial break* view: the picture is blurred and the sound
muted, and the view closes by itself when the channel logo returns (the browser compares the logo corner of the picture;
nothing is sent to the server). For channels where this was measured to be reliable, the view can start by itself
when the logo has been gone for a while:

`DEPLEX_LIVETV_AUTOKATKO` *advanced*: `channel=seconds, …`, e.g. `7=20` (channel 7, logo gone for 20 s). The delay
is 10–120 s. Keep the list short: a channel whose own programme trailers hide the logo would blur the programme.

## Subtitles for antenna channels (`compose.livetv-teksti.yaml`)

Jellyfin passes only one video and one audio track of a live broadcast to the player, so the DVB subtitles of
antenna channels never reach it. The optional `deplex-teksti` container reads the channel from a network tuner
(VBox, or any tuner with HTTP streams), burns the subtitles into the picture with ffmpeg and offers the result to
Jellyfin as an extra channel. The core switches to that channel when a viewer turns subtitles on, and back when they
turn them off; if the subtitled channel does not open, the channel plays without subtitles.

1. Add `deploy/compose.livetv-teksti.yaml` to the stack and set
   - `DEPLEX_TEKSTI_LAHDE`: the tuner's address, e.g. `http://192.168.1.50:55555`;
   - `DEPLEX_TEKSTI_KANAVAT`: tuner channel names to subtitle, spelled as in the tuner's stream URLs,
     e.g. `MTV3 HD,Nelonen HD`.
2. Add one hidden channel per subtitled channel to the tuner's M3U list (numbers of your choice, e.g. 913), pointing at
   `http://deplex-teksti:8099/k/<channel name>` (URL-encoded name).
3. Map them in `DEPLEX_LIVETV_TEKSTITYS`: `3=913, 4=914` (channel number = subtitled channel number). The extra
   channels are hidden from the channel list and the guide.

Each viewer with subtitles runs one ffmpeg (at most `DEPLEX_TEKSTI_ENINTAAN`, default 3). On the CPU this needs about
one core per viewer; with an NVIDIA GPU set `DEPLEX_TEKSTI_TILA=gpu` and give the GPU to `deplex-teksti` as in
`compose.nvidia.yaml` (measured: about 4 % of the GPU and 7 % of one CPU core per viewer). The container has no
secrets, no state and no disk; it can reach only Jellyfin (its own internal network) and the tuner.

**Audio fix.** Some tuners label a channel's HE-AAC (LATM) audio as MPEG audio after the broadcaster changes format;
Jellyfin then cannot decode the sound and the channel starts slowly or silently. List such channels in
`DEPLEX_TEKSTI_AANIKORJAUS` (`TV5 HD=aac_latm, …`) and point their M3U entries at
`http://deplex-teksti:8099/a/<channel name>`: the picture and sound are copied as they are, only labelled correctly.
A new channel scan on the tuner usually fixes the label at the source; the M3U entries can then point back at the tuner.

## Chromecast from the server

Deplex can drive Chromecast receivers (TVs with Chromecast built-in, Chromecast with Google TV) directly with the
Cast protocol: the web UI shows a **To TV** button, and the server tells the TV what to play. No Google code is loaded
in the browser. The Docker host must be on the same network as the TV (TCP port 8009).

`DEPLEX_CAST_DEVICES` *stack*, devices separated by `;`:

```
id|Name|address[:port]|who
```

`who` is `yllapitaja` (administrator accounts, the default), `kaikki` (every account) or `ryhma:<group>`
(accounts in an OIDC group); combine with commas, e.g. `yllapitaja,ryhma:family`. Rights belong to the account,
so all its profiles get them; kids' age limits still apply to what can be sent.

Example: `living|Living room TV|192.168.1.50|yllapitaja`

`DEPLEX_TV_CAST_ACCESS` *stack* (same values, default `yllapitaja`) controls which accounts may send to paired
Android TV apps that belong to other accounts **without asking**. Every other signed-in account on the same network can
also send: the TV then asks *Allow once / Always allow / Decline* (30 s). *Always allow* is remembered per TV and
account and can be withdrawn under **Settings → Devices**.

### From the browser

Without any configuration, the **To TV** menu also offers *Another device on this network*: the browser's own
Remote Playback (Chrome on Android → Google Cast, Safari → AirPlay).

## Troubleshooting

| Symptom | Check |
|---|---|
| No channels | `docker logs deplex` for tuner errors; is the M3U path inside `/livetv`? |
| A channel does not open | Free tuners (`streams`); does the source play from the server's network? |
| No programme information | Does the M3U `tvg-id` match the guide's `channel id`? `grep -c '<programme' guide.xml` |
| Own channel stays off | Approve its server in **Channel sources**. |
| Recording cannot be scheduled, or no recording appears | Jellyfin (user 10002) must be able to write to the recordings folder. A Docker volume made before 0.44.0 is corrected by the update; for a host folder: `sudo chown 10002:10002 <folder>`. |
| "The TV does not respond" | Is the TV on and in the same network as the Docker host? Port 8009 open? |
