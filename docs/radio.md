# Radiopaja: live radio, podcasts and songs from the radio

Radiopaja is an optional part of Deplex (`deploy/compose.radio.yaml`, image `deplex-radio`). It adds a **Radiopaja**
page to the menu with three parts, and you choose each of them separately:

- **Live radio**: your internet radio channels with a guide: what is playing now and what played recently (7 days).
  At most 4 listeners at the same time.
- **Podcasts**: RSS subscriptions. Radiopaja keeps the 10 newest episodes of each and checks for new ones every
  3 hours. Each profile's listening position is remembered. Podcasts start with one example feed (see below).
- **Song recorder** (off unless you choose it): a profile wishes a song; when it plays on one of your channels,
  Radiopaja records it into the music library *Radiopaja*. A wish that does not play within two weeks ends.

Adults' profiles see Radiopaja; kids' profiles do not. Adults can add channels and podcasts: from a server that is
already approved the addition goes through at once, a new server waits for the administrator's approval
(**Administration → Tasks → Radiopaja channels and podcasts**). Song wishes are listed in the same place, and the
administrator can decline a wish with a reason.

## Recording radio broadcasts: your responsibility

Recording a song from a radio broadcast may be restricted where you live. Before you turn recording on, **check the
laws and regulations that apply to you** (copyright, copying for private use, the broadcasters' terms of use).
You are responsible for how you use your own server. With recording off, live radio and podcasts work as before.

The song recorder is a switch: `DEPLEX_RADIO_RECORDING=0` (the default) keeps it off: the wish form is not shown, wish
calls answer 403 and Radiopaja does not record anything. Songs already in the library stay. Live radio and podcasts
never record anything.

Deplex's Radiopaja has no internet download: a song is only ever recorded from your own radio channels.

## Turning it on

With the installer (macOS and Linux; Windows: `-Radio on`, `-RadioRecording on|off`):

```sh
sh install.sh --radio on                         # shows the reminder above, then asks about each part
sh install.sh --radio on --radio-recording off --radio-live on --radio-podcasts on   # without questions
sh install.sh --radio-recording on               # later: turn one part on or off
sh install.sh --radio off                        # remove the Radiopaja containers (data volumes stay)
```

When you turn Radiopaja on, the installer first shows the reminder about recording broadcasts and then asks about the
three parts one by one: **song recorder** (default no), **live radio** (default yes) and **podcasts** (default yes).
Windows: `-Radio on`, `-RadioRecording`, `-RadioLive`, `-RadioPodcasts on|off`. If you choose none, Radiopaja stays
off. The installer generates `DEPLEX_RADIO_KEY`, adds `compose.radio.yaml` to `COMPOSE_FILE` and restarts the stack.

By hand (Compose or Portainer): add `deploy/compose.radio.yaml` to the stack and set the variables below.

| Variable | |
|---|---|
| `DEPLEX_RADIO_KEY` | Shared key between the core and Radiopaja, at least 16 characters (e.g. `openssl rand -hex 24`). |
| `DEPLEX_RADIO_RECORDING` | Song recorder: `1` = record wished songs, `0` = off (default). |
| `DEPLEX_RADIO_LIVE` | Live radio (listening and the guide): `1` = on (default), `0` = off. Channels stay for the song recorder. |
| `DEPLEX_RADIO_PODCASTS` | Podcasts: `1` = on (default), `0` = off (feeds are not fetched). |
| `DEPLEX_RADIO_EXAMPLE_PODCASTS` | Example podcasts, comma-separated feed addresses, each added once. Default: the European Parliament's research service (EPRS) policy podcasts. Empty (`DEPLEX_RADIO_EXAMPLE_PODCASTS=`) adds none. |
| `DEPLEX_RADIO_SHAZAM` | `1` = recognise songs with Shazam on channels that do not send the song title themselves. Default `0`: only the channel's own *now playing* information is used. |
| `DEPLEX_RADIO_PATH` | Host folder for the recorded songs (default: Docker volume `deplex-radio-library`). Must be writable by user 10006. |
| `DEPLEX_RADIO_LIBRARY` | Name of the music library (default *Radiopaja*). |

### File permissions

The media engine reads the song library as another user (10002) and mounts it read-only, so every song must be
readable by others (files `644`, folders `755`). Radiopaja sets this itself when it saves a song, and at every start
it fixes its own files and folders that others cannot read (the log says how many). It cannot change files owned by
someone else: if you copy songs into `DEPLEX_RADIO_PATH` yourself, make them readable, for example
`chmod -R a+rX /path/to/folder`. Songs the engine could not read appear without a length and do not play;
*Administration → Status → Media engine* shows how many there are in each music library.

### The example podcast

Podcasts start with one example: the European Parliament's research service (EPRS) policy podcasts, short
English briefings on EU policy (`https://www.europarl.europa.eu/rss/podcast/eprs-policy-podcast/or.xml`). The
episodes are © European Union and their reuse is allowed with the source named
([European Parliament legal notice](https://www.europarl.europa.eu/legal-notice/en/)). The feed is an archive:
its newest episode is from December 2024.

- **Remove it:** Radiopaja → *Podcasts* → the podcast → *Remove* (administrators). It is not added again.
- **None at all:** set `DEPLEX_RADIO_EXAMPLE_PODCASTS=` (empty) in `.env` before you turn podcasts on.
- **Your own examples:** put other feed addresses there, comma-separated. A new address is added once; one you
  removed stays removed.

Radiopaja comes with no radio channels: add the stations you listen to under *Live radio*.

On its first start the core creates the music library *Radiopaja* in Jellyfin (folder `/radiopaja`). It is not
restricted, so adults see it under Music too; kids' profiles see it only if you add it to their library list.

## How it is isolated

- Only the core talks to Radiopaja, over the internal network `deplex-radio`, and every call carries the key.
  Browsers never see Radiopaja's address or key: audio goes through the core.
- Radiopaja runs as an unprivileged user with a read-only root file system. Channel and podcast addresses that point
  to a private, local or VPN network are refused.
- Radiopaja needs the internet for the streams and podcast feeds (Docker's default network).

## Checking that it works

1. `docker ps` shows `deplex-radio` as *healthy*; `docker logs deplex` shows that the Radiopaja library was created.
2. In Deplex: menu → **Radiopaja** → *Live radio* → add a channel (its stream address). It plays, and *Now playing*
   fills in when the channel sends its titles.
3. With the song recorder on: *Songs* → wish a song that plays often; it appears in the library once it has played.

Radiopaja starts with no channels: add the stations you want to listen to yourself.
