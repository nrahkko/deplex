# Libraries

A library gathers one or more media folders: *Films*, *Series*, *Music*, or anything you want kept apart, such as
home videos. Each profile sees the libraries it has been given. Since Deplex 0.9.0 you manage them in
**Administration → Libraries**; the setup wizard still creates the first ones.

Nothing here ever touches your files. The media folders are mounted read-only, so removing a library or a folder only
removes it from Deplex and Jellyfin.

## Adding a library

1. **Administration → Libraries → Add library.**
2. **Name** and **type**:
   - *Films*, *Series* and *Music* fetch titles, posters and descriptions from the internet (TMDb, MusicBrainz).
   - *Home videos* is a film library that looks nothing up on the internet: titles come from the file names and
     pictures from the videos themselves. Good for your own recordings. Home videos have no age rating, so child
     profiles do not see them.
3. **Folders:** *Add a folder* opens a folder browser. Pick one or more folders; a folder can belong to one library
   only. The type cannot be changed later.
4. **Who sees this library** (below), then **Create library**. Scanning starts right away.

You can rename a library, add or remove folders, and remove the library later from the same view.

Libraries set with the stack variable `DEPLEX_LIBRARIES` are shown locked: the variable would bring them back at the
next start, so change them there.

## More disks or folders

Deplex has room for three more media folders besides `DEPLEX_MEDIA_PATH`, for example a second drive. They appear in
the folder browser as *Extra disk 2 … 4* (`/media2`, `/media3`, `/media4` inside the engine), read-only like the first.

- **Installer:** run it again with the folder, e.g. `sh install.sh --media-extra /mnt/disk2` (PowerShell
  `-MediaExtra D:\Videos`). Several: `--media-extra /mnt/disk2,/mnt/disk3`. It writes the first free
  `DEPLEX_MEDIA_PATH_2…4` in `.env` and restarts Deplex.
- **Portainer or Docker Compose:** set `DEPLEX_MEDIA_PATH_2` (and `_3`, `_4`) in the stack variables and redeploy.

An unused place is an empty volume, so nothing changes until you set one.

## Who sees what

Open a library and use **Who sees this library**:

- **Profiles with “All shared libraries”** — a profile whose *Visible libraries* is *All shared libraries* sees every
  library that is ticked here, also ones you share later. Profiles with their own selection are not affected.
- **Each profile, grouped by account** — tick or untick. A profile that had *All shared libraries* then gets its own
  list (everything it saw, plus or minus this library).
- **A new library is visible only to administrators until you share it.** So adding *Adult films* does not show it to
  the family by surprise.
- The administrator's main profile always sees every library (except private ones, below).
- Another account's main profile is a ceiling: that account's other profiles never see more than it does.
- Child profiles see only what is ticked for them, as before.

The same choice is in **Settings → Profiles** when you edit a profile (*Visible libraries*).

## Private libraries

A library can be **private**. It is then hidden from every profile — the administrator's too — until the account's
**private PIN** is entered on that device:

- Search, *Continue watching*, recommendations and the next-episode row never show it, because the profile's normal
  view does not contain it at all.
- Opening it: profile menu → **Private libraries** → PIN. The whole app then shows only the private libraries, with a
  *Private view · Lock* badge at the top. The view locks after 30 minutes without use, when you press *Lock*, switch
  profile or sign out.
- Watching history and *Continue watching* in the private view are kept separate from the normal view.
- It is not shown on TVs (the TV app, Chromecast), in statistics, or in bug reports.
- **Who may open it:** tick the profiles in *Who may open it with the private PIN*. Child profiles cannot be given a
  private library. When you mark a library private, your own main profile is ticked.
- **The private PIN** belongs to the account and is set by its main profile: in the library form (*Set private PIN*)
  or the first time from the profile menu. It is the same PIN that opens private channels in live TV, and one unlock
  opens both. Forgot it: *Forgot the PIN?* asks you to sign in again, then you can choose a new one.

Making a private library normal again turns the private permissions into ordinary visibility for the same profiles.

What a private library does not do: it does not encrypt the files, and anyone with access to the server (or to
Jellyfin's own administration) can see them. It keeps the content out of the family's everyday view.

## Under the hood

- Libraries are Jellyfin libraries. Deplex keeps the ones it created in its database, so they come back if Jellyfin's
  settings are lost.
- Each profile is a hidden Jellyfin user whose allowed libraries Deplex sets. A profile with private libraries has a
  second hidden user for the private view.
- See [configuration.md](configuration.md) for `DEPLEX_MEDIA_PATH_2…4` and `DEPLEX_LIBRARIES`.
