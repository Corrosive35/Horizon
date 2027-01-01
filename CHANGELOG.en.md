# Changelog

[Français](CHANGELOG.md)

Version numbers follow [SemVer](https://semver.org/). Each version publishes the image
`ghcr.io/corrosive35/horizon:<version>`; `latest` follows the newest one.

## [0.2.0] - 2027-01-01

### Added

- Sign in with Pocket ID, authentik, Keycloak or another OpenID Connect provider: linking an existing account,
  invitations, account creation at first sign-in, groups and administrators taken from the provider.
- Appearance: your own name and logo, including on the sign-in page, and a background picture with an adjustable veil.
- Interface in German, Spanish, Italian, Dutch and Portuguese.
- Temperatures in °F, chosen in My account or based on the device's region.
- RSS tile: the latest articles from your sites, up to eight feeds per tile.
- Lists on tiles: who is watching what, with the poster (Plex, Jellyfin, Emby, Tautulli, to be ticked); upcoming
  releases (Sonarr, Radarr, Lidarr); current downloads (qBittorrent, Transmission).
- Unraid: tiles suggested from your containers, without access to the Docker socket; container logs in the panel; UPS
  status.
- Weather: click it for the coming days, rain, sun times, air quality and pollen.
- Forgejo and Gitea: latest Actions run of a followed repository.
- Search: the web as a last resort, with the engine chosen in My account.
- Horizon can be installed as an app on phones and computers (HTTPS required).
- A saved optional key can be cleared from the tile dialog.
- Catalog: slskd, SaveSync-Server, Dockhand, Arcane, Komodo, FreshRSS, Miniflux, Karakeep, Komga, Kavita, ntfy,
  Healthchecks, Gatus, Backrest, Gluetun, Vikunja, RomM, changedetection.io, n8n, Ollama, Open WebUI, Pocket ID,
  QBDL.Web, C411, UNIT3D (tracker account), autobrr, qui, Tdarr and Maintainerr.
- Catalog, with figures on the tile: Jellystat, PhotoPrism, Calibre-Web, Kapowarr, Wizarr, linkding, BookStack,
  Trilium, Tandoor, Grocy, Homebox, Homebridge, evcc, OctoPrint, Mainsail, Fluidd, Netdata, Prometheus, PeaNUT, Cup,
  Kopia, Technitium DNS, NetBird and Jenkins.
- Catalog, with link and status: 62 more apps, including Stirling PDF, Authelia, Node-RED, Zigbee2MQTT, Jeedom, Dockge,
  Cockpit, Synology DSM, Seafile, Actual Budget, Firefly III, Memos, SearXNG and ComfyUI.
- Suggested websites: 70 more, usable everywhere, including Apple Music, HBO Max, Steam, TikTok, Google Docs, Proton
  Drive, Microsoft Copilot, Todoist, OpenStreetMap, AWS, PayPal, Booking.com, Duolingo and Internet Archive.
- Add window: pick a category, next to the search.
- Unraid: on the tile, how long pinned containers have been running and the temperature of pinned disks.

### Changed

- The weather belongs to each user (My account, or "Add the weather" in edit mode); guests no longer get
  one. The place chosen until now is kept for every account.
- Unraid and TrueNAS: no more limit on the number of items pinned on a tile.
- Amazon, Vinted and Wikipedia are suggested at their international address.

### Removed

- Shortcuts to websites specific to one country are no longer suggested: impots.gouv.fr, ameli.fr, Doctolib, Leboncoin,
  Le Monde, france.tv, Canal+, and the Orange, Free, SFR, laposte.net, GMX, Infomaniak, mailbox.org and Posteo
  webmails. Your existing tiles stay in place.

## [0.1.0] - 2026-12-19

First published version.

### Installation

- One Docker image (amd64 and arm64), one `/data` volume, one port (7480); Unraid template included.
- First-run wizard: create the administrator account, everything else is set in the interface.
- Works behind any reverse proxy, on a subdomain or a sub-path (`HORIZON_BASE_PATH`).

### Dashboard

- Boards (tabs), sections and tiles; add from a catalog of about sixty self-hosted apps and nearly seventy
  well-known websites, or from a plain address (name and icon fetched).
- Free placement: drag and drop with mouse, finger or keyboard; tiles from 1 to 6 columns and rows, icon-only
  mode (four per cell); column count set per board, the same on every screen.
- Status of each app (green, orange or red dot), search (`/` or Ctrl+K), appearance (background, color, tile
  size, clock, Open-Meteo weather, server resources), light or dark theme, French and English.
- Dialogs close with a click outside, without saving anything; confirmations inside the interface.

### App data and actions

- Useful figures on tiles, read by the server, read-only, each at its own pace: downloads (Sonarr, Radarr,
  qBittorrent, SABnzbd…), media (Jellyfin, Plex, Emby, Tautulli…), network (Pi-hole, AdGuard Home, Traefik,
  OPNsense…), servers (Unraid, TrueNAS, Proxmox, Glances, Scrutiny…), monitoring (What's Up Docker, Beszel, Gotify,
  Uptime Kuma…), mail (mailcow, Mail-in-a-Box, Mailpit), GitHub.
- Actions, off by default, administrators only and logged: Pi-hole pause, Unraid and TrueNAS containers and VMs
  (start, stop, update), download clients' slow mode or pause, missing-item searches, library scans, speed test.
- API keys encrypted with a key unique to the installation, never sent back to the browser; self-signed
  certificates accepted tile by tile, with their fingerprint remembered.

### Users and sharing

- Accounts invited by a single-use link; groups; visibility per board, section or tile; access without an
  account, limited to what is marked "Public".
- "Administrators" group kept up to date automatically, default visibility of new tiles; a personal group for
  each account.
- Each user's space: their own sections and links, and their own layout of shared tiles.

### Security and backup

- Two-factor authentication (TOTP app, recovery codes) and passkeys.
- `horizon reset-admin` command when access is lost.
- Configuration export and import as YAML; daily database copy (7 kept) and one before each schema update.

[0.2.0]: https://github.com/Corrosive35/Horizon/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/Corrosive35/Horizon/tree/v0.1.0
