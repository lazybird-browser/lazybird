---
title: Lazybird Sync
description: Sync bookmarks, history and open tabs between your Lazybird browsers with your own server.
sidebar:
  hidden: true
---

Lazybird Sync is a small service that be self-hosted to sync bookmarks, history and open tabs in the Lazybird browser across multiple devices.

The code is [on GitHub in the `lazybird-browser/lazybird-sync` repo](https://github.com/lazybird-browser/lazybird-sync).

Data is encrypted before it reaches the server, so the server has no visibility into what's being synced.

## Run the server

Get the code:

```sh
git clone https://github.com/lazybird-browser/lazybird-sync.git
cd lazybird-sync
```

With Docker:

```sh
docker compose up -d
```

Without Docker, with [mise](https://mise.jdx.dev), which installs Rust:

```sh
mise trust
mise install
mise run build
./target/release/lazybird-sync
```

Without mise, install [Rust](https://rustup.rs) 1.100 or newer and run `cargo build --release`.

The server listens on `http://127.0.0.1:8675`. It does not do HTTPS.

To connect from other devices, put a reverse proxy such as [Caddy](https://caddyserver.com) or `tailscale serve` in front of it.

## Connect Lazybird

1. Open **Lazybird Sync** in the browser menu (☰)
2. Enter the URL of the server, and click **Connect**
3. Click **Copy sync key**, and save the key in a password manager
4. On each other device, paste the sync key in place of the URL

The open tabs of your other devices are in the tab view, under **Other Devices**. To change the name that a device has there, open **Lazybird Sync** on it.

Each user connects with the URL of the server and gets a separate account tied to a sync key. The key is the only way to read the data.

Lost keys cannot be recovered, but each device keeps its own bookmarks and history.

To delete your data from the server, click **Delete sync data** in Lazybird. This also disconnects the device, and the sync key will stop working on all devices. Each device keeps its own bookmarks and history.

If you lose a device, delete the sync data from another device, and then re-connect with the URL of the server. History and bookmarks will start syncing again with a new sync key.

## Settings

| Environment variable     | Default            | Effect                                                         |
| ------------------------ | ------------------ | -------------------------------------------------------------- |
| `DATABASE`               | `lazybird-sync.db` | Database file (SQLite)                                         |
| `LISTEN`                 | `127.0.0.1:8675`   | Address and port                                               |
| `SIGNUPS`                | `on`               | `off` refuses new accounts. Existing accounts continue to work |
| `HISTORY_RETENTION_DAYS` | `1825` (5 years)   | The server deletes older history. `0` keeps all history        |

If strangers can reach the server, set `SIGNUPS` to `off` after everybody has an account.

If somebody needs to rotate their sync key, set `SIGNUPS` back to `on` so they can re-connect after they delete their data.

## Backups

All data is in one SQLite file. This command writes a complete copy, also while the server runs:

```sh
lazybird-sync backup /path/to/backup.db
```

With Docker:

```sh
docker compose exec sync lazybird-sync backup /data/backup.db
docker compose cp sync:/data/backup.db .
docker compose exec sync rm /data/backup.db
```

Do not copy the database file itself while the server is running, since the copy can miss the latest changes.

To restore a backup, stop the server, delete the `-wal` and `-shm` files, and put the backup in place of the database file.

## What the server _does_ see

The server can see:

- When a device syncs and from which IP address
- How many records it has
- How large those records are
- Which records are history, bookmarks or open tabs, and so how many devices sync

The server **cannot** see URLs, titles, the names of the devices or a user's sync key.
