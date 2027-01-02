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

## Search by meaning

Unless [`ZETTEL_MEANING`](configuration.md#zettel_meaning) is `off`, and where there is a model, as in the container image:

- Of each page the first 64 pieces are read, about 55,000 characters, and then what people say about it, the newest first, as far as there is room among the 64. Words are found
  in all of a page as ever.
- A page is read when nobody has changed it for a minute, or every ten minutes while somebody writes without a pause. Only the pieces that changed are computed.
- The first reading takes about half an hour for 10,000 pages of three pieces each, on one core. The last edited pages come first, and people can work meanwhile. On a machine with fewer
  than four cores it takes twice as long, because the server rests in between.
- One search compares as many pages as there is memory for, the last edited first: about 15,000 such pages on a server with 1 GiB, and 65,000 with 4 GiB
  ([`ZETTEL_MEMORY`](configuration.md#zettel_memory)). If somebody can read more than that, their older pages are found by their words alone, and the answer of the search says so.
- It takes about 16 MB in the database for 10,000 such pages, and about 13 MB more in each backup.

With [a model of your own](configuration.md#a-model-of-your-own) it depends on how many numbers that gives for a piece. The small one gives 384. These are estimates for pages of three pieces:

| Numbers | For example                                | In the database, for 10,000 pages | Pages that one search compares, with 1 GiB |
| ------- | ------------------------------------------ | --------------------------------- | ------------------------------------------ |
| 768     | embeddinggemma, nomic-embed-text           | 31 MB                             | 18,000                                     |
| 1,024   | bge-m3, mxbai-embed-large, qwen3-embedding | 41 MB                             | 14,000                                     |
| 2,560   | qwen3-embedding:4b                         | 103 MB                            | 6,000                                      |

While one model is exchanged for another, the database has the numbers of both. A model can give 32 to 4,096 numbers. On four cores without a graphics card, Ollama has read between 5 and 22 pieces in a second, so 10,000 pages
take it between half an hour and two hours. The page where you choose it says how long it takes on yours.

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

## Notifications

Each person has an [inbox](comments.md#the-inbox) in each workspace, with what they were told of comments and of mentions in the text of pages.

- It keeps the newest 500 notifications, read or not, and none for longer than 180 days. What is older goes within an hour.
- Of one writer it holds the newest 100 and never more. So somebody who writes much cannot push out what everybody else told a
  person: at most 100 of those go, and only from an inbox that is full.
- "All as read" marks a notification and every older one. A notification of a page that was closed to somebody while they looked,
  and is open to them again when the mark arrives, is marked with the rest.

## The assistant

How much of a language model one person and one workspace may use in a day is set at its connection ([assistant.md](assistant.md)). Beside that:

- One question at a time for each person in a workspace, of up to 8,000 characters. The server answers 32 at a time, and the others wait for their turn.
- For one question the model looks things up at most ten times, gets something of at most 300 pages, and has twelve minutes in all.
- Each person can keep 500 conversations in a workspace. Nobody deletes them but they themselves, and they go when that person leaves.

## Bringing notes in

`max_import_bytes` in the same row is the largest export that can be uploaded for an import: 8 GiB at first, changed in the same way.

An import takes its memory from what is free, so that people who type come first. That has two sides. In a very large collection on a server with
1 GiB, a long note can come as a file instead of a page: the report says so before anything is made, and more memory helps. And while people read
large pages all the time, an import that needs nearly all of that memory may not get on until they stop: smaller ones do.

**Whatever Zettel exports, it imports**, if the file is no larger than `max_import_bytes`, also what the releases before this one wrote, with a page of any size and however often it says the
same. What an export of Zettel may hold beside that is bounded by memory alone: about 1 KiB for each page and 200 bytes for each file, from the same share as
above, so some 300,000 pages want a server with a few GiB. If there is less, the report says `too_large`, and one space at a time fits. A file on a page can be as large as this
server takes any other: a larger one is left out, and the report says so. [import.md](import.md) says what comes along.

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
Zettel looks whenever it has waited a minute for them in all, and closes the connection if less than that has gone through. Of people who are
signed in this holds only while they take an [export](#exports).

- A page counts by itself. On a line of 128 kbit/s or more, a page of any size arrives. On a slower one it arrives only if it is through
  within the first minute: about 500 KiB at 64 kbit/s. Pages are compressed on their way, so that is a long page.
- Files count together, all that one address takes at the same time, because a browser fetches several pictures at once and each of them has
  a part of the line. Below 128 kbit/s a file arrives only if it is through within a minute.

**Behind a proxy** the address is the one that the proxy names, so without [`ZETTEL_TRUSTED_PROXIES`](configuration.md#zettel_trusted_proxies)
all visitors are one address and share the part of one. A proxy that takes a whole answer at once and passes it on at the pace of its reader, as
nginx does unless it is told otherwise, is a fast reader for Zettel: then the proxy keeps what is not read.

None of this stops somebody with many addresses. Sixteen IPv4 addresses, or eight /48, that ask all the time and take nothing fill the room for
pages, and other visitors are refused meanwhile. People who are signed in notice nothing. `ZETTEL_PUBLIC_LINKS=off` ends it.

## Exports

An export is written while it is sent, one page, one thread of comments and one piece of a file at a time, so its size is not a limit. What an export keeps
until its end is a line for each page: where the page is in the archive, and its two entries in the directory of the ZIP, which is
written last. That is about 350 bytes a page with a title of 15 letters, and twice the title more for a longer one.

| Pages   | Kept until the end |
| ------- | ------------------ |
| 10,000  | 3.5 MB             |
| 100,000 | 35 MB              |
| 500,000 | 175 MB             |

A sixteenth of the server's memory ([`ZETTEL_MEMORY`](configuration.md#zettel_memory)) is for that, for all exports together, and at
least 16 MiB. So a server with 1 GiB has 64 MiB, which is one export of about 190,000 pages, and a workspace of 500,000 pages needs
a server with about 2.7 GiB. The pages are counted while the tree is read, before the first byte is sent:

- An export that would keep more than all of it is refused with the status 409 and the words `this server has not enough memory to
  export so many pages at once: export a space or a page, or give the server more memory`. A space or a page with what is below it
  is a smaller export, and so is the same workspace for somebody who can open less of it.
- Four exports run at a time, and they share that memory: four of 500,000 pages each need four times as much, about 10.5 GiB for the
  server. An export that does not fit beside the others waits five seconds for them, and is then told with the status 429 to come
  back. It is never started with memory that is not there.
- One export runs at a time for an account, and two more of its own wait. Twelve wait on a server. Whoever waits longer than ten
  seconds is told to come back, too.

**A least speed and a longest time.** A server has four turns, so nobody keeps one for as long as they like. Whoever takes an export
has to take 16 KiB a second, as a visitor has to for a page: Zettel looks whenever it has waited a minute for them in all, and closes
the connection if less than that has gone through. And an export may take twelve hours, which is about 675 MiB at the least speed
and 10 GiB on a line of 2 Mbit/s: an export of N GiB needs about N times 24 KiB a second to fit, so 48 KiB a second for 2 GiB.
Either way the answer breaks off, and the turn is free for the next one. What has arrived is no archive: it has no directory and no
`zettel/export.json` at its end, so no program opens it. A person sees that the download failed in the browser, which says no more
than that, and `ztl export` says `what the server sent is not a whole archive` and keeps no file. Only the log of the server has
the reason: `an export ended early`, and for the longest time `an export may take twelve hours, and this one took longer`. A space
or a page is a smaller export. A proxy that takes the answer faster than its reader does is the reader for Zettel, as for visitors.

A file in an export is as large as a file may be anyway. A page whose Markdown would be too large is in the archive with its
blocks, and `Left out.txt` says so.
