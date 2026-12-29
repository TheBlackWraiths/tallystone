# Community server

A community server lets a group share boards. Each member keeps using the Tallystone desktop app. Boards that someone shares sync between everyone's apps, and all other boards stay private on each computer.

One server hosts one community. It is a single small program with a built-in SQLite database. There is nothing else to install or configure.

## Choose how to host

| Option | Best for | Reachable from |
| --- | --- | --- |
| **Host in the app** | Friends and small teams | Anywhere on the internet (peer-to-peer), plus your local network |
| **Standalone binary** | A spare PC, home server or VPS | Anywhere on the internet (peer-to-peer), plus a web address if you forward the port |
| **Docker** | Servers that already run containers | Wherever you run it |

### 1. Host in the app (quickest)

1. Open **Settings → Community**.
2. Under **Start a community**, enter a name and click **Start hosting**.
3. You're connected as the owner right away. Click **Create link** under **Invite people** and send the link to others.

The server runs while the app is open and starts again with the app. Windows may ask whether to allow network access the first time; allow it on private networks so others on your network can connect.

**Reaching people anywhere.** Invite links from an app-hosted community look like `tallystone://<id>/join/<code>`. The id is your computer's public key. A friend's app finds you by that key through public discovery, then connects directly to you (it punches through home routers, so there's no port forwarding). When a direct path isn't possible, traffic goes through a public relay. Connections are end-to-end encrypted either way, so relays can't read your boards. This uses [iroh](https://iroh.computer) with its free public discovery and relay servers. **Hosting on this computer** shows whether you're reachable.

If you'd rather use your own domain, put the server behind it and enter the address under **Addresses → Public address**. Invite links then use that address instead.

### 2. Standalone binary

Download `tallystone-server` for Windows, Linux or macOS from the [latest release](https://github.com/TheBlackWraiths/tallystone/releases/latest).

**On Windows, double-click it.** It offers to install itself as a background program:

- It's copied to `%LOCALAPPDATA%\Programs\Tallystone Server` and starts when you log in. No admin rights are needed.
- It runs without a window and shows an icon in the system tray. The tray menu has **Copy invite link** (the first time, that's your owner invite), a web-link variant, **Server details**, **Open data folder**, **Start when I log in** and **Quit**.
- Its database lives in `%LOCALAPPDATA%\Tallystone Server`. If you ran the server before from a folder with a `tallystone-data` folder next to it, that data is brought along.
- Choose **No** in the first prompt to just run it in a console window instead.

The same works from a terminal: `tallystone-server install [--port N] [--name "My Community"] [--public-url URL]`, and `tallystone-server uninstall` to stop it and remove it from startup (your data stays).

**Links it prints.** On start, the server shows two kinds of invite links:

- `tallystone://<id>/join/<code>` works from anywhere with no port forwarding, the same peer-to-peer connection the app uses when it hosts (see above). The id comes from `peer.key` in the data folder, so links keep working after restarts. Turn this off with `--no-peer`.
- `http://<public ip>:<port>/join/<code>` works only if you forward the port on your router. The server finds your public IP by asking `api.ipify.org`, which only sees the address the request comes from. Turn the lookup off with `--no-ip-lookup`, or set `--public-url` to use your own domain instead.

Or build it yourself (needs [Rust](https://rustup.rs)):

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
| `--public-url <url>` | `TALLYSTONE_PUBLIC_URL` | (detected public IP) | Address used in web invite links |
| `--no-peer` | | off | Don't offer `tallystone://` links |
| `--no-ip-lookup` | | off | Don't look up the public IP |
| `--no-auto-update` | | off | Don't install new versions by itself |

Settings you pass to `install` are saved in the community database, and the background copy uses them every time it starts. The owner can change them later from the app (see [Server owner panel](#server-owner-panel)). A flag given on the command line wins over the saved setting.

**Automatic updates.** The standalone server checks the project's [GitHub releases](https://github.com/TheBlackWraiths/tallystone/releases) a minute and a half after it starts, then every 6 hours. When there's a newer version it downloads the build for your system, installs it only if it's signed with the project's release key (the same key the app's own updates use), and restarts itself. Members reconnect on their own within a few seconds. Turn this off in the owner panel or with `--no-auto-update`; the owner can still check by hand. A server hosted from the app updates together with the app. Docker images don't update themselves: pull the new image instead.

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

The container runs as an ordinary user (uid 10001), not root. A volume made by an older image belongs to root; hand it over once before starting the new image:

```sh
docker run --rm -u 0 -v tallystone-data:/data --entrypoint chown tallystone-server -R 10001:10001 /data
```

> The Dockerfile and compose file are provided as a starting point and were not tested as part of this release.

## Server owner panel

The person who joins with the first (owner) invite becomes the community's **owner**. In the app, the owner gets an extra **Server** tab under **Settings → Community**. Nobody else sees it, admins included.

- **Server**: rename the community, see the version and update status, **Check now** for updates, turn automatic updates on or off, and **Restart** the server.
- **Connections** (standalone server only): turn `tallystone://` links on or off, change the port, set a public address, and turn the public-IP lookup on or off. These apply after a restart, and the panel offers one.
- **Backups**: the server makes a copy of the whole community once a day and keeps the last 7 (change the number, or turn daily backups off). **Back up now** makes one by hand; those are never deleted automatically. Each backup can be downloaded to your computer, restored or deleted. Restoring first saves the current state as a new backup, so you can undo it. Restoring brings back boards and their contents; who can sign in stays as it is now. Members, bans, invites, phone sign-ins, API keys and webhooks are kept from the live server, so a restore never brings back someone you banned or removed, or a key or webhook you revoked, and nobody is signed out.
- **Data**: counts of members, shared boards, cards, comments and invites; how much space the database, attachments and backups take; **Compact** to reclaim free space; the data folder's location; and **Export everything** as one JSON file (members, boards, lists, cards and comments, without access tokens).

Backups are plain SQLite files in the `backups` folder inside the data folder, named `community-<date>-<time>.db`. To move a community to another computer, stop the server and copy its whole data folder. Backups don't contain shared files, the email password (that's in `smtp.secret` in the data folder) or the first owner invite (in `owner-invite.secret` until someone uses it).

**Storage limit.** The database and shared files can use up to 20 GB, and one member's files up to a quarter of that. The owner can change the limit in **Settings → Community → Server**.

Changes made from the panel are written to the moderation log.

## HTTPS

The server speaks plain HTTP. When it's reachable from the internet, put it behind a reverse proxy that adds HTTPS, and set `TALLYSTONE_PUBLIC_URL` to the HTTPS address. Over plain HTTP, invite codes, sign-in tokens and API keys can be read by anyone on the network path, so the standalone server prints a warning when it listens beyond this computer without an `https://` public address. `tallystone://` links are always encrypted; when they're on, the server doesn't hand out `http://<public IP>` join links (the tray menu's **Copy web link** still makes one if you ask). Example with [Caddy](https://caddyserver.com):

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

## Teams and server boards

Owners and admins get a **Server** tab under **Settings → Community** (admins see it as **Teams & boards**).

- **Teams** group people, like "Dev team" or "Staff". Create, rename, recolor or delete them there, and pick who's in each.
- **New board on the server** creates a board that belongs to the community rather than to someone's workspace. Choose **Everyone in the community** or **Only certain teams**, and whether each team can view or edit. It shows up in the community's workspace for everyone who can see it.
- Any shared board can be limited to teams and individual people from its board menu → **Who has access…**. People outside them don't see the board at all; owners and admins always can.

Changing a team's members changes who sees its boards right away. A team-only board is set up on the server before anything in it is sent, so it's never visible to everyone, not even for a moment. Team changes are written to the moderation log.

## What syncs

Synced for shared boards: the board's name and settings, lists, cards (title, description, dates, priority, labels, assignees, estimates, recurrence, custom field values, dependencies, milestones), checklists and nested subtasks, and comments.

Kept on each computer: automations, time tracking, attachments, webhooks, notifications, daily plans, the local REST API and app settings.

Changes are instant. Your app sends an edit the moment you make it. Every app also keeps a request open to the server, which answers as soon as anyone changes something, so others see a moved card within a fraction of a second. If that connection drops, apps fall back to checking every few seconds.

**Sharing a workspace or a board.** Share a whole workspace from the workspace menu (top of the sidebar) or **Settings → Community → Boards**. Every board in it syncs, and boards you add to it later are shared automatically. You can also share a single board from its **⋯** menu; the workspace's other boards stay private.

When you join, shared boards are added on their own and grouped by the workspace they came from, under **Shared** in the sidebar. A single shared board appears under its workspace's name too. Renaming or recoloring a shared workspace updates it for everyone; a member renaming their own copy only changes it for them. If you stop syncing a board, it isn't added back unless you add it again under **Settings → Community → Boards**. If two people edit the same card at the same time, the most recent edit wins for that card, judged by each computer's clock (keep clocks set automatically).

## Extras (need a public address)

These work when your server can be reached from the internet at a web address. Start it with `--public-url https://your-domain` so the links it hands out are right. Admins set them up in **Settings → Community**; all are off until someone configures them.

- **Calendar feed**: each member can copy a personal `.ics` link that lists due cards from the boards they can see. Making a new link turns off the old one.
- **Phone page**: `/m` is a small web page for viewing shared boards, ticking cards off and adding cards. The link from the app signs in as you (the token is in the `#` part of the address, which browsers never send to servers).
- **Incoming webhooks**: `POST` JSON like `{"title": "…", "description": "…"}` (or Slack/Discord-style `{"text": "…"}`) to the hook's URL to add a card.
- **GitHub pull requests**: add the URL as a repository webhook (content type `application/json`, the secret shown when you create it, *Pull requests* events). Put a card's code (for example `TS-1a2b3c4d`, shown on each shared card) in a pull request's title, description or branch. Opening and merging the pull request comments on the card, and merging moves it to the list you picked.
- **Discord** (owners only, since its cards are added as the first owner): set your Discord application's *Interactions Endpoint URL* to `https://your-domain/discord`, paste its public key in the app, and use **Add /tally command** once (the bot token is sent straight to Discord and not stored). Members get `/tally add` and `/tally list`.
- **Email digest**: enter your mail provider's SMTP settings and pick an hour (UTC). Members who add an email address get a daily summary of cards assigned to them that are due. Port 465 uses TLS, port 25 plain SMTP (for local relays), anything else STARTTLS. The SMTP password is stored in the server's database and never sent back to apps.
- **Crash reports**: members can turn on crash reports in the app; crashes are sent to this server and admins can read them in Settings → Community.

## Server API for your own tools

Scripts and other programs can read the community's shared boards, and add and change cards, through a small REST API. It belongs to your server: keys made on one server don't work on another.

**Make a key.** Only owners can make, list and revoke keys. An owner opens **Settings → Community → Server → API**, names the key after what will use it, and picks *Read only* or *Read and write*. The key is shown once, so copy it then. The same section shows the API's address and a short guide, and lists every key with when it was last used. Revoking a key stops it at once. A key only works while the owner who made it is still an owner: it stops when they're made an admin or member, and their keys are deleted when they leave, are removed or are banned. Making and revoking keys is written to the moderation log.

**What a key can do.** It can see every shared board, including restricted ones. A write key can also add, change and delete cards and add comments. Changes reach members right away, and the community's activity list shows them under the key's name. A key can't see or change members' accounts, invites, settings or the server itself, and it can't be used to sign in to the app. Each key can make 240 requests a minute.

**Using it.** Send the key with each request as `Authorization: Bearer tsk_...`. Requests and answers are JSON.

```sh
curl https://boards.example.com/api/ext/v1/boards -H "Authorization: Bearer tsk_..."
```

| Method | Address (after `/api/ext/v1`) | Does |
|---|---|---|
| GET | `/boards` | All shared boards |
| GET | `/boards/{boardId}` | A board with its lists, cards and labels |
| GET | `/boards/{boardId}/cards` | Cards, filtered with `?listId=`, `?completed=true` or `false`, `?q=text` |
| POST | `/boards/{boardId}/cards` | Add a card (needs `title`; goes in the first list unless `listId` is given) |
| GET | `/cards/{cardId}` | A card with its checklist and comments |
| PATCH | `/cards/{cardId}` | Change a card |
| DELETE | `/cards/{cardId}` | Delete a card for everyone |
| POST | `/cards/{cardId}/comments` | Comment on a card (`{"body": "..."}`) |
| GET | `/members` | Members of the community |
| GET | `/` | The community's name and the key's access |

Cards take `title`, `description`, `listId`, `dueDate` and `startDate` (`"2027-03-01"`, or `null` to clear), `priority` (0 none to 4 urgent), `completed`, `archived` and `labels` (label names or ids). Errors come back with a status code and a message in `error`: 400 for a bad request, 401 for a missing or revoked key, 403 when a read key tries to change something, 404 when something doesn't exist and 429 when the key is over its limit.

### Reaching the API, with no port forwarding

The server panel lists every address that works for your server:

- **From anywhere, no port forwarding.** Download the server program from the [latest release](https://github.com/TheBlackWraiths/tallystone/releases/latest) onto the computer with your tool (Windows, Linux or macOS) and run the command the panel shows:

  ```sh
  tallystone-server connect <your server's id>
  ```

  It accepts the server's id or any of its `tallystone://` links. It connects peer-to-peer and encrypted, the same way invite links do, and serves the API at `http://127.0.0.1:7480/api/ext/v1` while it runs. Neither side opens anything on the router. Use `--port` for another port, or `--bind 0.0.0.0:7480` to share it with your network. Run it as a service next to your tool to keep it going. The server needs peer-to-peer links switched on (they are by default).
- **On the same computer as your Tallystone app.** The app's own connection to the community is shown as an address on `127.0.0.1` that stays the same between restarts. It works while the app is open.
- **Directly.** On the server's network, use its network address. From anywhere, give it a public address with HTTPS (see above), so keys aren't sent in plain text.

### Using it from code

Any language that can make web requests works, and so can web pages: the API answers browsers' cross-site checks, because it signs in with keys, never cookies.

The API describes itself in the OpenAPI format at `/api/ext/v1/openapi.json` (no key needed). Load it into Postman or Insomnia to try the API, or into a code generator to get a ready-made client for your language.

Python, with the `requests` package:

```python
import requests

api = "http://127.0.0.1:7480/api/ext/v1"
auth = {"Authorization": "Bearer tsk_..."}

boards = requests.get(f"{api}/boards", headers=auth).json()["boards"]
card = requests.post(f"{api}/boards/{boards[0]['id']}/cards", headers=auth,
                     json={"title": "Check the backups", "dueDate": "2027-03-01"})
card.raise_for_status()
```

JavaScript (Node 18 or newer, or a web page):

```js
const api = "http://127.0.0.1:7480/api/ext/v1";
const headers = { Authorization: "Bearer tsk_...", "Content-Type": "application/json" };

const { boards } = await (await fetch(`${api}/boards`, { headers })).json();
await fetch(`${api}/boards/${boards[0].id}/cards`, {
  method: "POST", headers, body: JSON.stringify({ title: "Check the backups" }),
});
```

PowerShell:

```powershell
$api = "http://127.0.0.1:7480/api/ext/v1"
$auth = @{ Authorization = "Bearer tsk_..." }
$boards = (Invoke-RestMethod "$api/boards" -Headers $auth).boards
```

## AI apps (MCP)

AI apps that support the [Model Context Protocol](https://modelcontextprotocol.io), such as Claude Code, Claude Desktop and Cursor, can use the community's shared boards from any computer. Nobody opens a port: the AI app starts the server program, which connects to your server peer-to-peer and encrypted, the same way invite links do.

1. An owner makes a key in **Settings → Community → Server → API**. Pick *Read only* unless the AI should change cards.
2. On the computer with the AI app, download the server program from the [latest release](https://github.com/TheBlackWraiths/tallystone/releases/latest).
3. Add it to the AI app. The server panel shows these settings with your server's id filled in; use the full path of the program you downloaded as `command`:

   ```json
   {
     "mcpServers": {
       "tallystone": {
         "command": "C:\\Tools\\tallystone-server.exe",
         "args": ["mcp", "<your server's id>"],
         "env": { "TALLYSTONE_API_KEY": "tsk_..." }
       }
     }
   }
   ```

   For Claude Code, run this instead:

   ```sh
   claude mcp add tallystone -e TALLYSTONE_API_KEY=tsk_... -- /path/to/tallystone-server mcp <your server's id>
   ```

| Tool | Does | Key |
|---|---|---|
| `list_boards`, `get_board` | Boards, and a board's lists, cards and labels | any |
| `find_cards`, `get_card` | Search a board; one card with its checklist and comments | any |
| `list_members` | Members of the community | any |
| `create_card`, `update_card`, `add_comment`, `delete_card` | Change cards | read and write |

The tools follow the same rules as the [server API](#server-api-for-your-own-tools): a key sees every shared board (restricted ones too), changes appear under the key's name, the limit is 240 requests a minute, and revoking the key stops the AI at once. What the AI reads is sent to the company that runs it. Boards contain text written by all members, which could try to steer an AI, so give it a write key only if you're fine with that, and let the AI app ask before it changes things.

AI apps that connect to a web address instead can use `/api/ext/v1/mcp` on any of the [API's addresses](#reaching-the-api-with-no-port-forwarding), with the key as `Authorization: Bearer tsk_...`. That includes `http://127.0.0.1:7480/api/ext/v1/mcp` while `tallystone-server connect` runs. Both the server and the program must be a version that has this feature.

## Security notes

- Invite links are random, expire (default 3 days), and have a limited number of uses. Revoke unused ones under **Invite people**.
- Access tokens are random and stored hashed on the server. Removing a member revokes their access immediately.
- The server keeps its own daily backups (see [Server owner panel](#server-owner-panel)). Copy one somewhere else from time to time, too. Every member also keeps a full local copy of each shared board.
- Automatic updates are verified with a signature before they're installed; an update that fails the check is ignored. The signature must be for this platform's file and newer than the one the installed update had, so an old signed build can't be passed off as a new release.
- Limits keep one client from tying up the server: 1024 open connections, 8 instant-sync connections per member, 64 streams per peer-to-peer connection and 20,000 changes per sync request.
- Shared files are only served to members who can open a board that uses them (admins see all). Database errors are logged on the server, not sent to apps.

## App protocol

What the Tallystone app itself uses. For your own scripts, use the [server API](#server-api-for-your-own-tools) instead. All endpoints are JSON under `/api/v1`. Authenticated endpoints need `Authorization: Bearer <token>`.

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
| GET / PATCH | `/server` | Owner panel: overview / settings (`name`, `autoUpdate`, `peer`, `ipLookup`, `port`, `publicUrl`, `requireApproval`, `autoBackup`, `keepBackups`, `storageLimitGb`) |
| POST | `/server/restart`, `/server/update-check` | Standalone server only (owner) |
| POST | `/server/backups` | Make a backup now (owner) |
| GET / DELETE | `/server/backups/{name}` | Download (base64) / delete a backup (owner) |
| POST | `/server/backups/{name}/restore` | Restore; the current state is backed up first (owner) |
| POST | `/server/compact` | Reclaim free space (owner) |
| GET | `/server/export` | Everything as JSON, without tokens (owner) |
| GET / POST | `/teams` | List teams (members) / create one `{ name, color, members }` (admin). `color` is `#rrggbb` or a preset: `slate`, `red`, `amber`, `emerald`, `sky`, `violet`, `rose`, `teal` |
| PATCH / DELETE | `/teams/{uid}` | Change a team's name, color or members / delete it (admin) |
| POST | `/boards` | Create a board that belongs to the community `{ uid, name, access, teams, members }` (admin); the app then syncs its contents |
| GET / PUT | `/boards/{uid}/access` | Who can see a board: `access`, `members` and `teams` (`[{ uid, role }]`, role `editor` or `viewer`) |
