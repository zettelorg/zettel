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
