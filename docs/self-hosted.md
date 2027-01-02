# Jabuti on your own server (Docker)

The same app, opened in a browser: a small server runs Jabuti's commands and keeps the
database, and everyone in the household signs in with one password. It is one more way to
run Jabuti, next to the desktop and phone apps; nothing about those changes.

**One server is one home.** There are no user accounts: whoever has the password sees
everything, as on a shared computer. To keep two households apart, run two containers.

## Run it

```bash
docker run -d --name jabuti --restart unless-stopped \
  -p 127.0.0.1:8080:8080 \
  -v jabuti-data:/data \
  -e JABUTI_PASSWORD='a long password of your own' \
  ghcr.io/lgili/jabuti:latest
```

Open <http://localhost:8080> and sign in. Or use the
[`docker-compose.yml`](../docker-compose.yml) at the root of the repository:

```bash
JABUTI_PASSWORD='a long password of your own' docker compose up -d
```

To build the image yourself instead of pulling it: `docker build -t jabuti .`

| Setting | Default | What it is |
|---|---|---|
| `JABUTI_PASSWORD` | none, required | The household's password, at least 8 characters. The server refuses to start without it. |
| `JABUTI_ADDR` | `0.0.0.0:8080` | Address and port the server listens on. |
| `JABUTI_DATA` | `/data` | Where the database, the daily backups, exports and keys live. Mount a volume here. |
| `JABUTI_SYNC_HOST` | none | The address the phone app reaches this server at. Setting it turns phone sync on (see below). |
| `JABUTI_SYNC_PORT` | `47375` | The port phones dial, when you publish the sync port under another number. |

## Reaching it from outside your home

The server speaks plain HTTP. On your own network that is as safe as the network; over
the internet the password and your data would travel in the clear. Put a reverse proxy
with HTTPS in front of it, or reach it through a VPN (Tailscale, WireGuard) and leave it
closed to the internet.

With [Caddy](https://caddyserver.com), which gets the certificate by itself, the whole
configuration is:

```text
money.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

The proxy must pass the `Host` header through and set `X-Forwarded-Proto` (Caddy, nginx's
usual `proxy_set_header` lines and Traefik all do): that is how the server knows to mark
its session cookie as HTTPS-only.

## The phone and desktop apps

The phone app pairs with the server the way it pairs with a computer, and then syncs
with it whenever it opens: at home or away, as long as it can reach the address.

1. Say where phones find the server and publish the sync port:

   ```bash
   docker run -d --name jabuti --restart unless-stopped \
     -p 127.0.0.1:8080:8080 -p 47375:47375 \
     -v jabuti-data:/data \
     -e JABUTI_PASSWORD='a long password of your own' \
     -e JABUTI_SYNC_HOST=money.example.com \
     ghcr.io/lgili/jabuti:latest
   ```

   `JABUTI_SYNC_HOST` is a domain or an IP address: the server's address on your network
   (`192.168.1.10`) to sync at home only, or a public one to sync anywhere.
2. In the browser, open Settings → Phone → **Pair phone**.
3. On the phone, open Jabuti → Settings → Your computer and scan the code.

This connection does not go through the reverse proxy. It is plain TCP on port 47375,
encrypted end to end with the key in the pairing code (the same Noise session the apps
use at home), so the port can face the internet: without the key nothing gets through.

- The desktop app pairs with the server too: in the browser, Pair phone → Copy code; in
  the desktop app, Settings → Phone → **Pair with a server**, and paste it. It then syncs
  when it opens and when its window comes back to the front.
- A phone pairs with one computer **or** one server. With a server, pair each phone and
  each computer with it; a phone already paired with a computer that syncs with the server
  gets the server's changes through that computer.
- The phone app and the server must be on the same version when a version changes the
  database; the app says so when they differ.

## What is in `/data`

| File | What |
|---|---|
| `jabuti.db` | Everything: accounts, transactions, investments, settings. |
| `backups/` | One copy of the database per day the server starts, the last 30 kept. |
| `exports/` | The CSV and JSON files you exported from the app. |
| `secrets/` | The keys you typed into the app (Meu Pluggy, the assistant's API key). |
| `screener.json` | The screener's last download of public data. |

A container has no system keychain, so the keys in `secrets/` are plain files only the
container's user can read. Treat the volume like the keys themselves: whoever can read it
can read your bank connection's keys and your data. Back it up by copying the volume
while the container is stopped, or copy the newest file in `backups/`.

To move from the desktop app to the server, stop both and copy the desktop's `jabuti.db`
into the volume (on Linux it is in `~/.local/share/com.lgili.jabuti`, on macOS in
`~/Library/Application Support/com.lgili.jabuti`). Keys don't come along: type them again.

## Updating

```bash
docker compose pull && docker compose up -d
```

The database is upgraded when the new version starts, and that day's backup is taken
before. There is no way back to an older version except restoring a backup.

## How it is protected

- Every page and every command needs a session, which only the password gives.
- One password attempt is checked at a time and a wrong one costs a second, so guessing
  is slow. A long password still matters: there is no lockout.
- The session is a random 256-bit cookie (`HttpOnly`, `SameSite=Strict`, and `Secure`
  behind HTTPS), kept in memory: restarting the server signs everyone out.
- Requests that come from another site are refused.

## What this version leaves out

- **Notifications.** A browser tab gets none; the alerts still show inside the app.
- **The MCP server for desktop assistants.** The Assistant page inside the app works
  with your Claude API key; Ollama is looked for on the server itself, so inside a
  container it is not reachable.
- **More than one household, or per-person passwords.**

The image is published for amd64 and arm64 (a Raspberry Pi 4 or 5 with a 64-bit system).
