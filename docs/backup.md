# Back up and restore

This is for Docker. On Kubernetes, [kubernetes.md](kubernetes.md#backups) has the commands, and makes the same files.

All commands are for the folder with `compose.yaml` and `.env`. They work in `bash` and in `fish`.

## Make a backup

```sh
sh scripts/backup.sh backups
```

It takes a moment, and people can go on writing. At the end it says what it has made:

```text
The backup is made and was read back: /home/ana/zettel/backups/zettel-2026-12-26-150700.dump, 209M, 3 accounts and 1204 pages.
```

**Copy the file to another machine.** A backup on the same disk does not help when the disk breaks.

If something goes wrong, it says why and makes no file. The older backups stay as they are: by hand it never deletes one.

With [search by meaning](configuration.md#search-by-meaning), which is on in the container image, a backup also has what the model knows of the pages: about 13 MB more for 10,000 pages, and [more with a model of your own](limits.md#search-by-meaning). After a restore nothing has to be
read again. Which model was chosen is in the backup as well: a server that it is put back onto sends the pages to the same address.

### Every night

Open your list of timed jobs with `crontab -e`, and add this line with your own folder in it:

```cron
15 3 * * * cd /home/ana/zettel && sh scripts/backup.sh backups 14 > /dev/null
```

It makes a backup at a quarter past three, and keeps the newest 14. Before it deletes an older one, it has Zettel look at the whole database. If something there is
damaged, it still makes the new backup, but it deletes none and ends with an error, so that damaged backups do not push out the good ones. `cron` sends that by mail
if it is set up for it.

The user of this list has to be allowed to use Docker.

### Is it still working?

Nobody tells you when the job has stopped. This says how old the newest backup is. It fails if that is older than two days, if there is none, or if the nightly job
has found something damaged:

```sh
sh scripts/backup-age.sh backups
```

If you have something that watches over your machine already, let it run this once a day. A failure is an exit code of 1.

### What is in it

**Everything:** accounts, workspaces, pages with their older versions, uploaded files, and settings. It is one file for each backup, and it is
**not encrypted**: whoever has it can read all notes. The scripts make it readable for you alone.

The search index needs no backup. It is in a volume of its own, `search-index`, and Zettel makes whatever is missing there from the database.

**Not in it:** the file `.env`. Keep a copy, above all if single sign-on is set up in there. If it has a `ZETTEL_SECRET_KEY`, keep that copy in
another place than the backup: whoever has both can read the keys of your providers, gets the address of every public link, which opens its page, and can ask your sign-in
provider about people as this server does. A copy of the file from before you [changed that key](configuration.md#zettel_secret_key_before) belongs to the backups from then. Without a `ZETTEL_SECRET_KEY` the addresses of public links are in the backup as they are. Setting a key later does
not change those that are there already: each stays readable in every new backup until its link gets a [new address](configuration.md#zettel_secret_key) or ends.

## Try a backup out

```sh
sh scripts/try-backup.sh backups/zettel-2026-12-26-150700.dump
```

This puts the backup into a second database, has Zettel open every page and read every file in it, and takes it away again. The real one is
not touched. It needs as much room on the disk as the real one has. Do it now and then: a backup is worth something once it was restored.

```text
Tables: 46. All of them can be read.
Pages: 1,204. All of them open.
Files: 86, 412.0 MiB. All of them are whole.
This backup is good.
```

### Look into it

For a page that somebody has deleted, for example. Leave the second database there, and start a second Zettel on it:

```sh
sh scripts/try-backup.sh --keep backups/zettel-2026-12-26-150700.dump
docker compose run --rm --publish 127.0.0.1:8081:8080 -e DATABASE_URL=postgres://zettel@db:5432/zettel_check -e ZETTEL_PUBLIC_URL=http://127.0.0.1:8081 -e ZETTEL_SECRET_KEY= -e ZETTEL_SECRET_KEY_FILE= -e ZETTEL_SECRET_KEY_BEFORE= -e ZETTEL_SECRET_KEY_BEFORE_FILE= zettel
```

Open `http://127.0.0.1:8081` on the same machine, sign in as always, and copy what you need. Nothing that you do there changes the real one. It has no secret key, so it
cannot use what the real one asks your sign-in provider with: each of those tokens is good for one time. It cannot copy the address of a public link either that was sealed with the key. **Do the same with a copy
of the disk, or of the whole database, that runs beside the real one.** `Ctrl+C` ends it. Then take the second database away:

```sh
docker compose exec db dropdb --username zettel zettel_check
```

## Put a backup back

This replaces everything with what is in the backup.

```sh
docker compose stop zettel
sh scripts/restore.sh backups/zettel-2026-12-26-150700.dump
```

It loads the backup next to what is there, and has Zettel open every page and read every file in it. Only then does it take the place of the old one, at one moment, and Zettel
starts. If anything goes wrong before that, or somebody stops it, or the connection breaks, the old Zettel is in its place and nothing has changed. If the disk is so full that Postgres itself does not start, make room
first. It needs as much room on
the disk again as Zettel takes.

**On a new machine**, do step 1 of [install.md](install.md#start-it), and then:

```sh
docker compose build
sh scripts/restore.sh backups/zettel-2026-12-26-150700.dump
```

### People who had a page open

They need not do anything. The browser finds the server again by itself. If a tab has text that is not in the backup, it offers all the text that it
had, with a button to copy it. So the last hours are often not lost, as long as nobody closes the tab.

A page that was made after the backup is not there any more. The tab of whoever made it offers all of its text. Everybody else is offered only what they
had typed and what was never saved: the browser cannot tell a page that is gone from one that they may not see any more.

Whoever signed in after the backup has to sign in again. Whoever made an account after it needs a new invite.

### Public links

**A link that somebody has withdrawn since the backup works again**, for everybody who has its address, and so does one that ended because of something else. The log
that said so is gone as well. If there may be one, start Zettel with public links turned off: `ZETTEL_PUBLIC_LINKS=off` in `.env`, before `restore.sh`. Then no link
opens anything. Go through the list of public links in the settings of each workspace (**Public links**), and end those that should not be there. To be sure
without looking, turn public links off for the workspace and on again: that ends all of its links for good. Take the line out of `.env` when you are done, and run `docker compose up --detach --wait`.

### People who are gone

**An account that was disabled since the backup is enabled again**, with its password and its API tokens. Disable it once more under **Server admin → Users**.
**An account that was deleted since the backup is there again** as well, with its private pages. Delete it once more there.
If Zettel asks your sign-in provider about people again (`offline_access`), it cannot find out by itself who was deactivated there meanwhile. After a backup was put back it asks
about nobody before they sign in there again. After a disk was put back, or the database to a point in time, it goes on asking, and takes no refusal for a sign that somebody is gone before
the provider has said something about them once. Look at the list under **Server admin → Single sign-on**, and disable by hand who is gone. [authentik.md](authentik.md#6-how-changes-in-authentik-reach-zettel) says why. If your provider also sends its
people by itself, start a full synchronisation there: the list in the backup is as old as the backup. That puts right whoever it still has, active or not. **It never says anything about those
whom it has deleted since the backup,** and their accounts are open. Compare with the provider, and disable them under **Server admin → Users**. A day later the page above also lists them under
_People from_ your provider, as people whom it has not sent for long. An account that the list had made after the backup is made again.

### A backup from before another secret key

What is sealed in it opens with the `ZETTEL_SECRET_KEY` that the server had then. So before you put it back, set that one as
[`ZETTEL_SECRET_KEY_BEFORE`](configuration.md#zettel_secret_key_before) in `.env`, beside the one that the server has now. Zettel then seals all of it with the present key, and
says in its log when the old one can go again. If you have lost that key, no page and no file is lost: the keys of the providers have to be entered again, addresses of public links
cannot be copied again, and people sign in once more through the provider.

### The way back

What was there before is kept, in a database called `zettel_before_` and the date. `restore.sh` says how to delete it when all is well. This shows what there is:

```sh
docker compose exec db psql --username zettel --list
```

To go back to it, put its name into the last of these:

```sh
docker compose stop zettel
docker compose exec db dropdb --username zettel zettel
docker compose exec db psql --username zettel --dbname postgres --command 'ALTER DATABASE zettel_before_20261226_150700 RENAME TO zettel'
docker compose up --detach --wait
```

## Is everything whole?

```sh
docker compose run --rm zettel verify
```

It reads every table, opens every page and every view of a database as the server does, and compares every file with the checksum from its upload. If the server keeps keys of providers of
language models, it opens each with `ZETTEL_SECRET_KEY`, which the command above has from `.env` as the server does, and so it does with the address of each
public link that is sealed with it. An address that is stored as it is needs no key. It changes nothing, and people can go on working. 100,000 pages take about a minute.

| It ends with | which means                                                                              |
| ------------ | ---------------------------------------------------------------------------------------- |
| 0            | Everything is whole.                                                                     |
| 1            | Something is damaged. It names each table, page, file, view, connection and public link. |
| 2            | It could not look, or nobody has ever used this database. The last line says why.        |

With `--workspace family` at the end it names only the pages, files and public links of the workspace with the address `family`.

**If it says that a part of the disk cannot be read:** keep all backups. The nightly job deletes none as long as it is so. Put the newest one
back that is whole, best on another disk. `backup.sh` makes no new one from such a database.

**If it names a page:** open any page of the same workspace. Take the last 32 characters of the address away, and put the id there, without its hyphens. The page
offers its last readable text, and says when that is from. Whoever may change the page can recover it with that. If that is too old, or there is none, get the
text [out of a backup](#look-into-it).

**If it names a view of a database:** the rows and their values are whole, and only that view is lost. Delete it, or take it
[out of a backup](#look-into-it).

**If it names a connection:** its key was sealed with another `ZETTEL_SECRET_KEY` than the one that is set now, which is so after a backup is put back onto
another server, or one from before you changed the key. Put the secret key that the server had then into [`ZETTEL_SECRET_KEY_BEFORE`](#a-backup-from-before-another-secret-key), or enter the key of the provider again under **Server admin**, then **Assistant**. No page and
no file is lost by it. The nightly job deletes no old backup until one of the two is done. Without any `ZETTEL_SECRET_KEY` the command only counts the keys and says
that it has not looked at them, and ends with 0.

**If it names a public link:** its address cannot be copied again, and the link still opens its page for everybody who has the address. The line says why. If the
address does not open with the `ZETTEL_SECRET_KEY` that is set, it was sealed with another one, or it is damaged: put the secret key that the server had when the link
was made into `ZETTEL_SECRET_KEY_BEFORE`. If it is not the one of the link, it is damaged, and no key helps. A new address helps in each case: open the page that the line names, then **Share**, and
give the link a new address there, which ends the old one. Only somebody with full access to that page can do
that, or end the link. The nightly job deletes no old backup until no such link is left. Without any `ZETTEL_SECRET_KEY` the command only counts the
addresses that are sealed, as it does with the keys, and still looks at those that are stored as they are.

**If it says that something is sealed with a key of `ZETTEL_SECRET_KEY_BEFORE`:** nothing is damaged. The server seals it again while it runs. Once it says that nothing is, that variable can go. If it cannot say whether it can go, something opens with no key, and
this server has had a key that is not in there, or there is one in there that it does not know: add the one that is missing if you have it.

**If it says that what the sign-in provider is asked with does not open:** nothing is damaged, and no backup is kept for it. It is used again once its key is there, and each person's next sign-in brings another one.

It does not look at the older versions of pages, and it cannot know about a page that is missing altogether.

## To a new version of Postgres

Small updates, such as from 18.7 to 18.8:

```sh
docker compose pull db
docker compose up --detach --wait
```

A new major version, such as 19, cannot read the files of the one before. Do this only when `compose.yaml` of a new version of Zettel names another
Postgres, because Zettel is tested with that one alone.

**1. Before you get the new `compose.yaml`:**

```sh
docker compose stop zettel
sh scripts/backup.sh backups
```

**2. With the new `compose.yaml`,** and the name of that backup:

```sh
docker compose build
sh scripts/restore.sh backups/zettel-2026-12-26-150700.dump
```

The new version has a volume of its own, and the one of the old version stays. With the old `compose.yaml` you are back where you were. If you forget
step 1, Zettel comes up empty and asks to be set up. Nothing is lost: go back to the old `compose.yaml`, and begin with step 1.

## Without the scripts

This is what they do, for somebody who wants to do it another way. A backup, and reading it back:

```sh
docker compose exec -T db pg_dump --username zettel --format custom zettel > backups/new.dump
docker compose exec -T db pg_restore --file /dev/null < backups/new.dump
```

Both have to end without an error. `pg_dump` can break off without a word, and the first line has thrown away what was in the file before. So give a file its real
name only after the second. Putting it into an empty database `zettel_check`:

```sh
docker compose exec db createdb --username zettel zettel_check
docker compose exec -T db pg_restore --username zettel --dbname zettel_check --no-owner --no-privileges --exit-on-error --single-transaction < backups/new.dump
docker compose run --rm -e DATABASE_URL=postgres://zettel@db:5432/zettel_check zettel migrate
docker compose run --rm -e DATABASE_URL=postgres://zettel@db:5432/zettel_check zettel verify
```

`zettel migrate` brings a backup from an older version up to date, as the start of a server does.
