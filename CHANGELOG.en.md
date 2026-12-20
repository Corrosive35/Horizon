# Changelog

[Français](CHANGELOG.md)

Version numbers follow [SemVer](https://semver.org/). Each version publishes the image
`ghcr.io/corrosive35/horizon:<version>`; `latest` follows the newest one.

## [Unreleased]

### Added

- Catalog: QBDL.Web.
- Unraid: on the tile, how long pinned containers have been running and the temperature of pinned disks.

### Changed

- The weather belongs to each user (My account, or "Add the weather" in edit mode); guests no longer get
  one. The place chosen until now is kept for every account.
- Unraid and TrueNAS: no more limit on the number of items pinned on a tile.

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

[0.1.0]: https://github.com/Corrosive35/Horizon/tree/v0.1.0
