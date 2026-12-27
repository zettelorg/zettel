# Limits

Three limits hold for the whole server. There is no page for them in the settings yet, so you change them in the database.

| Name in the database    | At first | What it means                                     |
| ----------------------- | -------- | ------------------------------------------------- |
| `max_file_bytes`        | 256 MiB  | the largest file that can be put on a page        |
| `workspace_quota_bytes` | 20 GiB   | how much room all files of one workspace may take |
| `workspaces_per_person` | 3        | how many workspaces somebody can have made        |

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

Everybody with an account can make workspaces, unless `ZETTEL_NEW_WORKSPACES` is `admins`. `workspaces_per_person` is how many of
them one person can have at a time, 1 or more. Admins of the server have no limit. This allows five:

```sh
docker compose exec db psql --username zettel --command 'UPDATE instance_settings SET workspaces_per_person = 5'
```

- It counts who made a workspace, also after somebody else has become its owner. A deleted one makes room again, once its files are
  removed. If you lower the number, nobody loses a workspace.
- Together the limits say how much room the files of one person's workspaces can take: 3 times 20 GiB at first.
- Whoever makes a workspace is its owner and can invite people to it, and they get accounts on your server. If that is not what you
  want, set `ZETTEL_NEW_WORKSPACES=admins`.
