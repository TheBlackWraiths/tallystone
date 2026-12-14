# Community server

A community server lets a group share boards. Each member keeps using the Tallystone desktop app. Boards that someone shares sync between everyone's apps, and all other boards stay private on each computer.

One server hosts one community. It is a single small program with a built-in SQLite database. There is nothing else to install or configure.

## Choose how to host

| Option | Best for | Reachable from |
| --- | --- | --- |
| **Host in the app** | Friends and small teams | Anywhere on the internet (peer-to-peer), plus your local network |
| **Standalone binary** | A spare PC, home server or VPS | Wherever you run it |
| **Docker** | Servers that already run containers | Wherever you run it |

### 1. Host in the app (quickest)

1. Open **Settings → Community**.
2. Under **Start a community**, enter a name and click **Start hosting**.
3. You're connected as the owner right away. Click **Create link** under **Invite people** and send the link to others.

The server runs while the app is open and starts again with the app. Windows may ask whether to allow network access the first time; allow it on private networks so others on your network can connect.

**Reaching people anywhere.** Invite links from an app-hosted community look like `tallystone://<id>/join/<code>`. The id is your computer's public key. A friend's app finds you by that key through public discovery, then connects directly to you (it punches through home routers, so there's no port forwarding). When a direct path isn't possible, traffic goes through a public relay. Connections are end-to-end encrypted either way, so relays can't read your boards. This uses [iroh](https://iroh.computer) with its free public discovery and relay servers. **Hosting on this computer** shows whether you're reachable.

If you'd rather use your own domain, put the server behind it and enter the address under **Show advanced addresses → Public address**. Invite links then use that address instead.

### 2. Standalone binary

Build it (needs [Rust](https://rustup.rs)):

```sh
cd server
cargo build --release
./target/release/tallystone-server --name "My Community"
```

On first start it prints a one-time **owner invite link**. Open Tallystone → **Settings → Community → Join a community**, paste the link, and pick a display name.

Options (each also has an environment variable):

| Flag | Env | Default | Meaning |
| --- | --- | --- | --- |
| `--data <dir>` | `TALLYSTONE_DATA` | `./tallystone-data` | Where `community.db` lives |
| `--port <n>` | `PORT` | `7420` | Port to listen on |
| `--bind <addr>` | `TALLYSTONE_BIND` | `0.0.0.0:<port>` | Full listen address |
| `--name <name>` | `TALLYSTONE_NAME` | `Tallystone Community` | Name for a new community |
| `--public-url <url>` | `TALLYSTONE_PUBLIC_URL` | (from the request) | Address used in invite links |

Create an invite from the command line (for example, if you lost the owner link):

```sh
tallystone-server invite --role owner --uses 1 --hours 24 --data ./tallystone-data
```

### 3. Docker

```sh
docker compose up -d
docker compose logs tallystone   # copy the owner invite link
```

Edit `docker-compose.yml` to set the community name and public URL. Data is kept in the `tallystone-data` volume.

> The Dockerfile and compose file are provided as a starting point and were not tested as part of this release.

## HTTPS

The server speaks plain HTTP. When it's reachable from the internet, put it behind a reverse proxy that adds HTTPS, and set `TALLYSTONE_PUBLIC_URL` to the HTTPS address. Example with [Caddy](https://caddyserver.com):

```
boards.example.com {
    reverse_proxy localhost:7420
}
```

## Roles

| Role | Can |
| --- | --- |
| Owner | Everything, including renaming the community and making other owners |
| Admin | Invite people, change roles up to admin, remove or ban members, remove any shared board |
| Member | Share boards and edit shared boards |
| Viewer | See shared boards (read-only) |

The server enforces roles itself; the app just hides actions you can't take.

**Remove vs. ban.** Removing someone takes away their access, but they can come back with a new invite. Banning also blocks their app from joining again, even with a new invite. Each app install has a random device id that it sends when joining; the server stores only a hash of it. Lift a ban under **Settings → Community → Banned**. A ban is tied to the app install, so someone who reinstalls or uses another computer could get back in with a fresh invite. Keep invites limited to the people you trust.

## What syncs

Synced for shared boards: the board's name and settings, lists, cards (title, description, dates, priority, labels, assignees, estimates, recurrence, custom field values, dependencies, milestones), checklists and nested subtasks, and comments.

Kept on each computer: automations, time tracking, attachments, webhooks, notifications, daily plans, the local REST API and app settings.

Changes are instant. Your app sends an edit the moment you make it. Every app also keeps a request open to the server, which answers as soon as anyone changes something, so others see a moved card within a fraction of a second. If that connection drops, apps fall back to checking every few seconds.

When you join, every shared board is added to a workspace named after the community, and boards shared later appear on their own. They're listed under **Shared** in the sidebar. If you stop syncing a board, it isn't added back unless you add it again under **Settings → Community → Shared boards**. If two people edit the same card at the same time, the most recent edit wins for that card, judged by each computer's clock (keep clocks set automatically).

## Security notes

- Invite links are random, expire (default 3 days), and have a limited number of uses. Revoke unused ones under **Invite people**.
- Access tokens are random and stored hashed on the server. Removing a member revokes their access immediately.
- Back up the server's `community.db`. Every member also keeps a full local copy of each shared board.

## API

All endpoints are JSON under `/api/v1`. Authenticated endpoints need `Authorization: Bearer <token>`.

| Method | Path | Notes |
| --- | --- | --- |
| GET | `/info` | Community name and version (no auth) |
| POST | `/join` | `{ "invite", "name" }` → `{ token, user }` |
| GET / PATCH | `/me` | Your profile (`name`, `color`) |
| GET | `/members` | |
| PATCH / DELETE | `/members/{uid}` | Change role / remove (admin) |
| GET / POST | `/invites` | List / create (`{ role, uses, hours }`, admin) |
| DELETE | `/invites/{id}` | Revoke (admin) |
| GET | `/boards` | Shared boards |
| POST | `/sync` | `{ boards: { uid: sinceRev }, changes: [...] }` → results, new changes, cursors |
| PATCH | `/community` | Rename (owner) |
