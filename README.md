# Zettel

A notes app that you host yourself, for a family, a group of friends or a small team. Pages in pages, live editing
together, and nothing to run but one container and Postgres.

![A page in Zettel: a tree of pages on the left, and a page with to-dos, a table and a quote](docs/images/page-light.png)

## What it does

**Write together.** Everybody sees what the others type, as they type it, with a name at each cursor.

![Two people type in the same page at the same time, and each sees the other's cursor and text](docs/images/together.gif)

**Write quickly.** `/` offers every kind of block: headings, lists, to-dos, toggles, callouts, tables, code, pictures
and files. Markdown works too.

![A heading, a callout and a table are made with the keyboard alone](docs/images/writing.gif)

**Find it again.** `Ctrl K` looks in titles and in the text of pages, in spite of typos, and shows the words around each
hit. You only ever find what you may open.

![A misspelled word finds a recipe by its text, and three words find a birthday](docs/images/finding.gif)

**Share exactly what you want.** A page is shared like the place it is in, or restricted to some people. Several
workspaces on one server know nothing of each other.

![The dialog that shares a page, with who can open it and what they may do](docs/images/share.png)

**In the dark, too.**

![The same page with dark colors](docs/images/page-dark.png)

And also: sign-in with Authentik or another OIDC provider, groups and guests, a REST API with a
[command line](docs/ztl.md) for all of it, and an [MCP server](docs/mcp.md), so that AI assistants can work with your
notes, with your rights.

**It is young.** The import from Trilium is nearly there. Page
history, databases, comments and public links are planned, and
[the issues](https://git.example.org/perf3ct/zettel/issues) say how far each of them is. Until there is a first release, keep a copy of what matters.

## Run it

**On one machine with Docker.** In the folder of this repository:

```sh
test -e .env || printf 'POSTGRES_PASSWORD=%s\nZETTEL_PUBLIC_URL=%s\n' "$(openssl rand -hex 24)" http://localhost:8080 > .env
chmod 600 .env
docker compose up --detach --wait
docker compose logs zettel | grep "Set up Zettel" | tail -n 1
```

The last command prints a link. Open it on the same machine, and make the first account. If you sit at another machine, read "Who can reach it"
in [docs/install.md](docs/install.md) first.

- [docs/install.md](docs/install.md): let others in, with HTTPS or in the home network; update, and go back.
- [docs/backup.md](docs/backup.md): make a backup every night, test it, and put it back.
- [docs/limits.md](docs/limits.md): the largest file, the room for files, and how many workspaces one person makes.
- [Configuration](#configuration): every setting.

**On Kubernetes:** [docs/kubernetes.md](docs/kubernetes.md), with the Helm chart and the image
`git.example.org/perf3ct/zettel` that CI publishes.

Everything below is for people who work on Zettel.

## What is in here

The repository has:

- **API**: [axum](https://github.com/tokio-rs/axum) with OpenAPI via utoipa, and Swagger UI at
  `/api/docs`.
- **Database**: Postgres through [sqlx](https://github.com/launchbadge/sqlx) (runtime queries, no
  build-time database), with migrations in `migrations/` applied on startup.
- **Tests**: nextest, with integration and end-to-end tests against a real Postgres that
  [testcontainers](https://rust.testcontainers.org) starts once per run. Each test gets its own
  database, cloned from a migrated template in milliseconds.
- **UI**: React, Vite, TanStack Router and TanStack Query in `web/`. In production it is embedded into the binary
  with rust-embed (the `embed-ui` feature), so the release is a single file.
- **Shared types**: DTOs are defined once in Rust (`crates/api`). `mise run gen` writes
  `api/openapi.json` and the TypeScript types in `web/src/api/generated/`. CI fails if either is
  out of date, if an OpenAPI schema has no TypeScript twin (or the reverse), or if the UI imports a
  wire type from anywhere but the barrel `web/src/api/types.ts`. The table of routes that types every
  request of the UI is generated as well. Errors are typed too: handlers fail with an `ApiErrorBody`
  (`{ code, message, field }`), and so do unknown `/api` routes and wrong methods.
- **Toolchain**: every tool is pinned exactly in `.mise/config.toml` and locked per platform in
  `.mise/mise.lock`, and every task is defined there. CI steps are only `mise run <task>`, so
  local runs and CI run the same commands.
- **Quality gates**: clippy with strict workspace lints, cargo-deny, nextest, eslint, tsc, vitest,
  oxfmt, actionlint, zizmor, shellcheck, helm lint and kubeconform, the Renovate config validator, and forward-only
  [ratchets](docs/ratchets.md) for file length, cognitive complexity, lint suppressions,
  agreement between pins, and SQL built at run time. The built UI has size caps, and
  [Playwright](https://playwright.dev) tests drive the container image in a real browser.
- **Automation**: [Renovate](.renovaterc.json5) waits 3 days before adopting any release, groups
  toolchain bumps, and automerges only after CI is green. [git-cliff](cliff.toml) builds the
  changelog. [lefthook](.lefthook.toml) formats on pre-commit. CI runs on Gitea Actions; [docs/ci.md](docs/ci.md)
  describes its jobs, runners and cache.

## Quickstart

You need [mise](https://mise.jdx.dev). Everything else is installed by it.

You also need Docker (or Podman with its Docker socket) for the local database and for the Rust
tests.

```sh
mise trust && mise install   # tools, git hooks, web dependencies
mise run dev:db              # throwaway Postgres on 127.0.0.1:5432 (Ctrl-C removes it)
mise run dev:server          # API on http://127.0.0.1:8080 (ZETTEL_BIND, DATABASE_URL to change)
mise run dev:ui              # Vite on http://localhost:5173, proxies /api to :8080
```

Open http://localhost:5173, not the address of the API: `dev:server` sets `ZETTEL_PUBLIC_URL` to it.

Skipped `mise install`? With `mise activate` in your shell, entering the repo installs the git
hooks anyway. Without it (shims only), run `mise x -- lefthook install` once.

Before you push, run the same gates CI runs:

```sh
mise run ci
```

`mise tasks` lists every task. `mise run build` produces a release binary with the UI embedded, and
`docker build .` produces a distroless image. `mise run build:image` builds it and smoke-tests it
against a throwaway Postgres; CI runs that on every pull request, and publishes the image and the chart from `main`
([docs/ci.md](docs/ci.md#what-is-published)).

## Configuration

The server reads these at startup, and stops with a message when it cannot read one. An empty one
counts as unset.

| Variable                 | Default                     | Meaning                                                                                                     |
| ------------------------ | --------------------------- | ----------------------------------------------------------------------------------------------------------- |
| `DATABASE_URL`           | required                    | Postgres connection URL                                                                                     |
| `ZETTEL_BIND`            | `127.0.0.1:8080`            | where to listen                                                                                             |
| `ZETTEL_PUBLIC_URL`      | `http://` and `ZETTEL_BIND` | how browsers reach the server: scheme, host and port                                                        |
| `ZETTEL_TRUSTED_PROXIES` | none                        | ranges of proxies whose `X-Forwarded-For` is believed                                                       |
| `ZETTEL_NEW_WORKSPACES`  | `anyone`                    | who makes workspaces: `anyone`, up to [a limit](docs/limits.md), or only `admins` of the server             |
| `ZETTEL_MCP`             | `on`                        | whether AI clients can connect: `on` or `off`                                                               |
| `ZETTEL_MEMORY`          | what the container may use  | memory for the server, such as `2GiB`; see below                                                            |
| `ZETTEL_CACHE_DIR`       | `/tmp/zettel`               | folder for the search indexes, for this server alone. It needs no backup. In the image: `/var/cache/zettel` |
| `RUST_LOG`               | `info`                      | log filter                                                                                                  |

**Memory.** Open pages take up to half of the memory that the server may use, and it stays below the rest. It finds
out by itself what the limit of its container is, or else what the machine has. Set `ZETTEL_MEMORY` if other programs
need part of that, such as Postgres on the same machine. Without the container image, also set `MALLOC_ARENA_MAX=2` and
`MALLOC_MMAP_THRESHOLD_=131072`, as the image does: otherwise the server keeps memory that it does not use. 1 GiB is enough for a small team. When there is no room for
another page, those that nobody has open any more are closed first.

The server needs sessions of its own in Postgres. Between the two there can be a pooler only in session mode:
with PgBouncer's `pool_mode = transaction` it does not start.

**AI assistants** connect at `/api/mcp`: [docs/mcp.md](docs/mcp.md).

**Single sign-on.** [docs/authentik.md](docs/authentik.md) is the guide for authentik, with what it does
not do for you. Signing in through an OpenID Connect provider is off until `ZETTEL_OIDC_ISSUER` is set. It needs
`ZETTEL_PUBLIC_URL` with `https` (or `http` on `localhost`), and the address
`<ZETTEL_PUBLIC_URL>/api/auth/sso/oidc/callback` registered at the provider.

| Variable                    | Default                | Meaning                                                                      |
| --------------------------- | ---------------------- | ---------------------------------------------------------------------------- |
| `ZETTEL_OIDC_ISSUER`        | none                   | the provider's name for itself, exactly as in its discovery document         |
| `ZETTEL_OIDC_CLIENT_ID`     | required               | this server's name at the provider                                           |
| `ZETTEL_OIDC_CLIENT_SECRET` | required               | its secret; or a file that holds it in `ZETTEL_OIDC_CLIENT_SECRET_FILE`      |
| `ZETTEL_OIDC_NAME`          | `single sign-on`       | what the button calls the provider                                           |
| `ZETTEL_OIDC_SCOPES`        | `openid profile email` | some providers need `groups` as well                                         |
| `ZETTEL_OIDC_NEW_ACCOUNTS`  | `invited`              | who gets an account at the first sign-in: `invited` or `anyone`              |
| `ZETTEL_OIDC_ADMIN_GROUP`   | none                   | the provider's group whose members are admins of this server                 |
| `ZETTEL_OIDC_WORKSPACES`    | none                   | `group=workspace:role, …`: who joins what when they sign in; `*` is everyone |
| `ZETTEL_OIDC_SESSION_DAYS`  | `7`                    | how long a session that began at the provider lasts, 1 to 180                |
| `ZETTEL_OIDC_AUTO_REDIRECT` | `false`                | whether the sign-in page goes to the provider by itself                      |
| `ZETTEL_PASSWORD_SIGN_IN`   | `everyone`             | `admins`: only admins still sign in with a password, at `/login?password`    |

Groups are read only when somebody signs in through the provider. A rule in `ZETTEL_OIDC_WORKSPACES` adds
people again whom an admin has removed, as long as they are in the group: take them out of the group
first. With `*` only disabling the account or changing the rule keeps somebody out.

If the provider's address changes, set `ZETTEL_OIDC_ISSUER` to the new one and run
`zettel sso-move-issuer <old> <new>` before the next start: it keeps everybody connected.

## Command line

The server's own program has a few commands for whoever runs it. `zettel verify` opens every page and reads every file, and
says what is damaged: [docs/backup.md](docs/backup.md#is-everything-whole). `zettel reset-link <email>` prints a link to
choose a new password with, for an admin who is locked out.

`ztl` has a command for every route of the API, for people, scripts and AI clients: [docs/ztl.md](docs/ztl.md).

## Database & tests

The server connects a pool to `DATABASE_URL` and applies the migrations
in `migrations/` (embedded with `sqlx::migrate!`). All of that, and all SQL, is in `crates/db`.
Add a migration as a new `migrations/<timestamp>_<name>.sql`. Queries use the runtime API
(`sqlx::query_as`), so no build needs a database or a `.sqlx` cache; the tests are what check the
SQL. `GET /api/health` reports `degraded` (still 200) when the database does not answer `SELECT 1`;
`GET /api/ready` answers 503 then.

`mise run test:rust` needs Docker and no other setup:

1. nextest runs a **setup script** (`[scripts.setup.postgres]` in `.config/nextest.toml`, the
   `nextest-postgres` binary in `crates/test-support`) once per run, before the first database
   test. It starts one Postgres container, builds and migrates the database `zettel_template`,
   marks it a template, and exports `ZETTEL_TEST_DATABASE_URL` to the tests.
2. Each test calls `zettel_test_support::TestDb::new()`, which runs
   `CREATE DATABASE test_<unique> TEMPLATE zettel_template` (about 5 ms) and returns a pool for it.
   `db.close().await` drops it again. Tests never share rows.
3. The container is removed when the nextest process exits, however it exits. nextest has no
   teardown hook, so a detached owner process watches the nextest PID. See
   `crates/test-support/src/container.rs` for the reasons behind that design.

`crates/db/tests` checks the SQL and the schema. In `crates/server/tests`, `http/` drives the router in
process, `http/sweep/` tries every route as everybody who must not get in,
and `e2e.rs` serves it on a real socket and talks to it with `reqwest`. `crates/e2e` starts the real
programs and treats them badly. [docs/testing.md](docs/testing.md) says what is tested where. Plain `cargo test` does not
run nextest setup scripts, so the database tests fail there with a message that says so.

**CI and other environments.** The docker daemon may be a remote one (`DOCKER_HOST`, with TLS), as long
as the ports it publishes are reachable on that host; that is how CI runs the tests. The alternative
is any Postgres, with `ZETTEL_TEST_DATABASE_URL` set to its admin URL (for example
`postgres://postgres:postgres@postgres:5432/postgres`). When that variable is set, no container is
started and only the template is rebuilt. Two runs must not share one external server at the same
time, because each rebuilds `zettel_template`.

If a container is ever left behind (the owner process was SIGKILLed, or the machine crashed),
`docker rm -f $(docker ps -aq --filter label=zettel.test-support=nextest-postgres)` removes it.

## Repository setup

- [ ] Review `deny.toml`: the allowed licenses, and any advisory ignores.
- [ ] `cliff.toml`: set the tag pattern, and add your repository URL if you want commit links.
- [ ] `.renovaterc.json5`: decide the automerge policy and the labels (`type/*` must exist on your
      forge). Enable Renovate for the repository.
- [ ] Make the `CI` job (the aggregate job in `.gitea/workflows/ci.yaml`) a required status check
      on your default branch.
- [ ] Set the secrets of the CI cache and the Claude review ([docs/ci.md](docs/ci.md#settings)). CI
      passes without the cache, only slower. `ci.yaml` names the runner classes it needs.

## Layout

```text
crates/api           zettel-api           DTOs (serde, utoipa, ts-rs)
crates/text          zettel-text          the search text analyzer, pure
crates/find          zettel-find          matching and ranking titles, pure
crates/find-wasm     zettel-find-wasm     the same for the browser, as WebAssembly
crates/doc           zettel-doc           page content, pure (empty so far)
crates/oidc          zettel-oidc          the OpenID Connect client
crates/oidc-mock     zettel-oidc-mock     a provider for tests to sign in at
crates/tls           zettel-tls           the TLS provider of every client here, ring
crates/ops           zettel-ops           the OpenAPI document as typed operations, and their rules
crates/cli           zettel-cli           `ztl`, the command line: every route as a command
crates/db            zettel-db            all SQL, the migrator, the `Db` handle and `DbError`
crates/server        zettel-server        axum router, Swagger UI, SPA embedding, `gen` binary
crates/test-support  zettel-test-support  test Postgres: nextest setup script, per-test TestDb
crates/xtask         xtask                ratchets and ci-parity (see docs/ratchets.md)
migrations/                               SQL migrations, embedded into `zettel-db`
deploy/                                   the Helm chart, and examples for Kubernetes
web/                 zettel-web           React + Vite UI, browser tests in web/e2e
api/openapi.json                          generated, committed
.mise/config.toml                         tool pins and all tasks
```

## License

[MIT](LICENSE).
