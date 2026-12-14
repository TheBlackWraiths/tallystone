# Tallystone

A fast, local-first project board for Windows. Kanban, table, calendar, timeline and more, with your data in a SQLite file on your own computer. When you want to work with others, share boards through a small community server you host yourself.

Built with Tauri 2, Rust and SQLite on the backend, and React, TypeScript and Tailwind on the frontend.

## Features

- **Workspaces and boards**: favorites, members and roles, backgrounds, archive, duplicate, templates, a default view per board.
- **Lists**: WIP limits, colors, "done" lists that complete cards, sorting, archiving.
- **Cards**: markdown descriptions, comments with @mentions, assignees, nested subtasks, dependencies, cross-board links, recurring cards, custom fields, milestones, time tracking.
- **Views**: board, table, list, calendar, timeline, dashboard and workload. Bulk editing, undo and redo.
- **Automation**: rules with triggers, conditions and actions, plus a run history.
- **Search**: command palette (`Ctrl+K`, type `>` for commands), advanced search and saved searches.
- **Personal productivity**: inbox and Windows notifications, My tasks, a daily planner, focus mode with a Pomodoro timer, quick capture.
- **Analytics, themes** (dark, slate, light, system), accent colors and rebindable shortcuts.
- **Your data**: automatic daily backups, restore, JSON export and import, Trello JSON import, CSV export.
- **Integrations**: outgoing webhooks and a local REST API.
- **Community sync**: share boards with a team or community through a self-hosted server. [Read more](docs/community-server.md).

## Community boards in 30 seconds

1. One person opens **Settings → Community → Start a community** (or runs the [standalone server](docs/community-server.md#2-standalone-binary)).
2. They click **Create link** and send the invite link.
3. Everyone else pastes the link in **Settings → Community → Join a community**.
4. Share any board from its **⋯** menu, or add shared boards from **Settings → Community**.

Only boards you share leave your computer. See [docs/community-server.md](docs/community-server.md) for hosting options, HTTPS, roles and what syncs.

## Install

Download the installer from the [Releases](../../releases) page, or build it yourself.

## Build from source

Requirements: [Node.js](https://nodejs.org) 20+, [Rust](https://rustup.rs) (stable), and the [Tauri prerequisites for Windows](https://tauri.app/start/prerequisites/) (WebView2 and the MSVC build tools).

```sh
npm install
npm run tauri dev      # run in development
npm run tauri build    # build installers into src-tauri/target/release/bundle
```

The community server builds on its own:

```sh
cd server
cargo build --release  # target/release/tallystone-server
```

## Where data lives

- App database: `%APPDATA%\com.tallystone.app\data.db` (attachments in `attachments\`, backups in `backups\` next to it).
- Server hosted from the app: `%APPDATA%\com.tallystone.app\community-server\community.db`.
- Standalone server: `./tallystone-data/community.db` unless you pass `--data`.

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
server/              Community server (library + tallystone-server binary)
docs/                Documentation
```

## Contributing

Issues and pull requests are welcome. Please run `npx tsc -b` and `cargo check` (in `src-tauri` and `server`) before opening a pull request.

## License

[GNU General Public License v3.0](LICENSE). You can use, study, share and modify Tallystone; if you distribute modified versions, they must also be released under the GPL-3.0.
