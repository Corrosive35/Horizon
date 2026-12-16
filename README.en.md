# Horizon

[Français](README.md)

A self-hosted dashboard to organise your apps and shortcuts and share them with other users. Powerful, yet simple:
one image, one volume, one port, and everything is configured from the interface.

> Horizon is at a very early stage (version 0.1). Boards, tiles, users, Docker discovery and widgets are coming in
> the next releases.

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

- **Add an app**: "Edit" button, then "+". Pick the app from the catalog (Jellyfin, Unraid, mailcow…): name, icon
  and usual address are already filled in. For any other site, paste its address: Horizon fetches its name and
  icon.
- **Organise**: sections and boards (tabs); drag tiles, or use the arrow keys on their handle.
- **Find**: press `/` (or Ctrl+K) to search all tiles.
- **Customise**: account menu › Appearance (background, color, tile size, clock).
- **Share**: account menu › Users. Create an account and Horizon generates an invitation link (valid 7 days,
  single use) to send to the person: they choose their own password. Groups ("Family", "Media"…) let you restrict
  a board, a section or a tile to some people. Access without an account (off by default) only shows what you mark
  "Public".
- **My account**: display name, password, light or dark theme, language, board shown at start.

Catalog icons come from [dashboard-icons](https://github.com/homarr-labs/dashboard-icons) (Apache 2.0). Logos remain
trademarks of their owners and are only used to identify the apps.

## Behind a reverse proxy

Horizon works on a subdomain (`horizon.example.com`) with no configuration. For a sub-path (`example.com/horizon`),
set `HORIZON_BASE_PATH=/horizon` and forward the full path to the container.

Horizon reads `X-Forwarded-Proto` to detect HTTPS and then secures its session cookie.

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
