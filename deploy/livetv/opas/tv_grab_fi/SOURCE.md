# tv_grab_fi — Finnish programme guide grabber from the XMLTV project (GPL-2.0-or-later)

Taken on 19 October 2026 from the XMLTV main branch (`github.com/XMLTV/xmltv`, `grab/fi/`), because the
telkku.com source in Debian 13's `xmltv-util 1.4.0-1` uses an old API
(`https://www.telkku.com/api/channel-groups/` returns 404). The main-branch version uses telkku.com's current
API `il-telkku-api.prod.il.fi`.

Only the telkku.com source (`fi/source/telkku.pm`) is included. The other sources (iltapulu, telsu, yle) were
left out, because tv_grab_fi uses every source in the `fi/source/` folder.

The XMLTV Perl libraries (XMLTV, XMLTV::Get_nice and others) come from the Debian package.

| File | sha256 |
|---|---|
| `tv_grab_fi.pl` | `470ca58f93127724…` |
| `fi/common.pm` | `88ffe9a631736797…` |
| `fi/day.pm` | `02428a83d8a3a001…` |
| `fi/programme.pm` | `637f2173e379e7ae…` |
| `fi/programmeStartOnly.pm` | `f96f52f073fef821…` |
| `fi/source/telkku.pm` | `a0e867583101d92b…` |

The guide data belongs to its publisher. Check telkku.com's terms of use before enabling the `livetv-fi` profile,
and keep the fetch to the default once a day.
