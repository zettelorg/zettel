# Zettel

A self-hosted, multi-user notes app: a Rust HTTP API with a TypeScript web UI. The repository has:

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
  oxfmt, actionlint, zizmor, shellcheck, the Renovate config validator, and forward-only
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

Before you push, run the same gates CI runs, and after a change to the UI the two that are not in that
list yet:

```sh
mise run ci
mise run check:bundle
mise run test:e2e
```

`mise tasks` lists every task. `mise run build` produces a release binary with the UI embedded, and
`docker build .` produces a distroless image. `mise run build:image` builds it and smoke-tests it
against a throwaway Postgres; CI runs that on every pull request.

## Configuration

The server reads these at startup, and stops with a message when it cannot read one. An empty one
counts as unset.

| Variable                 | Default                     | Meaning                                               |
| ------------------------ | --------------------------- | ----------------------------------------------------- |
| `DATABASE_URL`           | required                    | Postgres connection URL                               |
| `ZETTEL_BIND`            | `127.0.0.1:8080`            | where to listen                                       |
| `ZETTEL_PUBLIC_URL`      | `http://` and `ZETTEL_BIND` | how browsers reach the server: scheme, host and port  |
| `ZETTEL_TRUSTED_PROXIES` | none                        | ranges of proxies whose `X-Forwarded-For` is believed |
| `ZETTEL_MCP`             | `on`                        | whether AI clients can connect: `on` or `off`         |
| `RUST_LOG`               | `info,rmcp=warn`            | log filter                                            |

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
| `ZETTEL_PASSWORD_SIGN_IN`   | `everyone`             | `admins`: only admins still sign in with a password                          |

Groups are read only when somebody signs in through the provider. A rule in `ZETTEL_OIDC_WORKSPACES` adds
people again whom an admin has removed, as long as they are in the group: take them out of the group
first. With `*` only disabling the account or changing the rule keeps somebody out.

If the provider's address changes, set `ZETTEL_OIDC_ISSUER` to the new one and run
`zettel sso-move-issuer <old> <new>` before the next start: it keeps everybody connected.

## Command line

`ztl` has a command for every route of the API. `cargo build --release -p zettel-cli` makes it, as
`target/release/ztl`.

```sh
ztl login                                       # asks for the server and an API token, and keeps both
ztl whoami                                      # where commands go, as whom, and what the token may do
ztl pages list-tree --all
ztl pages create --title Soup --no-icon --parent.in space --parent.space-id <SPACE> --order.to last
ztl pages trash <PAGE>
ztl groups add-member <GROUP> <USER> --yes      # what cannot be taken back asks, or needs --yes
ztl members list -o json | jq -r '.[].display_name'
ztl login --password                            # 12 hours, for your account, invites, tokens, the server
ztl raw GET /api/info                           # any route, also one that this ztl does not know
ztl mcp                                         # MCP on standard input and output, for AI clients
```

What was not said is asked for and never filled in. Passwords and tokens come from a file (`--token-file`,
`-` for standard input) or are typed, never from an argument. Results go to standard output and everything
else to standard error. The exit code says how it went: 2 wrong use, 3 not signed in, 4 not allowed, 5 not
there, 6 clashes with the state, 7 too fast, 8 no answer, 9 the server is older than `ztl`, 1 anything else.

`ztl login` writes `~/.config/ztl/config.toml`. Instead of keeping the token next to it, a profile can ask a
password manager: `token_command = ["pass", "show", "zettel"]`. `ZTL_SERVER`, `ZTL_WORKSPACE`, `ZTL_TOKEN`,
`ZTL_PROFILE` and `ZTL_OUTPUT` come before the profile, and flags before them.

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
and `e2e.rs` serves it on a real socket and talks to it with `reqwest`. Plain `cargo test` does not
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
web/                 zettel-web           React + Vite UI, browser tests in web/e2e
api/openapi.json                          generated, committed
.mise/config.toml                         tool pins and all tasks
```

## License

[MIT](LICENSE).
