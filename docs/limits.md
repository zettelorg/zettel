# Limits for files

Two limits hold for the whole server: `max_file_bytes`, the largest file, and `workspace_quota_bytes`, the room for all files of one
workspace. [configuration.md](configuration.md#the-limits-for-files) says what they are at first. There is no page for them in the settings yet, so you change them in the database.

This shows what is set, in the folder with `compose.yaml`:

```sh
docker compose exec db psql --username zettel --command 'SELECT max_file_bytes, workspace_quota_bytes FROM instance_settings'
```

The numbers are bytes. This allows files of 1 GiB, and 100 GiB for each workspace:

```sh
docker compose exec db psql --username zettel --command 'UPDATE instance_settings SET max_file_bytes = 1024 * 1024 * 1024, workspace_quota_bytes = 100 * 1024::bigint * 1024 * 1024'
```

It counts from the next upload on, and Zettel need not be started again. A file can have 4 GiB at most, and the limit cannot go below 1 MiB. If you
lower the room for a workspace below what it has, nothing is deleted. Only new files are refused.

The files are in the database, so it grows with them, and so does every backup.
