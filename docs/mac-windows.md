# Deplex on a Mac or a Windows PC

Deplex is a Docker stack, so it runs wherever Docker runs. A Linux server, NAS or mini PC that stays on is the
best home for it. A Mac or a Windows PC works well for trying Deplex out, and for a household whose computer is on
whenever someone wants to watch.

Watching needs no install at all: Deplex works in the browser on any Mac or PC, and you can install it as an app
(below).

## Run the server

The published images are multi-platform (`linux/amd64` and `linux/arm64`), so Docker picks the right one for an
Intel or AMD PC, an Apple Silicon Mac and a Raspberry Pi alike.

| | Mac | Windows |
|---|---|---|
| Docker | [OrbStack](https://orbstack.dev) or Docker Desktop | Docker Desktop with the WSL 2 backend |
| Media folder | Any folder, e.g. `/Users/you/Movies/media` | Best inside WSL (`\\wsl$\…`) or a fast local drive; network drives are slow through Docker |
| Hardware transcoding | Not available: Docker runs Linux in a virtual machine and cannot reach the Mac's GPU. Jellyfin transcodes on the CPU. | NVIDIA through WSL 2 can work (`COMPOSE_PROFILES=nvidia`, see [install.md](install.md)); Intel and AMD GPUs are not passed through. |
| Sleep | The server stops while the Mac sleeps. Keep it awake (System Settings → Energy) if others watch. | Same: set the PC never to sleep while plugged in. |

Then install with one command ([install.md](install.md), *Quick install*): `install.sh` in the Mac's Terminal,
`install.ps1` in Windows PowerShell. Or follow *Option B: Docker Compose*. Everything else, the setup wizard
included, is the same as on Linux.

**Other devices at home** (TVs, phones) reach Deplex at `http://<computer's IP>:8080`. Allow Docker through the
firewall when the system asks. Do not forward the port in your router; use HTTPS through a reverse proxy instead
(see [install.md](install.md)).

## Install Deplex as an app

Deplex can open in its own window, without the browser's address bar: from the Dock on a Mac, the Start menu on
Windows or the app menu on Linux.

- **Chrome, Chromium or Edge** (Mac, Windows and Linux): the install icon at the right end of the address bar, or
  *Install Deplex* in the browser menu. Deplex also offers a button under **Settings → This device**, and the *Download a Deplex app* section there suggests the right desktop file for your computer.
- **Safari** (Mac): **File → Add to Dock**.

Firefox does not install web apps on the desktop; use it as a normal tab.

There is no separate Mac, Windows or Linux app: the browser plays everything Deplex serves, and Jellyfin converts what a
browser cannot play.
