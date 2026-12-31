# Horizon

[Français](README.md)

A self-hosted dashboard to organise your apps and shortcuts and share them with other users. Powerful, yet simple:
one image, one volume, one port, and everything is configured from the interface.

> Horizon is at a very early stage (version 0.1, see the [changelog](CHANGELOG.en.md)). Docker container discovery is coming in a future release.

## Installation

### Docker Compose

```yaml
services:
  horizon:
    image: ghcr.io/corrosive35/horizon:latest
    container_name: horizon
    restart: unless-stopped
    ports:
      - "7480:7480"
    volumes:
      - horizon-data:/data

volumes:
  horizon-data:
```

```bash
docker compose up -d
```

Then open `http://<server-address>:7480` and create the administrator account. That's it.

### Docker

```bash
docker run -d --name horizon -p 7480:7480 -v horizon-data:/data --restart unless-stopped ghcr.io/corrosive35/horizon:latest
```

### Unraid

Install the `unraid/horizon.xml` template (Community Applications), then open the WebUI.

## Usage

- **Add an app**: "Edit" button, then "+". Pick the app from the catalog (more than one hundred and seventy: Jellyfin,
  Unraid, Grafana, mailcow, Dockhand, FreshRSS, slskd…) or a well-known website (YouTube, Gmail, Netflix… more than one
  hundred and twenty): name, icon and address are already filled in. Search and the category list narrow it down. For
  any other site, paste its address: Horizon fetches its name and icon.
- **Suggest my containers**: once the Unraid tile is connected, "+" suggests your containers that have a web interface
  and no tile yet, with their address. Horizon reads them through the Unraid API, without access to the Docker socket.
- **RSS feeds**: the "RSS" tile shows the latest articles from your sites, up to eight feeds per tile. Its name opens
  the address of your choice, or the site of the first feed.
- **Organise**: sections and boards (tabs). In "Edit" mode, drag a tile onto the cell of your choice, next to or
  below another one: the tiles in its way shift to make room. On a touch screen, drag its handle; with the keyboard,
  use the arrow keys on the handle.
- **Tile size**: pull a tile's corner to make it wider or taller (up to 6 columns and 6 rows); its neighbours shift
  without changing size. By default, the height follows the content; double-clicking the corner returns to it. Shrunk
  below 1 × 1, a tile shows only its icon (its name appears on hover): one cell holds four of them.
- **Columns**: in "Edit" mode, "Columns − +" sets the board's number of columns, the same on all your screens. On a
  large screen, tiles widen up to a limit, then the board is centred; on a laptop, they shrink a little to keep the
  layout; on a tablet or phone, they follow reading order.
- **Status**: a green, red or orange dot shows whether the app responds (on by default for catalog apps and local
  network addresses).
- **App data**: for a catalog app, tick "Show information on the tile" and paste its API key (nothing to enter for Scrutiny, nor for Glances, Traefik or Transmission without a password); the tile then shows
  its useful figures (download queue, blocked queries, now playing…). Horizon queries the app from the server,
  read-only; the dialog tells you where to find the key and how to restrict it to the bare minimum. Each figure has
  its own pace: transfer speeds, now playing and CPU load every 10 seconds, queues and alerts every minute,
  libraries, storage and calendars every 5 minutes, RSS feeds every 15 minutes.
- **Lists**: Plex, Jellyfin, Emby and Tautulli can show who is watching what (title, person, progress, poster); this
  list has to be ticked, because everyone who sees the tile sees it too. Sonarr, Radarr and Lidarr: releases of the
  next 14 days. qBittorrent and Transmission: downloads and progress. A tile with automatic height shows five lines;
  enlarged, it shows them all.
- **Monitoring**: What's Up Docker (images to update, failed checks), Beszel (servers online, busiest CPU, memory
  and disk, triggered alerts), Gotify (pending messages, including high-priority ones), ntfy (latest notification),
  Healthchecks and Gatus (failing checks), Netdata and Prometheus (alerts, targets up), PeaNUT (UPS), Backrest and
  Kopia (backups), Jenkins (failing jobs); Dozzle with its status.
- **Containers**: Dockhand, Arcane and Komodo (running, updates, servers), Cup (updates), Gluetun (VPN status and
  country).
- **Network**: Technitium DNS (queries, blocked share), NetBird (connected machines).
- **Home**: evcc (solar, grid, charging), Homebridge, Grocy (products due or missing), Tandoor (today's meals), Homebox;
  3D printers with OctoPrint, Mainsail and Fluidd (state and progress).
- **Reading and leisure**: FreshRSS and Miniflux (unread articles), Karakeep, Komga, Kavita, RomM, slskd (Soulseek
  connection and transfers), Vikunja (tasks with a due date), n8n, changedetection.io, Ollama, Jellystat, PhotoPrism,
  Calibre-Web, Kapowarr, Wizarr, linkding, BookStack, Trilium.
- **Mail**: Mail-in-a-Box (status checks in error and warning), Mailpit (caught and unread messages); Roundcube,
  SnappyMail, SOGo, Stalwart and Mailu with their status. As websites: Fastmail, Tuta, Yahoo Mail, Zoho Mail
  and OVHcloud, besides Gmail, Outlook, Proton Mail and iCloud.
- **GitHub**: with a personal access token, the GitHub tile shows your unread notifications, pull requests to review
  and the ones you opened, issues assigned to you, and for a followed repository, the result of the latest Actions
  run and its stars. Forgejo and Gitea also show the latest Actions run of a repository.
- **Actions**: off by default, they are enabled tile by tile and reserved to administrators. Pi-hole: a switch on
  the tile pauses blocking for 5 min, 30 min, 1 h or until resumed. Unraid: "See all" opens the panel of containers,
  VMs and disks, with start, stop and restart (stopping asks for confirmation); a container with a new image is
  flagged, and "Update" installs it (an action enabled separately); the star pins as many containers, VMs or disks as you
  like on the tile, with how long each container has been running and each disk's temperature. The
  Unraid tile can also show unread notifications, the parity check status and the UPS; in the panel, "Logs" shows the
  last lines of a container. TrueNAS: the same panel for apps and VMs. For both systems, a second key reserved to actions leaves the
  reading key read-only. qBittorrent and Transmission: a turtle mode switch; SABnzbd, Deluge and NZBGet: a pause
  switch. Sonarr, Radarr, Lidarr and Bazarr (missing search), Jellyfin, Plex, Emby and Navidrome (library scan),
  Speedtest Tracker (speed test): a button on the tile starts the command, at most once every 5 minutes.
  Every action is recorded in a log, shown in the tile dialog.
- **Find**: press `/` (or Ctrl+K) to search all tiles. When none matches, Horizon can offer to search the web: choose
  the engine in My account.
- **On your phone**: open Horizon over HTTPS, then "Install app" (Android, computer) or "Add to Home Screen" (iPhone)
  in the browser menu.
- **Customise**: account menu › Appearance (name and logo, background, color, tile size, clock, server resources). The
  name and logo replace Horizon's at the top of the page, in the tab and on the sign-in page. The background can be your
  own picture: it is scaled down before upload, only seen by people who can open the dashboard, and an adjustable veil
  keeps the text readable. The weather
  is chosen in My account, or in edit mode from the bar under the clock: each user has their own, guests have
  none. Click it for the coming days, rain, sunrise and sunset, air quality and pollen. It comes from [Open-Meteo](https://open-meteo.com), queried by the server with the coordinates of the
  chosen place.
- **Share**: account menu › Users. Create an account and Horizon generates an invitation link (valid 7 days,
  single use) to send to the person: they choose their own password. Groups ("Family", "Media"…) let you restrict
  a board, a section or a tile to some people; each account also has its personal group, to share with a single
  person. The "Administrators" group always holds the administrator accounts: a tile you add is reserved to it
  until you pick another visibility. Access without an account (off by default) only shows what you mark
  "Public".
- **Each user's space**: in "Edit" mode, a user adds their own sections and links, visible to them alone. They can also
  move and resize the tiles shared with them: that layout only applies to them, yours does not change. They can
  neither edit nor delete what is shared.
- **My account**: display name, password, light or dark theme, language (French, English, German, Spanish, Italian,
  Dutch, Portuguese), temperatures in °C or °F, board shown at start. Catalog descriptions and the help to find keys only
  exist in French and English.
- **Secure sign-in**: account menu › My account › Sign-in security.
  - Two-factor authentication: after the password, Horizon asks for the 6-digit code of an app (Aegis, 2FAS,
    Google Authenticator, Bitwarden…). Keep the recovery codes somewhere safe: each one replaces the code once if
    you no longer have your phone.
  - Passkeys: sign in without a password, using the device's fingerprint, face or PIN, or a security key. They
    need Horizon to be opened over HTTPS through a domain name (see below); through an IP address, the option is
    hidden and the password remains available.
  - An administrator can remove two-factor authentication and passkeys from an account in Users, for example after
    a lost phone. The password does not change.

Catalog icons come from [dashboard-icons](https://github.com/homarr-labs/dashboard-icons) (Apache 2.0). Logos remain
trademarks of their owners and are only used to identify the apps.

## Signing in with Pocket ID, authentik, Keycloak…

Account menu › Single sign-on (SSO), for administrators. Horizon accepts one OpenID Connect provider; signing in with a
password remains possible.

1. Copy the redirect address shown by Horizon (`https://horizon.example.com/api/oidc/callback`).
2. At the provider, create a client with this address. Pocket ID: "OIDC Clients" page. authentik: an application and its
   OAuth2/OpenID provider.
3. In Horizon, enter the issuer address, the client ID and the client secret. Issuer for Pocket ID: its address; for
   authentik: `https://auth.example.com/application/o/<application>/`; for Keycloak:
   `https://auth.example.com/realms/<realm>`. Horizon checks the provider before enabling it.

An existing Horizon account is never matched by name or email address: each person links their own in My account ›
Sign-in security, or accepts their invitation with the provider. Three options:

- **Create an account at first sign-in**: anyone allowed by the provider gets in without an invitation.
- **Follow the provider's groups**: at each sign-in, the person joins the Horizon groups named like their own, and leaves
  those they no longer have.
- **Administrators group**: its members manage Horizon.

The last two need the provider to send the `groups` list. A Horizon session lasts 30 days: disabling someone at the
provider does not sign them out. To close their access at once, also disable their account in Users.

## Behind a reverse proxy

Horizon works on a subdomain (`horizon.example.com`) with no configuration. For a sub-path (`example.com/horizon`),
set `HORIZON_BASE_PATH=/horizon` and forward the full path to the container.

Horizon reads `X-Forwarded-Proto` to detect HTTPS and then secures its session cookie.
Passkeys are bound to the domain name you open Horizon with: a passkey created on `horizon.example.com` only works
there.

If an app is protected by an authentication proxy (Authelia, authentik…), set an internal address in the tile,
under "Advanced options", through which the Horizon server reaches it directly (for example
`http://192.168.1.10:8989`). Self-signed certificates (Proxmox, Portainer, TrueNAS…) are accepted tile by tile: their
fingerprint is remembered on first contact, and Horizon stops if it changes.

## App keys

API keys are encrypted in the database with a key unique to your installation, `secret.key`, created in the data
folder on first start. They are never sent back to the browser. Back up `secret.key` together with
`horizon.sqlite`: without it, app keys will have to be entered again.

TrueNAS requires an `https://` address: Horizon refuses to send its keys over `http://`, because TrueNAS revokes a
key received unencrypted.

## Backup

Account menu › Backup (administrators).

- **Configuration**: "Export" downloads a readable YAML file (boards, sections, tiles, icons, appearance with its images) to keep,
  edit or reuse on another Horizon. "Import a file…" shows what it contains, then replaces the current boards or
  adds them alongside. App keys and accounts are not included: after an import, tiles connected to their app wait
  for their key.
- **Database copies**: every day, Horizon copies its whole database to `/data/backups` and keeps the last 7, plus a
  copy before each upgrade that changes the database. They can be downloaded from the same window.

To go back to a copy: stop the container, replace `/data/horizon.sqlite` with the copy (renamed
`horizon.sqlite`), then restart. The `secret.key` file must remain the one of the installation.

## Lost access

If no administrator can sign in anymore (forgotten password, lost phone without recovery codes):

```bash
docker exec horizon horizon reset-admin
```

The command re-enables the administrator account, removes its two-factor authentication and passkeys, and prints a
link to open in the browser to choose a new password. With several administrators, name one:
`horizon reset-admin username`.

## Advanced settings

| Variable | Default | Purpose |
|----------|---------|---------|
| `HORIZON_PORT` | `7480` | Listening port inside the container |
| `HORIZON_BASE_PATH` | `/` | Sub-path, when the proxy serves Horizon under a prefix |
| `HORIZON_LOG` | `info` | Log level (`warn`, `info`, `debug`) |
| `HORIZON_DATA_DIR` | `/data` | Database folder |

The container runs as user `99:100`. If you use a host folder instead of a named volume, give it those
permissions: `chown -R 99:100 /path/to/horizon`.

## Development

```bash
cd web && npm ci && npm run dev          # interface on http://localhost:5173
HORIZON_DATA_DIR=./data cargo run        # server on port 7480, from the repository root
```

Full build: `docker build -t horizon:dev .`
