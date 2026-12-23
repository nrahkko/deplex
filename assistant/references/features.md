# What Deplex can do, and where

Use this to answer "can Deplex …?" and "what am I not using yet?". For the second, compare with `my-deplex.md` or
`get_status`, and suggest **at most three** things that fit what the user has told you.

| Feature | Where |
|---|---|
| Family profiles with age limits; PIN for the main profile | Profile picker; Settings → Family |
| Invite family members, accounts, password reset links | Settings → Family → Invites and accounts |
| Two-factor sign-in, passkeys, PIN | Settings → Sign-in and security |
| Add, share and hide libraries; private libraries behind a PIN; home videos | Administration → Libraries |
| Continue watching, My list, recommendations made on the server | Home page |
| Home rows, theme and look per profile | Settings → Profile and appearance |
| Audio language, subtitles and their style; chosen audio track is remembered | Settings → Playback, and in the player |
| Chapters, previous and next episode, subtitle timing | The player |
| Subtitle search | The player; needs Administration → Server settings → Subtitle search |
| Offline viewing on a phone, tablet or computer | *Download* on a title page (`docs/offline.md`) |
| Requests for new films and series | Search; needs Seerr in Administration → Server settings → Download services |
| Live TV, guide, recordings, series rules | Live TV; needs a channel source |
| Users' own channel lists | Live TV → My channels |
| Radio, podcasts, song recorder | Radiopaja (optional part) |
| Photos from Immich, games from RomM | Own section and home rows; needs the service connected |
| Link cards to other services | Administration → Server settings → Link cards |
| AI search by meaning; background on titles and tips | Search and title pages (optional, `docs/ai.md`) |
| Looks for the whole server, own looks | Administration → Server settings → Looks (`docs/skins.md`) |
| Apps: Android TV, Android phone, Linux, Mac, Windows, Sailfish, Samsung TV | The release page; `docs/tv-app.md`, `docs/mobile-app.md`, `docs/desktop-app.md` |
| Chromecast and AirPlay | The player; server-side casting needs `DEPLEX_CAST_DEVICES` |
| What is playing now, and how | Administration → Live |
| Statistics, tasks, log, backup, update check | Administration → Status |
| Read-only connection for an AI tool | Administration → Server settings → AI assistant (`docs/assistant.md`) |

**What Deplex does not do:** it does not update itself, send usage data anywhere, download media, or write to the media
folders. There is no iPhone app; on an iPhone, add the site to the Home Screen.
