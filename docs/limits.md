# Limits

Three limits hold for the whole server: `max_file_bytes`, the largest file, `workspace_quota_bytes`, the room for all files of one
workspace, and `workspaces_per_person`, how many workspaces somebody can have made. [configuration.md](configuration.md#the-limits) says what they are at first. There is no page for them in the settings yet, so you change them in the database.

This shows what is set, in the folder with `compose.yaml`:

```sh
docker compose exec db psql --username zettel --command 'SELECT max_file_bytes, workspace_quota_bytes, workspaces_per_person FROM instance_settings'
```

The first two numbers are bytes. This allows files of 1 GiB, and 100 GiB for each workspace:

```sh
docker compose exec db psql --username zettel --command 'UPDATE instance_settings SET max_file_bytes = 1024 * 1024 * 1024, workspace_quota_bytes = 100 * 1024::bigint * 1024 * 1024'
```

It counts from the next upload on, and Zettel need not be started again. A file can have 4 GiB at most, and the limit cannot go below 1 MiB. If you
lower the room for a workspace below what it has, nothing is deleted. Only new files are refused.

The files are in the database, so it grows with them, and so does every backup.

## Workspaces

This allows five workspaces for each person:

```sh
docker compose exec db psql --username zettel --command 'UPDATE instance_settings SET workspaces_per_person = 5'
```

- It counts who made a workspace, also after somebody else has become its owner. A deleted one makes room again, once the bytes of its files are
  gone. If you lower the number, nobody loses a workspace. Server admins have no limit.
- Together the limits say how much room the files in the workspaces of one account can take: 3 times 20 GiB at first.
- An account can make workspaces only if the server admins let it in as more than a guest. So nobody gets past the number by inviting another
  address to a workspace of their own. Whoever can invite members to a workspace that a server admin made can: each of those accounts has a number
  of its own.
- **Server admin → Workspaces** shows who made each workspace and how much room it takes.

Who can make any at all is [`ZETTEL_NEW_WORKSPACES`](configuration.md#zettel_new_workspaces).

## Bringing notes in

`max_import_bytes` in the same row is the largest export that can be uploaded for an import: 8 GiB at first, changed in the same way.

An import takes its memory from what is free, so that people who type come first. That has two sides. In a very large collection on a server with
1 GiB, a long note can come as a file instead of a page: the report says so before anything is made, and more memory helps. And while people read
large pages all the time, an import that needs nearly all of that memory may not get on until they stop: smaller ones do.

## Pages for everybody

Whoever reads a page by a [public link](configuration.md#zettel_public_links) has no account, so what they take counts for their address. They have
room and places of their own: however many of them come, nobody who is signed in waits for them or is refused.

Of what all visitors have, one IPv4 address or one /64 of IPv6 gets a sixteenth at most, a /56 a twelfth and a /48 an eighth: a provider gives
a whole /56 or /48 to one customer. That is so for pages and for files alike.

**Pages.** A page that is on its way to a visitor stays in memory until they have taken it. All such pages together get a sixteenth of the
server's memory, 16 MiB at least and 128 MiB at most.

| Memory of the server | For all visitors | One IPv4 address or /64 | One /56  | One /48 |
| -------------------- | ---------------- | ----------------------- | -------- | ------- |
| 256 MiB              | 16 MiB           | 1 MiB                   | 1.3 MiB  | 2 MiB   |
| 1 GiB                | 64 MiB           | 4 MiB                   | 5.3 MiB  | 8 MiB   |
| 2 GiB and more       | 128 MiB          | 8 MiB                   | 10.6 MiB | 16 MiB  |

A page that is larger than the part of one address has as much room once more, which only such pages share. One address, or one /48, gets one of
them at a time.

**Files.** Visitors download 48 files at a time: 3 for one IPv4 address or /64, 4 for a /56 and 6 for a /48. The next ones wait for up to 50
seconds.

Whoever finds no room is told `rate_limited`, and to come back a second later.

**A least speed.** While a page or a file is on its way to a visitor, they have to take 16 KiB a second, which a line of 128 kbit/s carries.
Zettel looks whenever it has waited a minute for them in all, and closes the connection if less than that has gone through. Nothing of this
holds for people who are signed in.

- A page counts by itself. On a line of 128 kbit/s or more, a page of any size arrives. On a slower one it arrives only if it is through
  within the first minute: about 500 KiB at 64 kbit/s. Pages are compressed on their way, so that is a long page.
- Files count together, all that one address takes at the same time, because a browser fetches several pictures at once and each of them has
  a part of the line. Below 128 kbit/s a file arrives only if it is through within a minute.

**Behind a proxy** the address is the one that the proxy names, so without [`ZETTEL_TRUSTED_PROXIES`](configuration.md#zettel_trusted_proxies)
all visitors are one address and share the part of one. A proxy that takes a whole answer at once and passes it on at the pace of its reader, as
nginx does unless it is told otherwise, is a fast reader for Zettel: then the proxy keeps what is not read.

None of this stops somebody with many addresses. Sixteen IPv4 addresses, or eight /48, that ask all the time and take nothing fill the room for
pages, and other visitors are refused meanwhile. People who are signed in notice nothing. `ZETTEL_PUBLIC_LINKS=off` ends it.
