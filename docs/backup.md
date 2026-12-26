# Back up and restore

All commands are for the folder with `compose.yaml` and `.env`.

**What is in a backup:** everything. Accounts, workspaces, pages with their older versions, uploaded files, and settings. It is one
file, and it is not encrypted: whoever has it can read all notes. Passwords are not in it as text.

**What is not:** the file `.env`. Keep a copy of it, above all if single sign-on is set up in there. The database password in it is only for this
machine, and a new one is fine for a new machine.

## Make a backup

Zettel can run on meanwhile, and nobody notices.

```sh
mkdir -p backups
docker compose exec -T db pg_dump --username zettel --format custom zettel > backups/zettel.dump
```

It has everything that was saved up to the moment when the command began. **Copy it to another machine.** A backup on the same disk
does not help when the disk breaks.

### Every night

Open your list of timed jobs with `crontab -e`, and add this line, with your own folder at its beginning. The `backups` folder has to
be there.

```cron
15 3 * * * cd /home/ana/zettel && docker compose exec -T db pg_dump --username zettel --format custom zettel > backups/new.dump && mv backups/new.dump backups/$(date +\%A).dump
```

At a quarter past three it makes a backup named after the day, such as `Monday.dump`. A week later the next Monday takes its place, so there are
always seven. If something goes wrong, the older ones stay as they are, and what is there of the new one is in `new.dump`.
The user of this list has to be allowed to use Docker.

Nobody tells you when the job has stopped. This says how old the newest backup is, and fails if it is older than two days, or if there is none:

```sh
sh scripts/backup-age.sh backups
```

If you have something that watches over your machine already, let it run this once a day. A failure is an exit code of 1.

## Test a backup

A backup is worth something once it was restored. This puts it into a second database next to the real one, and has Zettel open every
page and read every file in there. The real one is not touched, and people can go on working.

```sh
docker compose exec db createdb --username zettel zettel_check
docker compose exec -T db pg_restore --username zettel --dbname zettel_check --exit-on-error --single-transaction < backups/zettel.dump
docker compose run --rm -e DATABASE_URL=postgres://zettel@db:5432/zettel_check zettel verify
```

The last command says:

```text
Pages: 1,204. All of them open.
Files: 86, 412.0 MiB. All of them are whole.
```

Compare the numbers with what you expect. The same file on several pages counts once. Then remove the second database:

```sh
docker compose exec db dropdb --username zettel zettel_check
```

This needs as much free disk space as the real database has.

### What `zettel verify` does

It opens every page as the server does, and compares every file with the checksum from its upload. It changes nothing. You can run it on the
real database at any time, also while people work:

```sh
docker compose run --rm zettel verify
```

| It ends with | which means                                                              |
| ------------ | ------------------------------------------------------------------------ |
| 0            | Everything is whole.                                                     |
| 1            | Something is damaged. Each page and each file is named with its id.      |
| 2            | It could not look at everything. The last line says why, and what to do. |

It says how far it is every few seconds. 100,000 pages took it about a minute, with 100 MB of memory. With `--workspace family` at the end it
looks only at the workspace with the address `family`.

To get to a page that it names, open any page of the same workspace. Take the last 32 characters of the address away, and put the id
there, without its hyphens. The page offers its last readable text, and says when that is from. Whoever may change the page can recover it
with that. If that is too old, or there is none, get the text [out of a backup](#look-into-a-backup).

It does not look at the older versions of pages, and it cannot know about a page that is missing from the backup altogether.

## Look into a backup

This is for a page that somebody has deleted, or that is damaged. It starts a second Zettel on a backup, next to the running one. First put
the backup into the database `zettel_check`, with the first two commands of [Test a backup](#test-a-backup). Then:

```sh
docker compose run --rm --publish 127.0.0.1:8081:8080 -e DATABASE_URL=postgres://zettel@db:5432/zettel_check -e ZETTEL_PUBLIC_URL=http://localhost:8081 zettel
```

Open `http://localhost:8081` on the same machine, sign in as always, and copy what you need. `Ctrl+C` ends it. Nothing that you do there
changes the real one. At the end remove the second database.

## Put a backup back

This replaces everything with what is in the backup.

**On a new machine**, do steps 1 and 2 of [install.md](install.md#start-it) with one difference: start only the database first.

```sh
docker compose up --detach --wait db
docker compose exec -T db pg_restore --username zettel --dbname zettel --exit-on-error --single-transaction < backups/zettel.dump
docker compose up --detach --wait
```

**On the same machine**, stop Zettel and put the old database aside, under another name. If the restore goes wrong, it is still there.

```sh
docker compose stop zettel
docker compose exec db psql --username zettel --dbname postgres --command 'ALTER DATABASE zettel RENAME TO zettel_before'
docker compose exec db createdb --username zettel zettel
docker compose exec -T db pg_restore --username zettel --dbname zettel --exit-on-error --single-transaction < backups/zettel.dump
docker compose up --detach --wait
docker compose run --rm zettel verify
```

When everything is as it should be, delete the old one:

```sh
docker compose exec db dropdb --username zettel zettel_before
```

`pg_restore` puts back all or nothing. If it says that something `already exists`, the database was not empty, and nothing has changed.

### People who had a page open

They need not do anything. The browser finds the server again by itself. If the page has text that is not in the backup, it says "This page was
restored to an earlier state", shows all the text as they had it, and has a button to copy it. So the last hours are often not lost, as long as nobody
closes the tab. After that they can go on writing.

Whoever signed in after the backup has to sign in again. Whoever made an account after it needs a new invite.

## To a new version of Postgres

Small updates, such as from 18.7 to 18.8, need nothing special:

```sh
docker compose pull db
docker compose up --detach --wait
```

A new major version, such as 19, cannot read the files of the one before. You get there with a backup. Do this only when `compose.yaml` of a
new version of Zettel names another Postgres, because Zettel is tested with that one alone.

**1. Before you get the new `compose.yaml`**, stop Zettel, so that nobody writes any more, and make a backup:

```sh
docker compose stop zettel
docker compose exec -T db pg_dump --username zettel --format custom zettel > backups/zettel.dump
```

**2. With the new `compose.yaml`**, put it into the new Postgres, which begins empty:

```sh
docker compose up --detach --wait db
docker compose exec -T db pg_restore --username zettel --dbname zettel --exit-on-error --single-transaction < backups/zettel.dump
docker compose up --detach --wait --build
docker compose run --rm zettel verify
```

The new version has a volume of its own, and the one of the old version stays. With the old `compose.yaml` you are back where you were.

If you forget the first step, Zettel comes up empty and asks to be set up. Nothing is lost: go back to the old `compose.yaml`, and begin with
step 1.
