# Configuration

This is every setting of a Zettel server: what it is for, what it is if you leave it alone, and what the server says when it is wrong. How to
install one is in [install.md](install.md) (Docker) and [kubernetes.md](kubernetes.md).

## What everybody has to set

| Setting                  | What it is                                                                                                            |
| ------------------------ | --------------------------------------------------------------------------------------------------------------------- |
| `DATABASE_URL`           | Where Postgres is, with its password. With Docker Compose you set `POSTGRES_PASSWORD` instead, and the rest is made   |
| `ZETTEL_PUBLIC_URL`      | The address that people have in their browser, such as `https://notes.example.org`                                    |
| `ZETTEL_TRUSTED_PROXIES` | Only if there is a proxy in front, and with HTTPS there is one: its addresses, so that Zettel can tell visitors apart |

Everything else has a value that is right for most.

**With none of them** nothing starts:

- Docker Compose says `required variable POSTGRES_PASSWORD is missing a value`.
- Helm says `ZETTEL_PUBLIC_URL is missing`.
- The server itself says `DATABASE_URL must be set to a Postgres URL`. If it has that one and not `ZETTEL_PUBLIC_URL`, a container says
  `ZETTEL_PUBLIC_URL must be set`. Without a container it starts, takes the address that it listens at for its own, and says so in the log.
- Without `ZETTEL_TRUSTED_PROXIES` everything seems to work. But behind a proxy all people look like one, so somebody who guesses passwords locks
  everybody out for a while.

## How to give a setting

All settings are environment variables, except for [those that a server admin changes while it runs](#what-changes-while-the-server-runs). These rules hold
for all of them:

- The server reads them when it starts, and never again. After a change, start it again.
- An empty one counts as one that is not there.
- With one that it cannot read, the server does not start. The last thing that it says begins with `Error:` and names the variable. This page shows
  what it says, below an example of a wrong value.
- Settings that are on or off can also be `true` or `false`.
- If the name of one is misspelled, the server starts without it. The log says so at each start, for every variable that begins with `ZETTEL_`:

```text
WARN zettel_server::config: ZETTEL_PUBLC_URL is not a setting of Zettel and does nothing. Did you mean ZETTEL_PUBLIC_URL?
```

### With Docker Compose

Settings are lines in the file `.env`, next to `compose.yaml`:

```sh
POSTGRES_PASSWORD=5f0c2b9e7a41d8836e
ZETTEL_PUBLIC_URL=https://notes.example.org
ZETTEL_TRUSTED_PROXIES=172.16.0.0/12
ZETTEL_MEMORY_LIMIT=2g
ZETTEL_OIDC_ISSUER=https://auth.example.org/application/o/zettel/
ZETTEL_OIDC_CLIENT_ID=zettel
ZETTEL_OIDC_CLIENT_SECRET='q7$Rk2#v'
ZETTEL_OIDC_NAME=authentik
```

```sh
docker compose up --detach --wait
```

This starts Zettel again if anything has changed. Put a value into single quotes if it has a `$` or a `#` in it: without them Compose may leave
a part of it out.

`compose.yaml` itself decides `DATABASE_URL`, `ZETTEL_BIND`, `ZETTEL_CACHE_DIR` and `ZETTEL_MEANING_MODEL`, so these four do nothing in `.env`. Some more names are only for `compose.yaml`:

| Name                  | Default          | What it is                                                                                                            |
| --------------------- | ---------------- | --------------------------------------------------------------------------------------------------------------------- |
| `POSTGRES_PASSWORD`   | required         | The password of the database. It counts when the database is made. [Later](install.md#other-settings) it is more work |
| `ZETTEL_LISTEN`       | `127.0.0.1:8080` | Where the machine listens. `0.0.0.0:8080` lets others in                                                              |
| `ZETTEL_MEMORY_LIMIT` | `1g`             | How much memory the server gets. It finds that out by itself, so leave `ZETTEL_MEMORY` alone                          |
| `ZETTEL_IMAGE`        | `zettel:local`   | Which image to run. This one is made from the folder that you are in                                                  |

### With the Helm chart

Settings are below `env` in your values, one line for each. A secret is never written there. It is in a Secret, and the values name that:

```yaml
# my-values.yaml
controllers:
  zettel:
    containers:
      app:
        env:
          ZETTEL_PUBLIC_URL: https://notes.example.org
          ZETTEL_TRUSTED_PROXIES: 10.42.0.0/16
          ZETTEL_MCP: "off"
          ZETTEL_OIDC_ISSUER: https://auth.example.org/application/o/zettel/
          ZETTEL_OIDC_CLIENT_ID:
            valueFrom:
              secretKeyRef:
                name: zettel-oidc
                key: client-id
          ZETTEL_OIDC_CLIENT_SECRET:
            valueFrom:
              secretKeyRef:
                name: zettel-oidc
                key: client-secret
          ZETTEL_OIDC_NAME: authentik
        resources:
          limits:
            memory: 2Gi

ingress:
  app:
    className: traefik
    annotations:
      cert-manager.io/cluster-issuer: letsencrypt
    hosts:
      - host: notes.example.org
        paths:
          - path: /
            pathType: Prefix
            service:
              identifier: app
              port: http
    tls:
      - secretName: zettel-tls
        hosts: [notes.example.org]
```

```sh
kubectl create secret generic zettel-oidc --from-literal=client-id=zettel --from-literal=client-secret='q7$Rk2#v'
```

- YAML makes `true` and `false` out of `on` and `off` without quotes. The server takes both, so the quotes do not matter here. In a Deployment that you
  write yourself Kubernetes wants them.
- `DATABASE_URL` is there already, and reads the Secret `zettel-db-app`: [kubernetes.md](kubernetes.md#2-postgres).
- `helm upgrade` with new values starts the server again. A changed Secret does not. This does: `kubectl rollout restart deployment zettel`.
- `resources.limits.memory` is Kubernetes' own, and the server finds it by itself. `ZETTEL_MEMORY` is not needed.

[values.yaml](../deploy/helm/zettel/values.yaml) names every variable.

### With Flux

The same values, below `values` in a HelmRelease:

```yaml
apiVersion: helm.toolkit.fluxcd.io/v2
kind: HelmRelease
metadata:
  name: zettel
spec:
  interval: 1h
  # A start that changes a large database can take longer than the 5 minutes that Flux waits otherwise.
  timeout: 1h
  chartRef:
    kind: OCIRepository
    name: zettel
  values:
    controllers:
      zettel:
        containers:
          app:
            env:
              ZETTEL_PUBLIC_URL: https://notes.example.org
              ZETTEL_TRUSTED_PROXIES: 10.42.0.0/16
              ZETTEL_OIDC_ISSUER: https://auth.example.org/application/o/zettel/
              ZETTEL_OIDC_CLIENT_ID:
                valueFrom:
                  secretKeyRef:
                    name: zettel-oidc
                    key: client-id
              ZETTEL_OIDC_CLIENT_SECRET:
                valueFrom:
                  secretKeyRef:
                    name: zettel-oidc
                    key: client-secret
              ZETTEL_OIDC_NAME: authentik
    route:
      app:
        hostnames: [notes.example.org]
        parentRefs:
          - name: external
            namespace: gateway
            sectionName: https
        rules:
          - backendRefs:
              - identifier: app
                port: http
            timeouts:
              request: 0s
```

The `OCIRepository` that it names is in [flux-chart.yaml](../deploy/examples/flux-chart.yaml). The two Secrets come from wherever your others do, such as
SOPS or External Secrets.

### Without a container

Set them in whatever starts the program, such as `Environment=` in a unit of systemd. Set [what the image has by itself](#what-the-container-image-sets-by-itself)
too.

## The address, and what is in front of it

### `ZETTEL_PUBLIC_URL`

The address that people have in their browser. Links that Zettel makes begin with it, and it decides which browsers may sign in: whoever comes by another
address mostly cannot.

- **Default:** `http://127.0.0.1:8080`, or whatever `ZETTEL_BIND` says, with `http://` in front. Required if that is every address of the machine, as in
  the image.
- **Values:** `https://` or `http://`, a name or an IP address, and the port if people type one. No path: Zettel needs a name for itself, and cannot
  live below `https://example.org/notes`.
- **Example:** `ZETTEL_PUBLIC_URL=https://notes.example.org`
- **Depends on:** single sign-on needs `https` here.

```console
ZETTEL_PUBLIC_URL=notes.example.org
Error: ZETTEL_PUBLIC_URL is not a URL

Caused by:
    relative URL without a base
```

```console
ZETTEL_PUBLIC_URL=ftp://notes.example.org
Error: ZETTEL_PUBLIC_URL="ftp://notes.example.org" must start with http:// or https://
```

```console
ZETTEL_PUBLIC_URL=https://example.org/notes
Error: ZETTEL_PUBLIC_URL="https://example.org/notes" must be only a scheme, a host and a port
```

```console
ZETTEL_PUBLIC_URL=https://ana:secret@notes.example.org
Error: ZETTEL_PUBLIC_URL must not contain a user name or a password
```

```console
ZETTEL_BIND=0.0.0.0:8080
ZETTEL_PUBLIC_URL=
Error: ZETTEL_PUBLIC_URL must be set to the address that people have in their browser, such as https://notes.example.org. ZETTEL_BIND=0.0.0.0:8080 is every address of this machine, and no link can lead there
```

If it is an address that could be right and is not yours, the server starts. Its answer to a browser that comes by another address, without HTTPS, is
`this request does not come from the address of this server (ZETTEL_PUBLIC_URL)`.

### `ZETTEL_BIND`

Where the program itself listens. It is not what people type.

- **Default:** `127.0.0.1:8080`, which only the same machine can reach.
- **Values:** an IP address and a port. Not a name. `0.0.0.0` is every address of the machine, and `[::]` the same with IPv6.
- **Example:** `ZETTEL_BIND=0.0.0.0:8080`
- **Depends on:** the image sets it to `0.0.0.0:8080`, and you need not change it there. What others can reach is then decided by `ZETTEL_LISTEN` with Compose, and
  by the Service on Kubernetes. If you choose another port, change it in the Service and in the probes too.

```console
ZETTEL_BIND=localhost
Error: ZETTEL_BIND="localhost" is not an IP address with a port, such as 0.0.0.0:8080

Caused by:
    invalid socket address syntax
```

It says the same when the port is missing. If another program has the port already, it says this, after it has looked for the database:

```text
Error: binding 127.0.0.1:8080

Caused by:
    Address already in use (os error 98)
```

### `ZETTEL_TRUSTED_PROXIES`

The proxies in front, whose word Zettel takes for where a request comes from (`X-Forwarded-For`).

- **Default:** none. Every visitor behind a proxy then has the address of the proxy.
- **Values:** ranges of addresses with a comma between them. One single address is a range that ends with `/32`, or `/128` for IPv6.
- **Example:** `ZETTEL_TRUSTED_PROXIES=10.42.0.0/16,192.168.1.2/32`
- **Depends on:** a proxy that sends `X-Forwarded-For`. All of the usual ones do.

Name the proxy and nobody else: whoever is in a range can say that they come from anywhere. With Docker the range is `172.16.0.0/12`. On Kubernetes it is mostly the one
that the cluster gives to pods, and [kubernetes.md](kubernetes.md#with-its-real-address) shows how to find it.

```console
ZETTEL_TRUSTED_PROXIES=10.0.0.1
Error: ZETTEL_TRUSTED_PROXIES: "10.0.0.1" is not a range such as 10.0.0.0/8

Caused by:
    invalid IP address syntax
```

If a proxy is missing here, the log says so once, with the address to add as `peer`:

```text
WARN zettel_server::http::client_ip: ignoring X-Forwarded-For from an address that is not in ZETTEL_TRUSTED_PROXIES peer=10.42.3.17
```

### HTTPS and cookies

Zettel does not speak HTTPS itself. A proxy does, and passes everything on over HTTP. There is no setting for cookies: with `https` in `ZETTEL_PUBLIC_URL` a
browser sends them over HTTPS alone, and to no other name. With `http` it cannot do that, and the log says at each start
`the public URL is plain HTTP, so sign-in cookies can be read on the way`. [install.md](install.md#in-the-home-network-without-https) says what
else is different then.

The proxy has to let WebSockets through, and should set no limit for the size of a request or for its time.

## The database

### `DATABASE_URL`

Where Postgres is, who Zettel is there, and which database it uses.

- **Default:** required.
- **Values:** `postgres://user:password@host:port/database`. It may begin with `postgresql://` as well. The port can be left out if it is 5432.
- **Example:** `DATABASE_URL=postgres://zettel:password@db.example.org:5432/zettel`
- **Depends on:** nothing. With Compose it is made for you. The password can be [in a variable of its own](#variables-that-other-parts-read).

A character that means something in an address has to be written another way in the password: `%23` for `#`, `%2F` for `/`, `%3F` for `?`, `%40` for `@`, `%25` for `%`.

```console
DATABASE_URL=
Error: DATABASE_URL must be set to a Postgres URL, e.g. postgres://user:pass@localhost/zettel
```

```console
DATABASE_URL=mysql://zettel:password@db.example.org/zettel
Error: DATABASE_URL is not a Postgres URL
```

With a `#`, a `/` or a `?` in the password the address ends there:

```console
DATABASE_URL=postgres://zettel:pass#word@db.example.org/zettel
Error: DATABASE_URL is not a Postgres URL. If the password has a /, ? or # in it, write %2F, %3F or %23 instead: the address ends there
```

### What Zettel needs of Postgres

- **Version 18 or newer.** It is tested with 18.
- **A database for itself alone,** and a user who owns it, or may at least make tables in its schema `public`. It makes and changes its tables itself, at each start.
- **A direct connection, or a pooler that keeps sessions apart.** With PgBouncer that is `pool_mode = session`, and with CloudNativePG a `Pooler` with
  `poolMode: session`. With `transaction` it does not start.
- **A network that you trust.** Zettel speaks to Postgres without encryption, so an address that insists on TLS does not work.
- **Up to 29 connections.** Postgres allows 100 unless somebody has changed that. While it waits for its copies on other machines, up to 20 more
  stay open there, until those machines are back.
- **One server.** A second one on the same database waits for half a minute, and stops.
- **If Postgres copies itself to other machines,** Zettel calls something saved once Postgres does. With `synchronous_standby_names` that is when the other machines have it too, and while they
  are away nothing is called saved. People can still read then, and what they type waits in their browser. Without it, what people were told is saved can be lost with the first machine.

### What makes Postgres faster

Zettel says by itself how Postgres is to plan what it is asked (`jit`, `random_page_cost` and `plan_cache_mode`, for its own connections), so there is
nothing to set for that. The rest is up to you:

- **Keep it close.** Zettel asks one thing after the other, a few for a page that somebody opens and a dozen for a change, and most answers take
  Postgres less than half a millisecond. From another data centre, the way there and back is all that people wait for.
- **`shared_buffers`:** Postgres takes 128 MB unless it is told otherwise. [Its manual](https://www.postgresql.org/docs/18/runtime-config-resource.html#GUC-SHARED-BUFFERS)
  advises a quarter of the memory, on a machine with 1 GB or more that is for Postgres alone.
- **`wal_compression = lz4`:** the log that Postgres writes before anything counts as saved gets smaller. It was 40 % less for 2,500 pages that were changed right
  after a checkpoint. That is less to write to the disk, and less to send to the copies on other machines.

Leave `fsync` and `full_page_writes` on, whatever a guide says. They cost time, and without them a machine that loses its power can lose the whole database.

### What it says when Postgres is the reason

An older Postgres:

```text
Error: Zettel needs Postgres 18 or newer, and this server is version 17
```

A pooler that shares sessions:

```text
Error: DATABASE_URL does not lead to Postgres itself, but to a pooler that gives each transaction to another session, such as PgBouncer with `pool_mode = transaction`. Zettel would lose text behind it. Connect to Postgres directly, or set the pooler to `pool_mode = session`
```

An address that insists on TLS, with `sslmode=require`, `verify-ca` or `verify-full`:

```console
DATABASE_URL=postgres://zettel:password@db.example.org:5432/zettel?sslmode=require
Error: sslmode in DATABASE_URL, or PGSSLMODE, asks for TLS, and Zettel can speak to Postgres only without it. If you trust the network in between, take it out or set it to disable
```

Nothing answers at that address. The host or the port is wrong, a firewall is in between, or Postgres is not running. After a power cut Postgres can be there later than Zettel. So the
server tries for 5 minutes before it ends, and says in its log why it waits: at once, and then about every 5 seconds, as `waiting for Postgres: ` with the same words. A command such as
`zettel migrate` tries for some seconds. If a firewall swallows what is sent, there is nothing below the first line:

```text
Error: nothing answers at db.example.org:5432, where DATABASE_URL leads. Is Postgres running there, and can this machine reach it?

Caused by:
    0: error communicating with database: Connection refused (os error 111)
    1: Connection refused (os error 111)
```

Another server still runs on this database, or [`zettel migrate`](#zettel-migrate) is at work in it, as it is for a while when a backup of an older version is put back:

```text
Error: another Zettel server is running on this database, or `zettel migrate` is at work in it. Stop the server first, or wait for `zettel migrate` to end: two servers would overwrite what people type
```

Below `Caused by` there can also be the following. The server waits for the first two in the same way, and the others end it at once:

| It says                                                                                     | which means                                                                                |
| ------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| `failed to lookup address information: Name or service not known`                           | There is no host with this name, as far as this machine knows.                             |
| `this Postgres takes no changes now`                                                        | It is a copy of another one, or was replaced by one. The address has to lead to the first. |
| `password authentication failed for user "zettel"`                                          | The user or the password is wrong.                                                         |
| `database "zettel" does not exist`                                                          | Postgres is there, and the database is not. Make it: Zettel only makes the tables in it.   |
| `permission denied for schema public`                                                       | The user may not make tables. Let it own the database.                                     |
| `migration 20990101000000 was previously applied but is missing in the resolved migrations` | A newer Zettel has changed this database. Update, or put a backup back.                    |

## Who gets in

### The first account

There is no setting for it, and no password to begin with. As long as nobody has made the first account, each start prints a line `Set up Zettel:` with
a link, also if `RUST_LOG` is `off`. Whoever opens it first makes the first account and the first workspace, and is a server admin. Only the link of the last start works.

Everybody else needs an invite from a workspace, or [single sign-on](#single-sign-on).

**Who can let people in.** An invite makes an account for whoever has none, so everybody who can invite lets people into your server:

- owners and admins of a workspace, as members and as guests. Whoever makes a workspace is its owner;
- every member of a workspace who has full access to a page, as a guest of that page. Everybody has that to the pages in their own private space.

`ZETTEL_NEW_WORKSPACES=admins` keeps people from making workspaces of their own, and changes nothing about these.

### `ZETTEL_NEW_WORKSPACES`

Who makes workspaces, besides the server admins.

- **Default:** `anyone`
- **Values:** `anyone`: everybody whom the server admins have let in as more than a guest, up to [a number](#the-limits) for each person. `admins`: only server admins.
- **Example:** `ZETTEL_NEW_WORKSPACES=admins`
- **Depends on:** nothing

An account can make workspaces only if the server admins let it in as more than a guest:

- it is, or was, a member of a workspace that a server admin made, or a rule in `ZETTEL_OIDC_WORKSPACES` made it a member;
- or it came through the sign-in provider by itself, with `ZETTEL_OIDC_NEW_ACCOUNTS=anyone`, and no rule made it only a guest.

An account that came in only through a workspace that somebody else made, or only as a guest, cannot, also after that has ended. Losing a workspace changes nothing about it: somebody whom a
rule with `:follow` takes out again, or who disconnects from the provider, can make workspaces if they could before, and the ones they made stay theirs.

The addresses that `ZETTEL_OIDC_WORKSPACES` and `ZETTEL_OIDC_GROUPS` name are for server admins alone, because everybody in the group would join whatever is there. **Server admin → Workspaces**
lists every workspace with who made it and how much room its files take, and deletes one.

```console
ZETTEL_NEW_WORKSPACES=everyone
Error: ZETTEL_NEW_WORKSPACES="everyone" must be anyone or admins
```

### `ZETTEL_PASSWORD_SIGN_IN`

Whose password signs them in.

- **Default:** `everyone`
- **Values:** `everyone`, or `admins`: only server admins sign in with a password, so that there is a way in while the provider is down. Somebody
  who is an admin only by a group of the provider does not count. The sign-in page then has no form for
  a password: it is at `https://notes.example.org/login?password`.
- **Example:** `ZETTEL_PASSWORD_SIGN_IN=admins`
- **Depends on:** `ZETTEL_OIDC_ISSUER`, without which nobody else could sign in.

When you change it to `admins`, the start signs out everybody else who came in with a password. Look at **Server admin → Single sign-on** before: it lists
who is not connected to the provider yet.

```console
ZETTEL_PASSWORD_SIGN_IN=nobody
Error: ZETTEL_PASSWORD_SIGN_IN="nobody" must be everyone or admins
```

```console
ZETTEL_PASSWORD_SIGN_IN=admins
Error: ZETTEL_PASSWORD_SIGN_IN=admins needs ZETTEL_OIDC_ISSUER: nobody else could sign in
```

### Single sign-on

People can sign in through a provider that speaks OpenID Connect, such as authentik. [authentik.md](authentik.md) goes through it step by step for that one, and
says what it does not do for you. It needs three variables: the issuer, the client id and the secret.

The provider wants to know this address, to send people back to: `https://notes.example.org/api/auth/sso/oidc/callback`, with your own name. If it can tell others
that somebody has signed out ("back-channel logout"), that goes to `https://notes.example.org/api/auth/sso/oidc/logout`.

The server does not ask the provider when it starts. Whether everything fits is on the page **Server admin → Single sign-on**.

Every variable that begins with `ZETTEL_OIDC_` needs the issuer:

```console
ZETTEL_OIDC_NAME=authentik
Error: ZETTEL_OIDC_NAME is set, but ZETTEL_OIDC_ISSUER is not
```

### `ZETTEL_OIDC_ISSUER`

The provider's own name for itself. With it single sign-on is on.

- **Default:** none. People sign in with a password.
- **Values:** an address with `https`, letter by letter as the provider writes it, also the `/` at the end. It is `issuer` in the provider's page that ends
  with `/.well-known/openid-configuration`.
- **Example:** `ZETTEL_OIDC_ISSUER=https://auth.example.org/application/o/zettel/`
- **Depends on:** `ZETTEL_PUBLIC_URL` with `https` (or on `localhost`), `ZETTEL_OIDC_CLIENT_ID` and `ZETTEL_OIDC_CLIENT_SECRET`.

Changing it disconnects everybody, unless you run [`zettel sso-move-issuer`](#zettel-sso-move-issuer).

```console
ZETTEL_OIDC_ISSUER=auth.example.org
Error: ZETTEL_OIDC_ISSUER: the issuer must be an https address without a user name, ? or #
```

```console
ZETTEL_OIDC_ISSUER=https://auth example.org/
Error: ZETTEL_OIDC_ISSUER contains white space
```

```console
ZETTEL_PUBLIC_URL=
Error: ZETTEL_OIDC_ISSUER is set, but ZETTEL_PUBLIC_URL is not. The provider sends people back to it
```

```console
ZETTEL_PUBLIC_URL=http://notes.example.org
Error: ZETTEL_OIDC_ISSUER is set, but ZETTEL_PUBLIC_URL is http://notes.example.org. Single sign-on needs https, because sign-in codes would cross the network unprotected. Put Zettel behind HTTPS, or unset ZETTEL_OIDC_ISSUER.
```

### `ZETTEL_OIDC_CLIENT_ID`

What this server is called at the provider.

- **Default:** required, once there is an issuer.
- **Values:** what the provider shows as "Client ID".
- **Example:** `ZETTEL_OIDC_CLIENT_ID=zettel`
- **Depends on:** `ZETTEL_OIDC_ISSUER`

```console
ZETTEL_OIDC_CLIENT_ID=
Error: ZETTEL_OIDC_ISSUER is set, so ZETTEL_OIDC_CLIENT_ID must be set too
```

A wrong one shows only when somebody signs in: the log then has `invalid_client`.

### `ZETTEL_OIDC_CLIENT_SECRET`

The secret that belongs to the client id.

- **Default:** required, once there is an issuer, or `ZETTEL_OIDC_CLIENT_SECRET_FILE` in its place.
- **Values:** what the provider shows as "Client Secret", without anything around it. One line break at its end does not count. A space there is taken for a part of it.
- **Example:** `ZETTEL_OIDC_CLIENT_SECRET=q7Rk2v`
- **Depends on:** `ZETTEL_OIDC_ISSUER`

```console
ZETTEL_OIDC_CLIENT_SECRET=
Error: ZETTEL_OIDC_ISSUER is set, so ZETTEL_OIDC_CLIENT_SECRET or ZETTEL_OIDC_CLIENT_SECRET_FILE must be set too
```

### `ZETTEL_OIDC_CLIENT_SECRET_FILE`

A file that has the secret in it, for whoever does not want it in a variable.

- **Default:** none
- **Values:** the path of a file. One line break at its end does not count.
- **Example:** `ZETTEL_OIDC_CLIENT_SECRET_FILE=/run/secrets/zettel-oidc`
- **Depends on:** `ZETTEL_OIDC_ISSUER`, and `ZETTEL_OIDC_CLIENT_SECRET` must not be there. The user of the server has to be able to read the file, which in the container is 65532.

```console
ZETTEL_OIDC_CLIENT_SECRET=
ZETTEL_OIDC_CLIENT_SECRET_FILE=/run/secrets/zettel-oidc
Error: ZETTEL_OIDC_CLIENT_SECRET_FILE does not name a file that can be read

Caused by:
    No such file or directory (os error 2)
```

```console
ZETTEL_OIDC_CLIENT_SECRET=q7Rk2v
ZETTEL_OIDC_CLIENT_SECRET_FILE=/run/secrets/zettel-oidc
Error: set ZETTEL_OIDC_CLIENT_SECRET or ZETTEL_OIDC_CLIENT_SECRET_FILE, not both
```

### `ZETTEL_OIDC_NAME`

What the button on the sign-in page calls the provider.

- **Default:** `single sign-on`
- **Values:** up to 40 characters.
- **Example:** `ZETTEL_OIDC_NAME=authentik`
- **Depends on:** `ZETTEL_OIDC_ISSUER`

```console
ZETTEL_OIDC_NAME=the sign-in service of everybody in our house
Error: ZETTEL_OIDC_NAME must be a name of at most 40 characters in one line, such as authentik

Caused by:
    provider name must be at most 40 characters
```

### `ZETTEL_OIDC_SCOPES`

What Zettel asks the provider to tell it about somebody.

- **Default:** `openid profile email`
- **Values:** words with a space between them. `openid` has to be one of them. Some providers tell the groups of a person only with `groups` as well; authentik does
  so by itself.
- **Example:** `ZETTEL_OIDC_SCOPES=openid profile email offline_access`
- **Depends on:** `ZETTEL_OIDC_ISSUER`. `offline_access` does something only with a [`ZETTEL_SECRET_KEY`](#zettel_secret_key).

**With `offline_access` changes at the provider count within minutes,** and not only when somebody signs in the next time. The provider then gives the server a refresh
token with each sign-in, and the server asks with it again every few minutes: whoever leaves a group loses what it gave them, and whoever is deactivated has their account
disabled, with all sessions and API tokens. [authentik.md](authentik.md#6-how-changes-in-authentik-reach-zettel) says what that takes at the provider, and what happens if
it does not answer. Add it only if your provider knows that scope and lets this server have it: some refuse every sign-in that asks for one they do not know. It has to give a
token that outlives the session there, for a day at least, and it must not end what came of a sign-in after a fixed time, however often it is renewed (in Keycloak: no maximum
for offline sessions). Signing out there must not end it either: that is what `offline_access` means. Otherwise nobody can be asked about after that time until they sign in again, and Zettel may take somebody for gone. If the provider says which scopes it granted, `offline_access` has to be among them. A provider that gives none changes nothing, and **Server admin → Single sign-on** says so.

```console
ZETTEL_OIDC_SCOPES=profile email
Error: ZETTEL_OIDC_SCOPES: the scopes must include openid
```

### `ZETTEL_OIDC_NEW_ACCOUNTS`

Who gets an account by signing in through the provider for the first time.

- **Default:** `invited`
- **Values:** `invited`: only somebody who has opened an invite. `anyone`: whoever the provider lets through, so decide there who that is.
- **Example:** `ZETTEL_OIDC_NEW_ACCOUNTS=anyone`
- **Depends on:** `ZETTEL_OIDC_ISSUER`. A new account is in no workspace, unless `ZETTEL_OIDC_WORKSPACES` puts it into one. It can make its own, if
  `ZETTEL_NEW_WORKSPACES` lets it.

```console
ZETTEL_OIDC_NEW_ACCOUNTS=everyone
Error: ZETTEL_OIDC_NEW_ACCOUNTS="everyone" must be invited or anyone
```

### `ZETTEL_OIDC_ADMIN_GROUP`

The group of the provider whose members are server admins, as long as they are signed in through the provider.

- **Default:** none. Admins are made in Zettel alone.
- **Values:** the name of one group, as the provider writes it. Any text can be one, so the server cannot tell you if it is wrong.
- **Example:** `ZETTEL_OIDC_ADMIN_GROUP=zettel-admins`
- **Depends on:** `ZETTEL_OIDC_ISSUER`, and on a provider that tells the groups of a person: `ZETTEL_OIDC_SCOPES`.

### `ZETTEL_OIDC_WORKSPACES`

Which groups of the provider join which workspaces, when somebody signs in through it, and whether they leave again with the group.

- **Default:** none. People join by an invite.
- **Values:** `group=workspace:role`, or `group=workspace:role:follow`, with a comma between several. The workspace is its address, the part after `/w/` in the browser.
  The role is `guest`, `member` or `admin`. The group `*` is everybody. Any other is compared letter by letter.
- **Example:** `ZETTEL_OIDC_WORKSPACES=family=smith-family:member:follow,*=wiki:guest`
- **Depends on:** `ZETTEL_OIDC_ISSUER`, and on a provider that tells the groups of a person: `ZETTEL_OIDC_SCOPES`.

Without `:follow` a rule lets people in who are not in the workspace, and that is all: it removes nobody and changes no role. With it, somebody who is no longer in the
group loses what the rule gave them when they next sign in through the provider, or within minutes with [`offline_access`](#zettel_oidc_scopes), and has the role of the rule for as long as they are in the group. What somebody in the
workspace gave them by hand stays. If the provider names no group of theirs at all, nothing is taken away.
[authentik.md](authentik.md#5-how-to-take-access-away) says how to take somebody out, and why everybody should be in one common group.

```console
ZETTEL_OIDC_WORKSPACES=family=smith-family
Error: ZETTEL_OIDC_WORKSPACES: "family=smith-family" is not group=workspace:admin, :member or :guest, nor one of them with :follow after it
```

```console
ZETTEL_OIDC_WORKSPACES=family=smith-family:member,family=smith-family:admin:follow
Error: ZETTEL_OIDC_WORKSPACES: "family=smith-family:member" and "family=smith-family:admin:follow" are for the same group and workspace, and only one rule can follow a group there
```

If there is no such workspace, nobody joins it, and the log says `a rule for single sign-on names no workspace of this server` when somebody signs in.

### `ZETTEL_OIDC_GROUPS`

Which groups of the provider fill which groups of a workspace. Pages are shared with those.

- **Default:** none. Admins of a workspace put people into its groups.
- **Values:** `group=workspace:group there`, with a comma between several. The second group is written as in the workspace, letter by letter, and has to be there: an admin
  makes it. Several may fill the same one. The group `*` is everybody in the workspace.
- **Example:** `ZETTEL_OIDC_GROUPS=parents=smith-family:Parents,kids=smith-family:Kids`
- **Depends on:** `ZETTEL_OIDC_ISSUER`, and on a provider that tells the groups of a person: `ZETTEL_OIDC_SCOPES`. It lets nobody into the workspace: that takes
  `ZETTEL_OIDC_WORKSPACES`, or an invite.

When somebody signs in through the provider, and every few minutes with [`offline_access`](#zettel_oidc_scopes), a rule puts them into the group, or takes them out again if it had put them in. Whoever was in the group by hand before stays. While there is
such a rule nobody can add somebody to the group by hand, rename it or delete it. [authentik.md](authentik.md#rules-for-groups) has the details.

```console
ZETTEL_OIDC_GROUPS=parents=smith-family
Error: ZETTEL_OIDC_GROUPS: "parents=smith-family" is not group=workspace:the name of a group there
```

If the workspace has no such group, the log says `a rule for single sign-on names no group of that workspace: somebody has to make it` when somebody signs in.

Server admins can also set such rules, and those of `ZETTEL_OIDC_WORKSPACES`, in the browser, without a restart: [authentik.md](authentik.md#rules-without-a-restart). There are at most 200 of them.

### `ZETTEL_OIDC_SESSION_DAYS`

After how many days somebody who signed in through the provider has to do so again.

- **Default:** `7`
- **Values:** a whole number from 1 to 180. Without `offline_access` in `ZETTEL_OIDC_SCOPES`, groups are read only when somebody signs in, so this is also how long somebody keeps what a group gave after leaving it, such as the role of a server admin.
- **Example:** `ZETTEL_OIDC_SESSION_DAYS=30`
- **Depends on:** `ZETTEL_OIDC_ISSUER`

```console
ZETTEL_OIDC_SESSION_DAYS=365
Error: ZETTEL_OIDC_SESSION_DAYS="365" is not a number from 1 to 180
```

### `ZETTEL_OIDC_AUTO_REDIRECT`

Whether the sign-in page goes on to the provider by itself.

- **Default:** `false`
- **Values:** `true` or `false`, or `on` or `off`. With `true` the page itself is still at `https://notes.example.org/login?password`. The [desktop app](desktop.md#sign-in-with-a-provider) shows its button all the same: it opens a browser for a press only.
- **Example:** `ZETTEL_OIDC_AUTO_REDIRECT=true`
- **Depends on:** `ZETTEL_OIDC_ISSUER`

```console
ZETTEL_OIDC_AUTO_REDIRECT=yes
Error: ZETTEL_OIDC_AUTO_REDIRECT="yes" must be on or off, or true or false
```

### `ZETTEL_AI`

Whether this server has anything to do with AI: `off` turns off the [assistant](assistant.md) that answers questions, and closes `/api/mcp` to AI programs such as Claude Code as well.

- **Default:** `on`. For the assistant nothing goes anywhere by itself: a server admin has to connect a provider, a workspace has to switch the assistant on, and each member has to agree and ask. If a server admin has chosen [a model of their own](#a-model-of-your-own) for search, the text of pages and whatever is searched for go there without anybody else being asked.
- **Values:** `on` or `off`, or `true` or `false`. With `off` nothing is sent to a language model whatever is set up, no page goes to a model for search but to the small one of this server, nobody sees the assistant or help with a text, and `ZETTEL_MCP` is off as well, whatever it says: an AI program that asks at `/api/mcp` is told that `ZETTEL_AI` is off. What was set up and asked before is kept, and there again with `on`.
- **Example:** `ZETTEL_AI=off`
- **Depends on:** nothing

```console
ZETTEL_AI=never
Error: ZETTEL_AI="never" must be on or off, or true or false
```

### `ZETTEL_MCP`

Whether AI assistants can connect, at `/api/mcp`. [mcp.md](mcp.md) says what they can do then.

- **Default:** `on`. Nothing connects by itself: somebody has to make an API token for it first.
- **Values:** `on` or `off`, or `true` or `false`. With `off` there is no such address. API tokens go on working for everything else.
- **Example:** `ZETTEL_MCP=off`
- **Depends on:** [`ZETTEL_AI`](#zettel_ai). Where that is off, so is this

```console
ZETTEL_MCP=no
Error: ZETTEL_MCP="no" must be on or off, or true or false
```

## What comes from other sites

A link on a page can become a small preview. For that this server fetches the page behind the link, once, when somebody who may edit asks for it, and keeps a title, a description, the name of the server that answered and a
picture. Whoever reads the page gets those from Zettel, and never meets the other site. And a program that may write on a page, such as an AI assistant or `ztl`, can name the address of a file, which this server then fetches whole and puts on the page, also together with a text that it writes. A video or a map is different: the reader's own browser loads it from the other site, after a press. [embeds.md](embeds.md) describes both.

### `ZETTEL_LINK_PREVIEWS`

Whether this server fetches what links lead to, and files by their address.

- **Default:** `on`, for addresses that begin with `https://`
- **Values:** `on`, `off` or `with-http`. `true` and `false` mean the first two. With `off` nobody can ask for a preview, and nobody is shown one that is stored or given its picture: not a member, not a program with a token, not a visitor of a public link. They are kept, and shown again with `on`. Nor can anybody have a file fetched then: uploading one still works. With `with-http` pages without encryption are fetched too, and whoever is on
  the way can change what comes.
- **Example:** `ZETTEL_LINK_PREVIEWS=off`
- **Depends on:** nothing. The server needs a way out to the internet. It uses no proxy, whatever `HTTPS_PROXY` says.

It only goes to addresses that anybody on the internet can reach, and never into its own network: neither by a number, nor by a name that leads there, nor when another site sends it on. It fetches six at a time, two for one person, and gives up
after some seconds or megabytes. A file may be as large as an upload ([limits.md](limits.md)), has to begin within 15 seconds and then to come as fast as an upload. Its server has to say how large it is or where it ends, unless the address begins with `https://`: otherwise half of it could not be told from all of it. One person can ask for 300 files at once and for one every two seconds after that. Three of them come at a time, the others wait for up to half an hour, and what somebody uploads meanwhile waits for none of them. A site gets to know the address of this server, and that some server of Zettel asks. An admin sees in the API how much was fetched for whom (`GET /api/admin/link-previews`), without the links. Neither are they in the log. If this machine cannot say which of its
own addresses it would connect from, it fetches nothing, because it cannot tell either whether an address is its own, and the log has a warning.

```console
ZETTEL_LINK_PREVIEWS=http
Error: ZETTEL_LINK_PREVIEWS="http" must be on, off or with-http
```

### `ZETTEL_LINK_PREVIEWS_ALLOW`

What this server may fetch although it is not public, for links to services in your own network and files on them.

- **Default:** none
- **Values:** a list with commas. Each entry is one of these:
  - an address or a range of them: `192.168.1.5`, `192.168.0.0/16`, `fd00::/8`. Whatever name leads there is fetched. A range has no bits of a machine in it: `10.0.0.0/8`, never `10.1.2.3/8`.
  - a name of two parts or more: `home.example` is that name and all below it, and `*.home.example` only those below it. There is no star in the middle and none alone.
  - a star before an ending that no name of the internet has: `*.lan`, `*.internal`, `*.local`, `*.home`, `*.corp`, `*.intranet`, `*.localdomain`, `*.test`. Not `*.com`: every name with a public ending would then open your network. Not `*.arpa` either, of which only `*.home.arpa` is for a network of its own. One word, such
    as `nas` or `lan`, is no entry.
  - `every-address`, in small letters: all addresses.
  - any of these with a port behind it: `192.168.1.5:8123`, `*.lan:8096`, `[fd00::5]:8123` for IPv6. An address of IPv6 whose end could be a port, such as `fd00::5:8123`, is written with brackets: `[fd00::5:8123]` is the one address.
- **Example:** `ZETTEL_LINK_PREVIEWS_ALLOW=192.168.0.0/16,*.lan:8096`
- **Depends on:** `ZETTEL_LINK_PREVIEWS`

An entry that is none of these stops the server at its start, with the entry and what a right one looks like. It never starts with half of a list.

**Know what this opens.** Everybody who can write on a page of this server can then have it fetch these addresses, and read what answers there, also of what they could not reach from their own machine: the title, the description and the picture as a preview, and all of it as a file on a page. A guest who may edit one page is enough. For a family that is fine. For a server with strangers on it, it is not. The log says at each start that the list is not empty.

- **Not only links that name such an address.** Any page on the internet, also one of their own with `https`, can send the server on to an address of the list, without encryption too, and can name any picture there as its picture, such as that
  of a camera.
- **A name in the list trusts whoever answers for it.** The name says whose machines these are, and its name servers say where they are: every private address that they give is fetched. List only names whose name servers are yours.
- Each fetch is a plain request (`GET`) that the service sees as one of this server. A service that acts on such a request, or that trusts every machine of its network without a password, does so for them.
- Whoever asks sees whether something came, and how long a machine took that answered. So they can find out which machines of the list answer on a port that the list opens. A machine whose port is shut and an address that
  nobody has look the same to them.
- Whoever asks for a file is also told why none came: that nothing answers there, for example, or what it answered. Whether a name is unknown or leads into a private network is not told apart, so nobody finds out which names your name server knows.
- What is in the list is fetched without encryption as well. For the internet that changes nothing: a public address is fetched as without a list, also with `every-address`, and also where it is written inside an address of IPv6.
- An address of IPv4 that is written as one of IPv6, `::ffff:10.0.0.5`, is `10.0.0.5` to every entry. A range of IPv6, such as `::/0`, opens no address of IPv4.
- A service with a certificate of its own making needs `http://`, or the server has to know the certificate: `SSL_CERT_FILE`.

What stays closed until an entry says otherwise:

- **Every port but 80 and 443.** An entry opens the port that is written behind it and no other: with `192.168.0.0/16` nobody reaches a database on 5432, Docker on 2375, Redis on 6379 or a search engine on 9200, and with
  `192.168.1.5:8123` only that one more. `every-address` is no exception.
- **This machine,** with the port of Zettel itself and whatever else listens on it: `127.0.0.1`, `::1`, `0.0.0.0` and the addresses that the server has itself. A range around it does not open it, nor does `every-address`, nor a name
  that leads there. Only an entry that is exactly that address does, such as `127.0.0.1:8096`. A range with nothing else in it, such as `127.0.0.0/8` or `169.254.0.0/16`, would open nothing, and is no entry.
- **The addresses where clouds give out the credentials of a machine,** in the same way: all of `169.254.0.0/16` and `fe80::/10`, `100.100.100.200`, `168.63.129.16`, `192.0.0.192`, all of `fd00:ec2::/32`, `fd00:42::42` and `fd20:ce::254`, and each
  of them written inside an address of IPv6. If your network reaches IPv4 through a prefix of its own that is not `64:ff9b::/96` or `64:ff9b:1::/48`, put that prefix into `ZETTEL_LINK_PREVIEWS_REFUSE`. That keeps links away from it. The address of a provider of language models is not judged by this list or that one: [the assistant](assistant.md#connect-a-provider) says what holds for it.
- The database is not known to this list by its address. Its port is closed like every other, unless an entry names it.

```console
ZETTEL_LINK_PREVIEWS_ALLOW=192.168.0.0/16,http://nas.lan
Error: ZETTEL_LINK_PREVIEWS_ALLOW: "http://nas.lan" is not an address such as 192.168.1.5, a range such as 192.168.0.0/16, a name such as home.example or *.lan, or the word every-address, each of them with or without a port behind it such as :8123
```

A star before an ending that names of the internet have. `.arpa` is one: whoever holds a range of addresses answers for its names below `in-addr.arpa` and `ip6.arpa`. Write `*.home.arpa`:

```console
ZETTEL_LINK_PREVIEWS_ALLOW=192.168.0.0/16,*.arpa
Error: ZETTEL_LINK_PREVIEWS_ALLOW: "*.arpa" would open the server's network to every name with that ending. A star stands before a name of two parts or more, such as *.home.example, or before an ending that no name of the internet has, such as *.lan
```

A range with the address of one machine in it would open more than it seems to say:

```console
ZETTEL_LINK_PREVIEWS_ALLOW=10.1.2.3/8
Error: ZETTEL_LINK_PREVIEWS_ALLOW: "10.1.2.3/8" is one address with the length of a range: write 10.0.0.0/8 for the range, or 10.1.2.3 for the one address
```

A range that only has addresses in it which open by themselves alone:

```console
ZETTEL_LINK_PREVIEWS_ALLOW=192.168.0.0/16,127.0.0.0/8
Error: ZETTEL_LINK_PREVIEWS_ALLOW: "127.0.0.0/8" opens nothing. An address of this machine, or one where clouds give out the credentials of a machine, is opened only by an entry that is that one address, such as 127.0.0.1:8096
```

An address of IPv6 that looks like another one with a port:

```console
ZETTEL_LINK_PREVIEWS_ALLOW=fd00::5:8123
Error: ZETTEL_LINK_PREVIEWS_ALLOW: "fd00::5:8123" can be read as one address, or as fd00::5 with the port 8123. Write [fd00::5:8123] for the one address, or [fd00::5]:8123 for the port
```

### `ZETTEL_LINK_PREVIEWS_REFUSE`

What this server must not fetch although it is public.

- **Default:** none
- **Values:** ranges or single addresses with commas, written as in the list above, without names and ports. They win over everything that is allowed.
- **Example:** `ZETTEL_LINK_PREVIEWS_REFUSE=198.51.100.0/24,2001:db8:12::/48`
- **Depends on:** `ZETTEL_LINK_PREVIEWS`

Set it if machines in your own network have public addresses, or if your router answers inside at its public address with something that the internet does not get to see. The server finds out by itself about addresses close to its own.

```console
ZETTEL_LINK_PREVIEWS_REFUSE=nas.lan
Error: ZETTEL_LINK_PREVIEWS_REFUSE: "nas.lan" is not a range such as 192.168.0.0/16 or fd00::/8, or one address such as 10.0.0.5
```

### `ZETTEL_EMBEDS`

Whether pages can show videos, maps and the like of YouTube, Vimeo, OpenStreetMap, Loom and Spotify.

- **Default:** `on`. Nothing of these sites is loaded before a reader presses the block that shows it, each time anew. [embeds.md](embeds.md) says what a press tells the other site, and what holds a frame.
- **Values:** `on` or `off`, or `true` or `false`. With `on` the server names to browsers the address of the player or map of each of these sites, and no other page of theirs. With `off` it tells them to show no page of another site inside of its own, and such a block is a link.
- **Example:** `ZETTEL_EMBEDS=off`
- **Depends on:** nothing

```console
ZETTEL_EMBEDS=no
Error: ZETTEL_EMBEDS="no" must be on or off, or true or false
```

## The assistant

Server admins connect a provider of language models in the browser, under **Server admin**, then **Assistant**. [assistant.md](assistant.md) says how, and
what leaves your server then. Here is what the server needs to keep the key of such a provider. The same key seals the addresses of
[public links](#pages-for-everybody), and what the server asks the [sign-in provider](#zettel_oidc_scopes) with.

### `ZETTEL_SECRET_KEY`

What the server seals three things with before it stores them: the keys of providers of language models, the address of each public link, and the refresh token of each person who
signs in through a provider that gives one (`offline_access`). It is not in the database, so a copy of the database, such as a backup, gives nobody these keys, opens no page by a link whose address is
sealed, and asks no provider about anybody.

- **Default:** none. The server keeps no keys then, and stores the address of a public link as it is. The link and copying its address work the same. A provider that asks for no key, such as a model on your own machine, works without it.
- **Values:** 64 hexadecimal digits, which `openssl rand -hex 32` makes
- **Example:** `ZETTEL_SECRET_KEY=7c1f0e5b9d3a48266fb2c4d801e97a5310f8be6d24c79a03e5d1b84f6a90c2e7`
- **Depends on:** nothing. Make one of your own, and keep a copy outside of the backup of the database.

**To change it,** put the old key into [`ZETTEL_SECRET_KEY_BEFORE`](#zettel_secret_key_before) at the same time: nobody notices anything then, and nothing has to be entered again.

With another one and nothing said about the old one, or without any, the server starts, says in its log how much opens with no key, and everything else works. Each connection with a key then says that its key has to be entered again.
Every public link goes on opening its page, because a visitor is found by a checksum of the address, which needs no key. Only an address that was sealed with
the other key cannot be copied any more: the share dialog says so when somebody tries it, and offers a new address, which ends the old one.
What the server asked the sign-in provider with does not open either: it is set aside, and used again once its key is there. Each person's next sign-in brings another one.
[`zettel verify`](#zettel-verify) reads this variable too, and names each connection and each public link whose key or address does not open with it, and counts what the sign-in provider is asked with.

**A key that is set later seals no address that is there already.** Such an address can still be copied, and stays readable in the database and in each new backup.
To have it sealed, open the page, then **Share**, and pick **New address…** in the menu of the link: the new address is sealed, and the old one stops working, so give
the new one to whoever should read the page. [`zettel verify`](#zettel-verify) says how many addresses are stored as they are.

**Whoever has both the database and this key reads every page that has a public link**, as long as that link works, because the two together give its
address. Without a key the database alone is enough for that. So keep the two apart: the key in a secret of its own, never in a dump, and never beside the backups of the database. Without the key nobody gets an
address out of what is sealed. If a key may have got out together with a copy of the database, give each link a new address, or turn public
links off for the workspace and on again, which ends all of its links for good.

```console
ZETTEL_SECRET_KEY=hunter2
Error: ZETTEL_SECRET_KEY must be 64 hexadecimal digits. Make one with `openssl rand -hex 32`
```

### `ZETTEL_SECRET_KEY_FILE`

A file that has the secret key in it, for whoever does not want it in a variable.

- **Default:** none
- **Values:** the path of a file with the 64 digits. A line break at its end does not count.
- **Example:** `ZETTEL_SECRET_KEY_FILE=/run/secrets/zettel-key`
- **Depends on:** `ZETTEL_SECRET_KEY` must not be there. The user of the server has to be able to read the file, which in the container is 65532.

```console
ZETTEL_SECRET_KEY_FILE=/run/secrets/zettel-key
Error: ZETTEL_SECRET_KEY_FILE does not name a file that can be read

Caused by:
    No such file or directory (os error 2)
```

```console
ZETTEL_SECRET_KEY=7c1f0e5b9d3a48266fb2c4d801e97a5310f8be6d24c79a03e5d1b84f6a90c2e7
ZETTEL_SECRET_KEY_FILE=/run/secrets/zettel-key
Error: set ZETTEL_SECRET_KEY or ZETTEL_SECRET_KEY_FILE, not both
```

### `ZETTEL_SECRET_KEY_BEFORE`

The secret key that the server had before, for as long as something in the database is sealed with it. It only opens: whatever is new is sealed with `ZETTEL_SECRET_KEY`.

- **Default:** none
- **Values:** the 64 digits that were in `ZETTEL_SECRET_KEY`. Several keys have a space between them.
- **Example:** `ZETTEL_SECRET_KEY_BEFORE=7c1f0e5b9d3a48266fb2c4d801e97a5310f8be6d24c79a03e5d1b84f6a90c2e7`
- **Depends on:** `ZETTEL_SECRET_KEY`, which has the new key.

**Another secret key,** in three steps:

1. Move the old key to `ZETTEL_SECRET_KEY_BEFORE`, put a new one into `ZETTEL_SECRET_KEY`, and start the server again.
2. Wait for the line `ZETTEL_SECRET_KEY_BEFORE can go` in the log. It takes some seconds, or minutes on a server with a hundred thousand public links.
3. Take `ZETTEL_SECRET_KEY_BEFORE` away, and start the server again when it suits you. The old key opens nothing in the database any more.

Everything works in the meantime. The server opens what the old key has sealed, seals it again with the new one in the background, and goes on where it was if it is stopped or
killed. Each start with the variable says once more that it can go, and so does [`zettel verify`](#zettel-verify), which also counts what is left.
An address of a public link that is stored as it is, because it was made before the server had any key, stays as it is.

**Keep the old key as long as you keep backups from before the change:** what is in them is sealed with it. [backup.md](backup.md#a-backup-from-before-another-secret-key) says how to put one back.

If the key has got out, a new one protects what is sealed from now on, and not what somebody has copied already: enter new keys of the providers, and give the public links new addresses.

```console
ZETTEL_SECRET_KEY_BEFORE=7c1f0e5b9d3a48266fb2c4d801e97a5310f8be6d24c79a03e5d1b84f6a90c2e7
Error: ZETTEL_SECRET_KEY_BEFORE is set, and ZETTEL_SECRET_KEY is not. Put the new key there: what the old one has sealed is sealed again with it
```

```console
ZETTEL_SECRET_KEY=7c1f0e5b9d3a48266fb2c4d801e97a5310f8be6d24c79a03e5d1b84f6a90c2e7
ZETTEL_SECRET_KEY_BEFORE=7c1f0e5b9d3a48266fb2c4d801e97a5310f8be6d24c79a03e5d1b84f6a90c2e7
Error: ZETTEL_SECRET_KEY_BEFORE has the same key as ZETTEL_SECRET_KEY. It is for the one that was there before, and the new one belongs into ZETTEL_SECRET_KEY
```

If something opens with no key, a key that opens nothing stops the start as well, because it can be a typing error. Nothing is changed then:

```text
Error: ZETTEL_SECRET_KEY_BEFORE opens nothing here: either this server has never had that key, or it has sealed nothing with it. Of what is sealed in this database, 3 open with no key that is set. …
```

So does a key that is missing there. Somebody who changes the key a second time, and leaves the first one in this variable instead of the second, reads:

```text
Error: ZETTEL_SECRET_KEY_BEFORE lacks a key that this server has had. Of what is sealed in this database, 3 open with no key that is set. …
```

**If the old key is lost,** leave this variable out. The server starts without it, and what that key has sealed stays as it is, in case you find the key: put it here then. After one such
start a later change of the key works as above, and the log does not say that this variable can go while something could still need the lost key.

### `ZETTEL_SECRET_KEY_BEFORE_FILE`

A file that has the key from before in it, or several, for whoever does not want them in a variable.

- **Default:** none
- **Values:** the path of a file with the 64 digits. Several keys have a space or a line break between them.
- **Example:** `ZETTEL_SECRET_KEY_BEFORE_FILE=/run/secrets/zettel-key-before`
- **Depends on:** `ZETTEL_SECRET_KEY_BEFORE` must not be there. The user of the server has to be able to read the file, which in the container is 65532.

```console
ZETTEL_SECRET_KEY_BEFORE_FILE=/run/secrets/zettel-key-before
Error: ZETTEL_SECRET_KEY_BEFORE_FILE does not name a file that can be read

Caused by:
    No such file or directory (os error 2)
```

## Pages for everybody

### `ZETTEL_PUBLIC_LINKS`

Whether a page can be shared with people who have no account, by a link that only shows it.

- **Default:** `on`. Nothing is public by itself: somebody with full access to a page has to make the link.
- **Values:** `on` or `off`, or `true` or `false`. With `off` nobody makes a link, and those that there are open nothing. They are kept: with `on` they work again.
- **Example:** `ZETTEL_PUBLIC_LINKS=off`
- **Depends on:** `ZETTEL_PUBLIC_URL`, where the links lead: `https://notes.example.org/shared/…`

The admins of a workspace can turn them off for that workspace as well, which ends its links for good. How much people without an account can
take, and how fast they have to take it, is in [limits.md](limits.md#pages-for-everybody).

A page can have several links, [as many as this table says](#what-nobody-can-change), each with a name of its own, with what it shows (the page, or the page and those below it, and of those the [columns and values of databases](tables.md#a-public-link) if somebody has turned that on) and with the day on
which it ends. So each reader, or each place where a link is written, can have one that is ended without the others. The share dialog of the page lists them,
newest first, with when each was last opened. Only somebody with full access to the page, signed in in the browser, sees an address there: no admin of the
workspace without that access, no API token, no AI client and not the assistant. An address can be copied
again at any time, and each time is a line in the audit log of the workspace. A link that an older version of Zettel made can have none to
copy, because that version did not keep it: the link goes on working, and the dialog says so and offers a new address. The list of all links in
the settings of a workspace has their names and pages, and never an address. An admin of the workspace can end any link from there, whatever they may do with its
page, and learns nothing more about a page that they cannot open.

A link ends for good when whoever keeps it has no full access to the page any more: when they leave the workspace, when an admin disables their account, or when a rule of
`ZETTEL_OIDC_WORKSPACES` with `:follow` takes them out. That happens when they next sign in, or within minutes with
[`offline_access`](#zettel_oidc_scopes). Without it, disable the account of somebody who is gone. If the sign-in
provider lets the keeper go, the link does not end but rests: it opens nothing until they are back, or somebody else with full access to the page keeps it. After a
backup is put back, links that were withdrawn since are there again: see [backup.md](backup.md#public-links).

The address of a link is all that somebody needs to read the page. Zettel leaves it out of its own log. The log of a proxy in front may have it: keep that
log to yourself, or have the proxy leave out what comes after `/shared/` and `/api/shared/`. If a proxy asks everybody to sign in before
they get to Zettel, it has to let `/shared/`, `/api/shared/` and `/assets/` through, and `/theme.js`, without which a page starts in the light theme.

```console
ZETTEL_PUBLIC_LINKS=no
Error: ZETTEL_PUBLIC_LINKS="no" must be on or off, or true or false
```

## Memory, files and limits

### `ZETTEL_MEMORY`

How much memory the server may use in all. Open pages get up to half of it.

- **Default:** found at the start: the limit of the container, or else all that the machine has. The log says how much, as `memory that this server may use`.
- **Values:** a whole number with `MiB` or `GiB`, at least `256MiB`. `M`, `MB`, `Mi`, `G`, `GB` and `Gi` mean the same, in small letters as well.
- **Example:** `ZETTEL_MEMORY=2GiB`
- **Depends on:** the limit of the container. More than that is a mistake: the system would end the server. The log says so at the start, as
  `ZETTEL_MEMORY is more than there is for this server`.

In a container leave it alone, and change the limit: `ZETTEL_MEMORY_LIMIT` with Compose, `resources.limits.memory` on Kubernetes. Set it if there is no container and other
programs need some of the memory, such as Postgres on the same machine. 1 GiB is enough for a small team. When there is no room for another page, those that nobody has open
any more are closed first.

```console
ZETTEL_MEMORY=2048
Error: ZETTEL_MEMORY="2048" must be a number with MiB or GiB, such as 2GiB
```

```console
ZETTEL_MEMORY=1.5GiB
Error: ZETTEL_MEMORY="1.5GiB" must begin with a whole number

Caused by:
    invalid digit found in string
```

```console
ZETTEL_MEMORY=100MiB
Error: ZETTEL_MEMORY="100MiB" must be at least 256MiB
```

### Files

Files are in the database. There is no folder for them to set, and a backup of the database has them all. How large one can be, and how much
room a workspace has, are [settings in the database](#the-limits).

### What nobody can change

| What                                                                 | How much |
| -------------------------------------------------------------------- | -------- |
| Blocks on one page                                                   | 20,000   |
| Files on one page                                                    | 2,000    |
| Public links of one page                                             | 20       |
| Connections at once, on the whole server                             | 800      |
| Days until somebody who signed in with a password has to do so again | 180      |

## The search index

### `ZETTEL_CACHE_DIR`

The folder for the search indexes. They have the words of all pages in them, and the server makes them from the database, so they need no backup.

- **Default:** `/tmp/zettel`, or `zettel` in the folder that `TMPDIR` names. The image has `/var/cache/zettel`.
- **Values:** a path that begins with `/`. The server makes the folder if it can.
- **Example:** `ZETTEL_CACHE_DIR=/var/cache/zettel`
- **Depends on:** a folder for this server alone, which belongs to the user of the server, or to root with the right to write there. In the container there has to be a volume at this place.

How much room it takes is in [kubernetes.md](kubernetes.md#the-search-indexes).

```console
ZETTEL_CACHE_DIR=cache
Error: ZETTEL_CACHE_DIR="cache" must begin with a slash
```

If the server cannot use the folder, it starts all the same and keeps the indexes in memory, where they take as much room as on the disk. The log says so once, and why at the end of the
line:

```text
ERROR zettel_server::search::shared: the search indexes live in memory, and are made anew at each start: ZETTEL_CACHE_DIR is no folder that this server can write to place=/data error=/data: Permission denied (os error 13)
```

## Search by meaning

Search finds the words that somebody types. With this it can also know pages that say the same in other words: "calling in sick" and a page about sick leave. A small model on the server
reads every page in the background, and what it makes of them is stored in the database.

**Nothing leaves the server**, unless a server admin has chosen [a model of their own](#a-model-of-your-own). The small model is no provider of language models, and
[`ZETTEL_AI`](#zettel_ai) says nothing about it: it can be on where that is `off`. Everybody can read which of the two it is, and where the text goes, under **Settings**, then **General**.

What it finds is beside what the words find, and never among it: the pages that have the words are the same as without it, in the same order. The quick switcher lists up to five such pages under "Similar pages",
below everything else, once somebody has stopped typing for a moment. The answer of a search has them in `similar`, for programs, for AI clients and for the assistant. Only pages that the person can open are compared, and visitors with a public link find words alone.
A search waits for them half a second at most, beyond what it takes for the words, and `meaning` says why there is nothing similar yet. Of several copies of a page there is one. It is not asked for a search with words in quotes, with a word to leave out, for titles
only or by date: whoever searches like that wants exactly this.

It is on by default where there is a model and enough memory: in the container image, with a limit of 640 MiB or more. A server that is updated to this version reads all pages once, in the
background, and says so in its log. Outside of the image there is no model unless you get it, and then nothing of this happens.

### `ZETTEL_MEANING`

Whether the model reads the pages.

- **Default:** `on` where there is a model and enough memory. Where not, search finds words only. If you write `on` yourself, the log says that as an error
- **Values:** `on` or `off`, or `true` or `false`. With `off` nothing is read, by no model, and what one has made of pages before is kept.
- **Example:** `ZETTEL_MEANING=off`
- **Depends on:** [`ZETTEL_MEANING_MODEL`](#zettel_meaning_model), and [`ZETTEL_MEMORY`](#zettel_memory) of 640 MiB at least. [A model of your own](#a-model-of-your-own) needs neither

```console
ZETTEL_MEANING=never
Error: ZETTEL_MEANING="never" must be on or off, or true or false
```

If the model cannot be used, the server starts all the same, and search finds words as ever. The log says why: as an error if you have set `on`, and as a warning if the image has the model and
you have set nothing. For example:

```text
ERROR zettel_server::meaning::room: ZETTEL_MEANING is on, and this server has too little memory for it: it has 256 MiB, and 640 MiB are needed. Search finds words only, unless an admin of the server has chosen another model
```

It takes 144 MiB for the model, and one part in 32 of `ZETTEL_MEMORY` for what it knows of pages, 16 MiB at least. That is set aside at the start, and the pages that people have open do without
it: with 1 GiB they have 201 MiB in place of 307. If there is no room for all of them, those that nobody looks at are closed first, as ever. How large a page can be stays the same, and so
does the memory for the search index, for imports and for exports.
[limits.md](limits.md#search-by-meaning) says how long the first reading takes and how much room it needs in the database.

### `ZETTEL_MEANING_MODEL`

The folder with the model. The container image has it in `/model`, with its licence, and sets this. In a copy of the sources, `mise run fetch:model` gets it into `models/bekko-embedding-v1-a25m`, 230 MB. The server compares the checksums, and takes no other
model.

- **Default:** none
- **Values:** a path that begins with `/`. The server only reads there.
- **Example:** `ZETTEL_MEANING_MODEL=/opt/zettel/model`
- **Depends on:** nothing

```console
ZETTEL_MEANING_MODEL=model
Error: ZETTEL_MEANING_MODEL="model" must begin with a slash
```

### A model of your own

A server admin can have another model read the pages: one with [Ollama](https://ollama.com) or the like on a machine of your own, or one of a provider. A larger one finds more, and on a machine
with a graphics card it is quicker than the small one here. It is set up on a page and not by a variable.

1. Get a model for embeddings. Those write nothing: they turn a text into numbers. With Ollama: `ollama pull embeddinggemma`.
2. Open **Server admin**, then **Assistant**, and add a connection of the kind that speaks like OpenAI, with the address of that program: `http://192.168.1.20:11434/v1`. No workspace has to use it for the assistant.
   [Which addresses are possible](assistant.md#connect-a-provider) is the same as for that.
3. Open **Server admin**, then **Search by meaning**. Enter the name of the model, and press _Try it_. It gets made-up pages and questions, and nothing of yours.
4. Read what came of it: for how many questions it found the right page, for how many it showed one that has nothing to do with them, whether it knows other languages than English, and how long it takes to read the pages of this server.
5. Press _Use this model…_. You are asked once more, with the address in the question.

**From then on the text of every page goes to that address**, in every workspace, and so does whatever anybody searches for. Nobody else is asked: whoever runs the server decides it alone, for a machine at home as for a provider.
What is never sent: the pages of spaces that are [closed to the assistant](assistant.md#switch-it-on-in-a-workspace), which are all private spaces that their owner has not opened. In those search finds words only, and the list of spaces says so. Guests are told that the text goes to another computer, and not to which.
What people say about a page in comments goes along with it, and no name of anybody that is not in the text.

**While it reads all pages for the first time** the model before it goes on answering, workspace by workspace, until the new one has read all of one. That one knows the pages as they were when you chose the other, and search says that it is not ready yet. If the server starts meanwhile and finds no model in `ZETTEL_MEANING_MODEL`, search finds words only, and what that model has read is kept for the next start.
You can go back to the small one at any time. Then nothing goes to the address from that moment on, what was sent stays there, and the small one reads all pages anew. The same happens by itself if you delete the connection or give it another address.

**If it does not answer**, search finds words as ever. What has changed meanwhile waits and is read when it is back, and the page of the admins says why, and when it was asked last. A program such as Ollama takes a model out of memory after some minutes:
when somebody opens the search, the server has it loaded again, so that it is there by the time that they have typed.

**Another model behind the same name** makes other numbers, and comparing those with what is stored would find nonsense. The server notices it, stops and says so. Get the old one back, or try the new one: then all pages are read by that.

Some models want words in front of every text, such as `search_query: `, and find nonsense without them. The server knows them by the name of the model, for the usual ones and for whatever somebody has made of them, if the name begins as theirs:
nomic-embed-text, embeddinggemma, qwen3-embedding, mxbai-embed-large, bge-m3, other models of BGE, E5 and Arctic Embed. With any other name it tries each of these words and none, takes what finds the most, and tells you which. What the maker of a model says can be entered under _More_.

**The more numbers a model gives for a text, the fewer pages fit into the memory.** If one search could not compare all pages of your server, the trial also asks the model for fewer, 1,024 for example, and you can choose between the two: both show what they found. Not every model can be asked for that.

It needs no memory for a model, so that a server with 128 MiB can have it. The small model is not loaded while another one reads, and the pages that people have open get its memory back. One part in 16 of `ZETTEL_MEMORY` is for what it knows of pages, 16 MiB at least.
[limits.md](limits.md#search-by-meaning) says how many pages that is, and how much room they need in the database. With [`ZETTEL_AI=off`](#zettel_ai) no page goes to another model, whatever was chosen: the small one reads them.

## Logs, and whether it is well

### `RUST_LOG`

How much the server writes into its log.

- **Default:** `info`
- **Values:** `error`, `warn`, `info`, `debug`, `trace` or `off`, each with more in it than the one before, and `off` with nothing. After a comma, a part of the program can
  have a level of its own, such as `zettel_db`, `zettel_server` or `zettel_oidc`.
- **Example:** `RUST_LOG=info,zettel_db=debug`
- **Depends on:** nothing

```console
RUST_LOG=zettel=loud
Error: RUST_LOG="zettel=loud" is not a log filter such as info,zettel_db=debug

Caused by:
    0: error parsing level filter: expected one of "off", "error", "warn", "info", "debug", "trace", or a number 0-5
    1: error parsing level filter: expected one of "off", "error", "warn", "info", "debug", "trace", or a number 0-5
```

```console
RUST_LOG=inof
Error: RUST_LOG="inof": "inof" is neither error, warn, info, debug, trace or off, nor a part of the server. A part has its level after it, such as info,zettel_db=debug
```

The log has colors only at a terminal.

The server adds `rmcp=off`, `html5ever=off`, `markup5ever=off` and `anthropic=off` itself, unless you name one of them, so `RUST_LOG=trace` does not open them. The
first writes several lines for each request of an AI assistant, and the next two a line for each word of the notes that somebody imports.

The last one speaks to providers of language models. To see what it does, name it: `RUST_LOG=info,anthropic=debug` has a line for each request with its address
and its headers, and one for the status of each answer. The key is not in them. `RUST_LOG=info,anthropic=trace` also has every byte that goes to a provider and that comes
back: the questions, the text of pages that the assistant reads, and the key of the connection if the provider repeats it in a refusal. Use it for a short time, and
do not pass such a log on.

The log goes to standard output, so `docker compose logs zettel` and `kubectl logs deployment/zettel` show it.

### Is it well?

For whatever watches over your machines, without signing in:

| Address       | It answers                                                                                                                      |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| `/api/health` | 200 as long as the server runs. `status` is `ok`, or `degraded` if the database does not answer. Restarting would not help then |
| `/api/ready`  | 200 if people can work, also while the database is busy, and 503 while it does not answer or takes no changes                   |
| `/api/info`   | the version, and which build of the app it has                                                                                  |

On Kubernetes, `/api/health` is right for the readiness probe too, and `/api/ready` is for monitoring only: there is one Zettel, so nobody
else could take its requests while the database is away. [kubernetes.md](kubernetes.md#what-the-chart-does) says more.

## What the container image sets by itself

| Name                     | Value                                                          | Why                                                                                                          |
| ------------------------ | -------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| `ZETTEL_BIND`            | `0.0.0.0:8080`                                                 | Otherwise nobody outside of the container could reach the server                                             |
| `ZETTEL_CACHE_DIR`       | `/var/cache/zettel`                                            | The only place that the server writes to                                                                     |
| `ZETTEL_MEANING_MODEL`   | `/model`                                                       | The model behind [search by meaning](#search-by-meaning) is there. With `ZETTEL_MEANING=off` nobody reads it |
| `SSL_CERT_FILE`          | `/etc/ssl/certs/ca-certificates.crt`                           | The certificate authorities that are in the image                                                            |
| `PATH`                   | `/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin` | So that `zettel` is found by its name                                                                        |
| `MALLOC_ARENA_MAX`       | `2`                                                            | Without these two the server keeps memory that it does not use, and the system may end it for that.          |
| `MALLOC_MMAP_THRESHOLD_` | `131072`                                                       | Without a container set both yourself, on Linux                                                              |

The server runs as the user 65532, never as root, and listens on port 8080. There is no shell in the
image: [the commands of `zettel`](#the-commands-of-the-program) are all that can run in it.

## Variables that other parts read

These do not belong to Zettel. The parts that it is made of read them, and some are useful:

| Name               | What it does                                                                                                                                                                                  |
| ------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `PGPASSWORD`       | The password of the database, if there is none in `DATABASE_URL`. Every character can be in it as it is                                                                                       |
| `PGPASSFILE`       | A file with that password, in the format of `.pgpass`, which only the user of the server may read                                                                                             |
| `PGHOST`           | The host, if there is none in `DATABASE_URL`                                                                                                                                                  |
| `PGPORT`           | The port, in the same way                                                                                                                                                                     |
| `PGUSER`           | The user, in the same way                                                                                                                                                                     |
| `PGDATABASE`       | The database, in the same way                                                                                                                                                                 |
| `PGSSLMODE`        | With `require`, `verify-ca` or `verify-full` Zettel does not start: it cannot speak TLS with Postgres                                                                                         |
| `SSL_CERT_FILE`    | A file with the certificate authorities for the sign-in provider and for the providers of language models, in place of the usual ones                                                         |
| `SSL_CERT_DIR`     | Folders with such files                                                                                                                                                                       |
| `HTTPS_PROXY`      | A proxy on the way out, to the sign-in provider. Zettel calls nobody else                                                                                                                     |
| `NO_PROXY`         | The names that need no such proxy                                                                                                                                                             |
| `TMPDIR`           | Where `ZETTEL_CACHE_DIR` is by default                                                                                                                                                        |
| `NO_COLOR`         | With `1` the log has no colors at a terminal either                                                                                                                                           |
| `RTEN_NUM_THREADS` | How many threads the model behind search by meaning gets while it is opened. Where there is a model, and `ZETTEL_MEANING` is not `off`, the server makes it `1` for itself, unless you set it |
| `RUST_BACKTRACE`   | With `1` an error at the start also says where in the program it happened. Leave it out unless somebody asks you for that                                                                     |

`ztl`, the command line for people, has variables of its own: [ztl.md](ztl.md#4-in-scripts).

## What changes while the server runs

These are no variables. Server admins change them, and they count at once.

### Accounts and workspaces

**Server admin**, in the menu of your account, has the pages. For `ztl` sign in with `ztl login --password`: an API token cannot do any of this. Both use the API, which is described at `/api/docs` on your
own server.

| What                                      | In the browser                                                                                                                                   | At first                                     |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------- |
| Who is a server admin                     | **Users**, then _Make server admin…_ or _Remove server admin…_                                                                                   | whoever opened the setup link                |
| Whether an account can be used            | **Users**, then _Disable account…_ or _Enable account…_                                                                                          | it can                                       |
| That an account is deleted                | **Users**, then _Delete account…_. Whoever it is for can do it as well: [what goes and what stays](#deleting-an-account)                         |                                              |
| A new password for somebody               | **Users**, then _Make a reset link…_. It is good for 24 hours                                                                                    | nobody has one                               |
| Another workspace                         | the menu with the workspaces, then _New workspace…_. It is for other people: a topic gets a space                                                | the one that was made with the first account |
| All workspaces                            | **Workspaces**: who made each, its members and how much room its files take. _Delete workspace…_ ends one                                        |                                              |
| What happened                             | **Audit log**                                                                                                                                    | it is kept from the first day                |
| Which language models there are           | **Assistant**. [assistant.md](assistant.md) goes through it                                                                                      | none                                         |
| Whether single sign-on works              | **Single sign-on**. It shows the settings, and only the variables can change those                                                               | off                                          |
| Which groups of the provider give a place | **Single sign-on**, then _New rule…_ under _Rules set here_. [authentik.md](authentik.md#rules-without-a-restart) goes through it                | none                                         |
| Whether the provider sends its people     | **Single sign-on**, then _Turn on_ under _People from …_. [authentik.md](authentik.md#authentik-sends-its-people-by-itself-scim) goes through it | off                                          |

The same with `ztl`:

```sh
ztl admin list-accounts
ztl admin change-account <USER> --change make_admin
ztl admin change-account <USER> --change remove_admin
ztl admin change-account <USER> --change disable
ztl admin change-account <USER> --change enable
ztl admin create-reset-link <USER>
ztl admin account-deletion <USER>
ztl admin delete-account <USER>
ztl workspaces create --name "Family" --slug family
ztl admin list-all-workspaces
ztl admin list-instance-audit
ztl admin sso-overview
```

What belongs to one workspace, such as its members, groups, invites and API tokens, is under **Settings** in that workspace.

### Deleting an account

Everybody can delete their own account: **Your account → Profile → Delete account…**. It takes a sign-in of the last 15 minutes. A server admin can delete any other one
under **Users**. It cannot be undone. To keep somebody out and have the choice later, disable the account instead.

**At once** every session, API token and public link of the account ends, and so does its connection to the sign-in provider. Its name, email address and password are erased, and the
address can have a new account.

| What they leave behind                                                  | What becomes of it                                                                                                                                |
| ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Pages in spaces that others can open, with their history and comments   | They stay, by "Deleted person"                                                                                                                    |
| Private pages                                                           | They are in the trash, and gone for good after 30 days                                                                                            |
| Private pages that they shared with somebody, and the pages above those | They stay. An admin of the workspace takes them over under **Settings → Pages without an owner**                                                  |
| What was kept of the exports that they have imported                    | It goes, as with **Delete** in the list of imports. The pages that were made stay, and an import that is still running ends                       |
| A workspace that nobody else is in                                      | Nobody can open it, and it is gone for good after 30 days. A server admin can delete it before, under **Workspaces**                              |
| A workspace that others are in, without another owner                   | The account cannot be deleted. Somebody else has to be made an owner first: by them, or by an admin of the workspace once the account is disabled |

Within those 30 days an admin of the workspace can take over the private space as well, and bring pages back from its trash. Nothing that somebody can open again goes by itself.

What people wrote stays as it is, also a name that stands in the text of a page or in a comment, or that a line of the audit log tells of a public link that changed hands. Backups that were
made before still have all of it. The only admin of a server cannot be deleted: make somebody else one first.

Somebody whom the sign-in provider still has can get a new, empty account by signing in there again, if [`ZETTEL_OIDC_NEW_ACCOUNTS`](#zettel_oidc_new_accounts) or an invite lets them in. So take them out at
the provider first.

### The limits

They are in the database, in the only row of the table `instance_settings`. There is no page for them yet. [limits.md](limits.md) shows how to change them with Docker.

| Name in the database    | At first               | Least and most  | What it means                                                                                |
| ----------------------- | ---------------------- | --------------- | -------------------------------------------------------------------------------------------- |
| `max_file_bytes`        | `268435456` (256 MiB)  | 1 MiB to 4 GiB  | the largest file that can be put on a page                                                   |
| `workspace_quota_bytes` | `21474836480` (20 GiB) | from 0          | how much room all files of one workspace may take                                            |
| `workspaces_per_person` | `3`                    | from 1          | how many workspaces somebody can have made that are still there. Server admins have no limit |
| `max_import_bytes`      | `8589934592` (8 GiB)   | 1 MiB to 64 GiB | the largest export of Trilium or Zettel that can be uploaded to bring notes in               |

On Kubernetes with CloudNativePG, this allows files of 1 GiB:

```sh
kubectl exec "$(kubectl get cluster zettel-db --output jsonpath='{.status.currentPrimary}')" --container postgres -- psql --dbname zettel --command 'UPDATE instance_settings SET max_file_bytes = 1024 * 1024 * 1024'
```

## The commands of the program

The server's own program, `zettel`, starts the server when it is called without anything. With one of these words it does something else, and ends. The
simplest way is to run it where the server is, because it needs some of the same variables: `migrate` only `DATABASE_URL`, `verify` that and the secret key of the server if it has one, `health` only `ZETTEL_BIND`, and the other
two all of them.

```sh
docker compose exec zettel zettel reset-link ana@example.org
kubectl exec deployment/zettel -- zettel reset-link ana@example.org
```

If the server is stopped, `docker compose run --rm zettel` with the rest of the line does the same. `zettel --help` lists the commands. With anything that it does not know, it says:

```console
zettel start
Error: usage: zettel, to start the server, or zettel reset-link <email>, or zettel sso-move-issuer <old> <new>, or zettel verify, or zettel migrate, or zettel health, or zettel --version
```

### `zettel reset-link`

Prints a link to choose a new password with, for any account: mostly for a server admin who is locked out. It is good for 24 hours, and the server can go on running.

```sh
docker compose exec zettel zettel reset-link ana@example.org
```

If there is nobody with this address, it says `Error: no such account`.

This one and the next do not change a database that is of another version of Zettel, because its server may still be running. They say:

```text
Error: this database is of an older version of Zettel. If a server of that version is still running, use its own `zettel`. If none is, `zettel migrate` brings the database up to date, as the start of a server does
```

### `zettel sso-move-issuer`

Keeps people connected to a sign-in provider whose address has changed. First set `ZETTEL_OIDC_ISSUER` to the new address. Then give it the old one and the new one, letter by letter as they
were and are in the settings:

```sh
docker compose stop zettel
docker compose run --rm zettel sso-move-issuer https://old.example.org/application/o/zettel/ https://auth.example.org/application/o/zettel/
docker compose up --detach --wait
```

It says how many accounts it has moved: `Accounts moved to https://auth.example.org/application/o/zettel/: 12`. Everybody stays signed in, and what the provider
[sends by itself](authentik.md#authentik-sends-its-people-by-itself-scim) goes on with the same secret.

**On Kubernetes** a Job does it while Zettel is stopped. Write your own addresses into the command, and put the new `ZETTEL_OIDC_ISSUER` into your values before you begin:

```sh
kubectl scale deployment zettel --replicas 0 && \
  kubectl wait --for delete pod --selector app.kubernetes.io/name=zettel --timeout 1m && \
  sed -e "s|OLD_ISSUER|https://old.example.org/application/o/zettel/|" -e "s|NEW_ISSUER|https://auth.example.org/application/o/zettel/|" \
    -e "s|: PUBLIC_URL|: https://notes.example.org|" \
    -e "s|ZETTEL_IMAGE|$(kubectl get deployment zettel --output jsonpath='{.spec.template.spec.containers[0].image}')|" \
    deploy/examples/move-issuer-job.yaml | kubectl create --filename - && \
  kubectl wait --for condition=Complete job/zettel-move-issuer --timeout 5m && \
  kubectl logs job/zettel-move-issuer && kubectl delete job zettel-move-issuer && \
  helm upgrade zettel oci://ghcr.io/zettelorg/charts/zettel --devel --values my-values.yaml && \
  kubectl scale deployment zettel --replicas 1
```

Each step begins only if the one before it worked. If the Job fails, the command ends after 5 minutes, and Zettel stays stopped. This says why, and takes the Job away. Then go on
from `sed`:

```sh
kubectl logs job/zettel-move-issuer
kubectl delete job zettel-move-issuer
```

**The order matters.** A server that starts with the new address first takes it for another provider, and signs out everybody who came from the old one. The command still moves the accounts
after that, and the provider's secret and list, as long as no admin has made a new secret and nobody has connected their account again under the new address.

If it says `nobody is connected under`, the old address is not written as it was. Mostly the `/` at the end is missing.

### `zettel verify`

Opens every page and reads every file, and says what is damaged. With the [`ZETTEL_SECRET_KEY`](#zettel_secret_key) of the server it also tries to open the key of
every connection to a provider of language models and the address of every public link that is sealed, and prints nothing of a key or an address. It changes
nothing, and people can go on working. With a [`ZETTEL_SECRET_KEY_BEFORE`](#zettel_secret_key_before) it says how much is still sealed with that key, and when it can go.
[backup.md](backup.md#is-everything-whole) says what to do with what it says.

```sh
docker compose run --rm zettel verify
docker compose run --rm zettel verify --workspace family
```

It ends with 0 if all is well, with 1 if something is damaged, and with 2 if it could not look.

### `zettel migrate`

Brings the database up to date, as each start of the server does, and does not start one. It is for a backup of an older version, before `zettel verify` looks at it. An update
does not need it: the new version does the same when it starts.

```sh
docker compose run --rm -e DATABASE_URL=postgres://zettel@db:5432/zettel_check zettel migrate
```

It says `The database is up to date.` In a database that was up to date already it changes nothing at all, so a backup that you have brought there to look at is still the backup.

It changes nothing in the database of a server that runs. A server holds a lock for as long as it runs. This command asks for the same lock before it does anything, and has it
for as long as it works, so two of them do not work in one database at once either. It waits up to 30 seconds for a server that is stopping, or for another `zettel migrate` to
end. If that one goes on, it ends with 1, the database is as it was, and it says:

```text
Error: a Zettel server is running on this database, or another `zettel migrate` is at work in it, and the tables must not change under either. Stop the server first, or wait for the other one to end. An update needs no more than that: the new version brings the database up to date when it starts
```

A database of a newer version of Zettel it leaves as it is, and says:

```text
Error: this database is of a newer version of Zettel than this program. Use the `zettel` of that version
```

### `zettel health`

Asks the server on the same machine whether it answers. It says nothing and ends with 0 if so, and with 1 if not. `compose.yaml` uses it.

```sh
docker compose exec zettel zettel health
```

### `zettel --version`

Says which version this is, such as `zettel 1.4.0`, and needs no setting.

```sh
docker compose exec zettel zettel --version
```
