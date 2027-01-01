# Run Zettel at home

This is for one machine with Docker: a small server, a NAS, or an old laptop. For Kubernetes see [kubernetes.md](kubernetes.md). Zettel needs its own program and one
Postgres database. The file `compose.yaml` starts both.

You need Docker Engine 25 or newer with Compose 2.24 or newer. These two commands show what you have:

```sh
docker version --format '{{.Server.Version}}'
docker compose version --short
```

The server takes up to 1 GiB of memory and the database up to 1 GiB more. Both use much less for a family.

## Start it

Get this repository onto the machine and go into its folder. All commands here are meant for that folder, and work in `bash` and in
`fish`.

If you sit at another machine than the one that Zettel runs on, such as with a NAS, read [Who can reach it](#who-can-reach-it) first, and use that
address in step 1.

**1. Write the two settings that have to be there into a file `.env`:**

```sh
test -e .env || printf 'POSTGRES_PASSWORD=%s\nZETTEL_PUBLIC_URL=%s\n' "$(openssl rand -hex 24)" http://localhost:8080 > .env
chmod 600 .env
```

`ZETTEL_PUBLIC_URL` is the address that people type into their browser. `http://localhost:8080` works only on the machine
itself, and is good for a first look. [Below](#who-can-reach-it) is what to write so that others can reach it.

You never have to type the password yourself. It is stored in the database when that is made for the first time, so it cannot
[be changed](#other-settings) in the file alone.

**2. Start it:**

```sh
docker compose up --detach --wait
```

The first time this also makes the program from the source code, which takes several
minutes. The command ends when Zettel is ready.

**3. Get the setup link:**

```sh
docker compose logs zettel | grep "Set up Zettel" | tail -n 1
```

It prints a line that ends with an address such as `http://localhost:8080/setup#93d1a6…`. Open that address. Whoever opens it first makes the
first account and the first workspace, and is the admin of the server. After that the link is of no use, and there is no new
one. Until then every start prints a new link, also after you have changed the address, and only the last one works.

You invite everybody else from inside Zettel, under **Settings → Members**. They come into that workspace: a workspace is a group of people and their
pages. To keep topics apart you need no second one. Make a space, from the menu of **Spaces** in the sidebar.

## Who can reach it

Out of the box only the machine itself can. There are two ways to let others in.

`ZETTEL_PUBLIC_URL` always has to be exactly what people have in the address bar: `http` or `https`, the name, and the port if there
is one. Whoever comes by another address, such as the IP address instead of the name, gets links that lead to the wrong place, and
without HTTPS cannot sign in.

### With HTTPS (recommended)

A proxy in front of Zettel answers at a name of yours and gets the certificate by itself. You need a name that leads to your
machine, and the ports 80 and 443 have to be open from the internet. In these examples the name is `notes.example.org`.

First set the address in `.env`, and let Zettel believe what the proxy says about where a request comes from. Otherwise all
people look like one to it, and somebody who guesses passwords locks everybody out for a while.

```sh
sed -i '/^ZETTEL_PUBLIC_URL=/d' .env
echo ZETTEL_PUBLIC_URL=https://notes.example.org >> .env
echo ZETTEL_TRUSTED_PROXIES=172.16.0.0/12 >> .env
```

`172.16.0.0/12` has the addresses that Docker gives to containers. Leave `ZETTEL_LISTEN` alone, so that nobody can go
around the proxy.

Then add the proxy in a new file `compose.override.yaml`. Compose reads it by itself.

**Caddy:**

```yaml
services:
  caddy:
    image: caddy:2-alpine
    restart: unless-stopped
    command: caddy reverse-proxy --from notes.example.org --to zettel:8080
    ports: ["80:80", "443:443"]
    volumes: ["caddy:/data"]

volumes:
  caddy:
```

**Or Traefik:**

```yaml
services:
  zettel:
    labels:
      traefik.enable: "true"
      traefik.http.routers.zettel.rule: Host(`notes.example.org`)
      traefik.http.routers.zettel.entrypoints: https
      traefik.http.routers.zettel.tls.certresolver: letsencrypt
      traefik.http.services.zettel.loadbalancer.server.port: "8080"

  traefik:
    image: traefik:v3
    restart: unless-stopped
    command:
      - --providers.docker.exposedbydefault=false
      - --entrypoints.http.address=:80
      - --entrypoints.http.http.redirections.entrypoint.to=https
      - --entrypoints.https.address=:443
      # Traefik would end an upload after a minute. Zettel ends one that stands still.
      - --entrypoints.https.transport.respondingtimeouts.readtimeout=0
      - --certificatesresolvers.letsencrypt.acme.tlschallenge=true
      - --certificatesresolvers.letsencrypt.acme.storage=/data/acme.json
    ports: ["80:80", "443:443"]
    volumes: ["traefik:/data", "/var/run/docker.sock:/var/run/docker.sock:ro"]

volumes:
  traefik:
```

Start it all:

```sh
docker compose up --detach --wait
```

If you have a proxy already, it needs nothing special: pass everything on to port 8080, WebSockets included, and set no limit for the
size of a request or for its time. If it runs on another machine, `ZETTEL_LISTEN=0.0.0.0:8080` lets it in, and `ZETTEL_TRUSTED_PROXIES` has
to name that machine, such as `192.168.1.2/32`.

### In the home network, without HTTPS

This needs no name and no certificate. Say your machine has the address `192.168.1.5`:

```sh
sed -i '/^ZETTEL_PUBLIC_URL=/d' .env
echo ZETTEL_PUBLIC_URL=http://192.168.1.5:8080 >> .env
echo ZETTEL_LISTEN=0.0.0.0:8080 >> .env
docker compose up --detach --wait
```

Everybody in the network can open `http://192.168.1.5:8080` then. A firewall on the machine, such as `ufw`, does not keep
them out, because Docker goes around it.

It costs you this:

- **Whoever can listen in on the network can read everything**, passwords and pages included. Never do this across the internet, or
  in a network with people you do not trust. Zettel says so in its log at each start.
- **The browser says "Not secure"** next to the address.
- **Buttons that copy something cannot copy.** Most of them select the text instead and tell you which keys to press. "Copy link"
  in the page tree only says that it did not work.
- **Single sign-on does not work.** It needs HTTPS.
- **Zettel cannot be installed as an app.** Browsers offer that only at an address with `https://`.
- **`ztl`, the command line, wants `--insecure-http`** when you sign in with it.

Everything else is the same, also writing together.

## As an app on a phone or a computer

Zettel can be installed from the browser. It then has an icon of its own and opens in a window of its own, without the address bar,
where you were last. The window has its own Back and Forward, at the top left or, on a phone, at the top of the sidebar. A link
to another site opens in the browser. A link to a page of Zettel that somebody sends you opens in the installed app where the
system does that, as Android does. On an iPhone it opens in Safari.

- **Android:** open Zettel in Chrome, then the menu, then "Add to Home screen" and "Install".
- **iPhone and iPad:** open Zettel in Safari, then the Share menu, then "Add to Home Screen".
- **A computer with Chrome or Edge:** the address bar shows a button to install, and the menu has "Install" too.
- **A Mac with Safari:** the File menu, then "Add to Dock".

Zettel says the same for the browser you are in under your name at the top right, **Profile → Install Zettel**, with a button where
the browser lets Zettel ask.

It is still the same Zettel, and **it needs a connection**: nothing is kept on the device to read without one. If the connection
goes while Zettel is open, it says so and keeps what you type until it is back. If there is none when you open it, you see what
the phone or the browser says about that. There is nothing to update either: the window always shows what the server has. On an
iPhone the installed app may ask you to sign in once more, because it does not share that with Safari. Removing it from the device
removes nothing from the server.

For whoever runs the server:

- **It needs HTTPS**, as above. Only on the machine itself, at `http://localhost:8080`, does a browser install without it.
- **It is installed for one address.** If `ZETTEL_PUBLIC_URL` changes, people install it again from the new one.
- **A proxy that asks for a sign-in of its own** has to let `/manifest.webmanifest` and the icons beside it through without one:
  `/icon.svg`, `/icon-192.png`, `/icon-512.png`, `/icon-maskable-512.png` and `/apple-touch-icon.png`. A browser asks for these
  without the cookies of the person.

## Stop and start

```sh
docker compose stop      # stops both, and nothing is lost
docker compose start     # starts them again
docker compose restart zettel
docker compose ps        # is it running, and is it healthy?
docker compose logs --since 1h zettel
```

When Docker starts together with the machine, so does Zettel, unless you have stopped it. People can leave their pages open meanwhile: the
browser keeps what they type and sends it when the server is back.

`docker compose down` takes the containers away and keeps your notes. **`docker compose down --volumes` deletes all notes and
files for good.**

## Update

**1. Make a backup.** An update can change the database, and then this backup is the only way back.

```sh
sh scripts/backup.sh backups
```

**2. Keep the program that you have**, under a second name:

```sh
docker tag zettel:local zettel:before
```

**3. Get the new version** of this repository, for example with `git pull`. Then:

```sh
docker compose up --detach --wait --build
```

The old one runs on while the new one is made. After that Zettel is away for a few seconds. Open pages come back by themselves,
and offer to reload if there is a new app: until then they go on with the one that they have.

Only one server changes a database: a new one waits until the old one has stopped, and so does `zettel migrate`. This line stops the old one first, so there is nothing for you to do.
If you start a second server by hand, know of one case: an old server whose connection to Postgres broke at that very moment has lost its place without knowing it. It finds out
within some seconds and stops. Until then it saves no text of a page any more, but another request that it still answers, such as a new tag, meets the tables of the new version: it
can fail, or be stored as the old version would store it.

### Back to the version before

```sh
docker tag zettel:before zettel:local
docker compose up --detach --wait
```

If that works, you are done, and nothing is lost. If the update had changed the database, the old version refuses to start. The
log then says `previously applied but is missing`:

```sh
docker compose logs --tail 20 zettel
```

In that case put the backup from step 1 back, as [backup.md](backup.md#put-a-backup-back) says. What was written since
the update is not in it.

**Back to 0.2.2 or an older version from a later one:** the later one keeps the text of a page in a newer form from the first time that somebody
opens the page, whatever is on the page. A page that is made with its text is in that form from the start, opened or not: every copy of a
page, and every page of an import. The older version cannot read that form. It shows each of those pages as damaged and changes nothing of
their text. Nothing is lost, and nothing is wrong with them: update again, and the later version reads all of them as before. Do not recover
such a page on the older version, which would put an older text in its place.

## Other settings

Every setting is in [configuration.md](configuration.md), with what it is for and what it is if you leave it alone. It goes into `.env`. Start Zettel again
afterwards:

```sh
docker compose up --detach --wait
```

**Memory.** The server finds out by itself how much its container may use, and stays below that. 1 GiB is enough for a small team. With
less than 640 MiB there is no [search by meaning](configuration.md#search-by-meaning), which is on otherwise, and reads all pages once after the first start. This gives
it 2 GiB:

```sh
echo ZETTEL_MEMORY_LIMIT=2g >> .env
docker compose up --detach --wait
```

**Another database password.** Put it into `.env`, then tell the database, with the same one in the place of `new`, and start Zettel again:

```sh
docker compose exec db psql --username zettel --command "ALTER USER zettel PASSWORD 'new'"
docker compose up --detach --wait
```

This also helps if the password in the file is lost.

The largest file, the room for files, and how many workspaces one person makes are in [limits.md](limits.md).

## When the disk is full

Uploads fail with "Something went wrong on the server", and text is "Not saved yet: the server cannot store changes". Browsers keep what people have typed, as
long as nobody closes the tab. What was saved before is not harmed. `docker compose ps` still calls everything healthy, and `backup.sh` mostly cannot make a
backup.

Make room, and Zettel goes on by itself. This shows what Docker uses, and the second command deletes what is left over from making images. That is no notes, but
the next update takes longer:

```sh
docker system df
docker builder prune --force
```

## What the containers may do

Not much. Neither runs as root, neither can write anywhere but to the database's volume and to temporary files in memory, and neither has
any special rights on the machine. Only Zettel's port is open. The database can be reached by nothing but the containers of
this folder.

## Without Docker

`mise run build` makes one program, `target/release/zettel`. Give it a Postgres 18 with a database of its own, and the variables
from [configuration.md](configuration.md). Two things that the container has by itself you have to set yourself:

```sh
export MALLOC_ARENA_MAX=2
export MALLOC_MMAP_THRESHOLD_=131072
```

Without them, on Linux, the server keeps memory that it does not use any more, and the system may end it although it stays below its own
limit. If Postgres is on the same machine, also say with `ZETTEL_MEMORY` how much of the memory is for Zettel.

Between Zettel and Postgres there can be no pooler that shares sessions. PgBouncer with `pool_mode = transaction` is one, and
Zettel does not start behind it.
