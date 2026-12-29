# Tallystone

A fast, local-first project board for Windows. Kanban, table, calendar, timeline and more, with your data in a SQLite file on your own computer. When you want to work with others, host a community right from the app and friends anywhere can join with a link. No accounts, no servers to rent, no port forwarding.

Built with Tauri 2, Rust and SQLite on the backend, and React, TypeScript and Tailwind on the frontend.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/board-light.png">
  <img src="docs/images/board.png" alt="A Tallystone board with lists for backlog, design, in progress and review">
</picture>

## Features

- **Workspaces and boards**: favorites, members and roles, backgrounds, archive, duplicate, templates, a default view per board.
- **Lists**: WIP limits, colors, "done" lists that complete cards, sorting, archiving.
- **Cards**: markdown descriptions, comments with @mentions, assignees, nested subtasks, dependencies, cross-board links, recurring cards, custom fields, milestones, time tracking.
- **Views**: board, table, list, calendar, timeline, dashboard and workload. Bulk editing, undo and redo.
- **Automation**: rules with triggers, conditions and actions, plus a run history.
- **Search**: command palette (`Ctrl+K`, type `>` for commands), advanced search and saved searches.
- **Personal productivity**: inbox and Windows notifications, My tasks, a daily planner, focus mode with a Pomodoro timer, quick capture.
- **Make it yours**: dark, light and system themes, or a custom theme where you pick every color. Accent colors, density and rebindable shortcuts.
- **Profile**: your name, picture, color and a short bio, synced to the communities you join.
- **Your data**: automatic daily backups, restore, JSON export and import, Trello JSON import, CSV export.
- **Integrations**: webhooks that post to Discord, Slack or any URL, with a delivery log and test button, a local REST API, and a [server API](docs/community-server.md#server-api-for-your-own-tools) with keys for community hosts.
- **AI apps**: let Claude, Cursor and other AI apps read and update shared boards over [MCP](docs/community-server.md#ai-apps-mcp), peer-to-peer with no port forwarding.
- **Community sync**: share workspaces or single boards with friends or a team anywhere. Hosting is peer-to-peer and encrypted, or run the standalone server (on Windows it installs itself to the tray, and it keeps itself up to date). The owner gets a server panel in the app for settings, daily backups, restores and exports. [Read more](docs/community-server.md).
- **Automatic updates**: the app checks GitHub releases, asks, then updates in place.

## Screenshots

| | |
|---|---|
| ![An open card with a cover picture, description and checklist](docs/images/card.png) **Cards** with covers, markdown, checklists and comments | ![Dashboard with progress, charts and time logged](docs/images/dashboard.png) **Dashboard** with progress, workload and time logged |
| ![Timeline of cards across a month](docs/images/timeline.png) **Timeline** you can drag to reschedule | ![Calendar with cards on their due dates](docs/images/calendar.png) **Calendar** of everything that's due |
| ![Cards listed in a table](docs/images/table.png) **Table** for editing many cards quickly | ![Automation rules for a board](docs/images/automations.png) **Automations** that handle the routine steps |

## Community boards in 30 seconds

1. One person opens **Settings → Community → Start a community** (or runs the [standalone server](docs/community-server.md#2-standalone-binary)).
2. They click **Create link** and send the invite link. It works over the internet straight away.
3. Everyone else pastes the link in **Settings → Community → Join a community**.
4. Share a whole workspace from the workspace menu, or one board from its **⋯** menu.

Only boards you share leave your computer. If two people use the same name in a community, the newcomer gets a random name they can change in **Settings → Profile**. See [docs/community-server.md](docs/community-server.md) for hosting options, HTTPS, roles and what syncs.

## Install

Download `Tallystone_<version>_Setup.exe` from the [Releases](../../releases) page and run it. It installs for your account (no admin needed). After that, Tallystone keeps itself up to date: when a new release is published it shows a prompt, downloads the update and restarts.

The plain NSIS (`_x64-setup.exe`) and MSI installers are attached to each release too.

## Build from source

Requirements: [Node.js](https://nodejs.org) 20+, [Rust](https://rustup.rs) (stable), and the [Tauri prerequisites for Windows](https://tauri.app/start/prerequisites/) (WebView2 and the MSVC build tools).

```sh
npm install
npm run tauri dev      # run in development
npm run tauri build    # build installers into src-tauri/target/release/bundle
npm run installer      # build the app plus the setup wizard into ./Installers
```

Release builds sign their update files. Generate a key once with `npx tauri signer generate -w ~/.tauri/tallystone-updater.key`, put the public key in `src-tauri/tauri.conf.json` under `plugins.updater.pubkey`, and keep the private key secret.

The community server builds on its own:

```sh
cd server
cargo build --release  # target/release/tallystone-server
```

## Where data lives

- App database: `%APPDATA%\com.tallystone.app\data.db` (attachments in `attachments\`, backups in `backups\` next to it).
- Server hosted from the app: `%APPDATA%\com.tallystone.app\community-server\community.db`.
- Standalone server: `./tallystone-data/community.db` unless you pass `--data` (installed on Windows: `%LOCALAPPDATA%\Tallystone Server`). Its own backups are in the `backups` folder next to it.

## Local REST API

Turn it on under **Settings → Integrations**. It listens on `127.0.0.1` only and needs `Authorization: Bearer <token>`.

`GET /api/workspaces`, `GET /api/boards`, `GET /api/boards/{id}`, `GET /api/search?q=`, `POST /api/cards` (`{"listId": 1, "title": "..."}`).

## Project layout

```
src/                 React frontend (components/, lib/ for API bindings, store and helpers)
src-tauri/src/       Desktop backend
  db.rs              schema and migrations (sync triggers in v3)
  ops.rs             shared card operations
  sync.rs            community sync client and in-app hosting
  automation.rs, webhooks.rs, api.rs, commands/
  tunnel.rs          peer-to-peer tunnel for public hosting (iroh)
server/              Community server (library + tallystone-server binary)
installer/           Setup wizard that wraps the NSIS installer
scripts/             Build helpers
docs/                Documentation
```

## Releasing

1. Bump `version` in `src-tauri/tauri.conf.json` (and `package.json`).
2. Commit and push, then open **Actions → Release → Run workflow** on GitHub. No tags needed: the workflow labels the release itself.
3. The release workflow builds the setup wizard, the NSIS and MSI installers and the server binaries, and publishes them as a GitHub release with `latest.json`. Installed apps see it within a few hours. The server binaries are signed with the same key, and running standalone servers install them by themselves.

For in-app updates the workflow needs repository secrets `TAURI_SIGNING_PRIVATE_KEY` (the contents of the private key file) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (empty if the key has no password). Without them it still publishes the installers, just without update files.

## Contributing

Issues and pull requests are welcome. Please run `npx tsc -b` and `cargo check` (in `src-tauri` and `server`) before opening a pull request.

## License

[GNU General Public License v3.0](LICENSE). You can use, study, share and modify Tallystone; if you distribute modified versions, they must also be released under the GPL-3.0.
