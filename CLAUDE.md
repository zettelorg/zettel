# CLAUDE.md

Zettel is a self-hosted, multi-user notes app: a Rust (axum) API with a React/Vite UI in `web/`.
Tools and tasks all come from mise (`.mise/config.toml`).

## Definition of done

**`mise run ci` passes.** It runs exactly the gates CI runs (`ci:parity` enforces this). Do not
call a change done while any of them is red. Run a single gate with `mise run <task>`.

## Layout

- `crates/api` (`zettel-api`): DTOs shared by the server and the UI (serde + utoipa + ts-rs).
- `crates/doc` (`zettel-doc`): page content. Pure: no I/O and no async. So far it holds `search`, the
  text analyzer, whose output is stored: bump `ANALYZER_VERSION` with any change to that output.
- `crates/db` (`zettel-db`): all SQL, the migrator, the `Db` pool handle and `DbError`. It is the
  only app crate that uses `sqlx`.
- `crates/server` (`zettel-server`, binary `zettel`): the axum router, Swagger UI at `/api/docs`,
  the SPA fallback behind the `embed-ui` feature, and the `gen` codegen binary. It has no SQL:
  `router(AppState)` takes the state (the `Db`), and a `DbError` becomes an `app_error::AppError`,
  the error every handler returns (one `IntoResponse`).
- `crates/test-support` (`zettel-test-support`): test-only Postgres harness, a dev-dependency of
  `zettel-db` and `zettel-server` and never a normal dependency. It holds the nextest setup script
  (`nextest-postgres`) and `TestDb`, and uses `sqlx` directly.
- `crates/xtask`: the ratchets and `ci-parity`. It must not depend on the app crates or on
  `zettel-test-support`.
- `migrations/`: sqlx migrations, embedded by `sqlx::migrate!` in `crates/db` and in test-support.
- `web/` (`zettel-web`): React + TanStack Query. `web/src/api/` is the only code that talks to the
  server. `web/tooling/` tests the lint and compiler settings.
- `api/openapi.json` and `web/src/api/generated/` are **generated and committed**.

## Tasks

| Task                                                                    | Purpose                                        |
| ----------------------------------------------------------------------- | ---------------------------------------------- |
| `dev:db`, `dev:server`, `dev:ui`                                        | Postgres (Docker) / API (:8080) / Vite         |
| `fmt`, `fmt:check`                                                      | cargo fmt + oxfmt                              |
| `lint:rust`, `lint:ui`, `lint:workflows`, `lint:shell`, `lint:renovate` | linters                                        |
| `check:types`, `check:lock`, `check:deny`, `check:gen`                  | typecheck, lockfile, cargo-deny, codegen drift |
| `check:docs`                                                            | rustdoc without warnings, doc examples         |
| `test`, `test:rust`, `test:ui`                                          | nextest / vitest                               |
| `ratchet`, `ratchet:{lines,complexity,suppressions,pins,sql,test}`      | forward-only gates (docs/ratchets.md)          |
| `gen`                                                                   | regenerate OpenAPI + TS types                  |
| `build`, `build:ui`, `build:image`                                      | release binary / web/dist / container image    |
| `changelog`, `pr:title`                                                 | git-cliff -> CHANGELOG.md / PR title check     |
| `ci`, `ci:parity`                                                       | the full gate / CI-list parity                 |
| the other `ci:*` tasks                                                  | set-up steps of the CI jobs (docs/ci.md)       |

## Database and tests

- The server needs `DATABASE_URL` (Postgres) at startup and applies pending migrations then.
  `dev:server` defaults it to the `dev:db` container. `gen` and `ApiDoc` never touch a database.
- SQL goes in `crates/db`, with a test in `crates/db/tests`. A test elsewhere gets its handle with
  `Db::from_pool(db.pool().clone())`.
- Use sqlx's runtime API (`sqlx::query`, `query_as`, `query_scalar`), never the `query!` macros:
  no build may need a database or a `.sqlx` cache. SQL is a string literal and every value is
  bound: `ratchet:sql` allows `AssertSqlSafe` in listed files only, and clippy bans
  `sqlx::QueryBuilder`. Only `zettel-db` and `zettel-test-support` may depend on `sqlx`,
  and nothing on its parts such as `sqlx-core` (`check:deny`). A new migration is a new file in
  `migrations/`; never edit one that has shipped.
- `test:rust` needs Docker (or `ZETTEL_TEST_DATABASE_URL` pointing at a Postgres you provide). A
  nextest setup script starts one container per run, migrates the `zettel_template` database, and
  removes the container when nextest exits. Every test that needs a database does
  `let db = TestDb::new().await?;` and ends with `db.close().await`. Its database is a fresh
  clone, so tests never share rows. Plain `cargo test` cannot run these tests.
- The setup script runs for tests matching
  `rdeps(zettel-test-support) - package(zettel-test-support)` in `.config/nextest.toml`, which
  also puts them in the `postgres` test group (16 at a time).
- In CI the tests come prebuilt from another job (`scripts/ci/nextest-run.sh`). The selection of
  packages and features is the same as locally, and is written down in that script and in
  `scripts/ci/nextest-archive.sh`: change both together.

## CI

- The workflows are in `.gitea/workflows/` (Gitea Actions, `duck-runner-*` runners); one in
  `.github/workflows/` fails `ci:parity`. `docs/ci.md` describes the jobs, the cache and its trust.
- A new gate is a mise task, a step in `ci.yaml` and an entry in `[tasks.ci].depends`. A step that only
  prepares a job is a `ci:*` task listed in `SETUP_TASKS` (`crates/xtask/src/ci_parity.rs`).
- The CI cache may make a job faster and never make one fail. Scripts reach it through
  `scripts/ci/lib.sh`. A new prefix in the bucket needs a line in its clean-up policy (docs/ci.md).
- The runners' docker daemon is remote: no bind mounts and no host networking.

## Principles

- **Ratchets only tighten.** Never raise a cap. Never add an exception entry to get a red gate
  through. Bring the code under the cap instead: split the file, extract a function, or move code
  to a sibling module. When a frozen number improves, lower it in the same commit, because slack
  fails the gate. Complexity is measured by arborist (tree-sitter, SonarSource cognitive
  complexity), not clippy. The limits are 15 per function and, per file, a **sum** of 150 (Rust) or
  100 (TypeScript) and 600 lines (Rust) or 400 (the rest). A file over the file cap needs code moved
  to another module; a helper in the same file does not help. `docs/ratchets.md` has the details
  and, for both languages, the list of practices the tooling enforces.
- **Strong types.** Model states with enums and newtypes, not strings and bools. The workspace
  lints deny `unwrap`/`expect`/`panic!` outside tests, and everywhere wildcard enum arms, integer
  `as` casts that can lose data (use `try_from`), `map_err(|_| …)`, `unreachable!` and `todo!`.
  `dbg!` and `print*!` are for tests only (write to `std::io::stdout()` explicitly). Do not add
  `#[allow]` to silence a lint. Fix the code.
- **No detached tasks, no unbounded channels.** Spawn into a `JoinSet` or a `TaskTracker` that
  shutdown waits for, and give every channel a capacity. `clippy.toml` bans the rest.
- **Codegen is one-way.** Change the Rust types in `crates/api`, run `mise run gen`, and commit the
  output. Never hand-edit `api/openapi.json` or `web/src/api/generated/**`; `check:gen` fails on
  any drift.
- **ts-rs is the only source of wire types.** Every type that crosses the HTTP boundary (bodies,
  errors, and everything they contain) lives in `crates/api`, derives serde + `ToSchema` + `TS`,
  and is reachable from `zettel_api::export_typescript`. `crates/server/tests/wire_types.rs` fails
  if the OpenAPI schemas and the ts-rs exports differ in either direction; a type no route mentions
  goes in `components(schemas(..))` on `ApiDoc`. The UI imports wire types only from
  `web/src/api/types.ts` (eslint forbids importing `generated/` elsewhere; `types.test.ts` fails if
  a generated type is missing from it) and never declares API JSON shapes itself. Branch on
  generated unions exhaustively (`Record<HealthStatus, …>`, `satisfies Record<ApiErrorCode, …>`) so
  a new Rust variant breaks `tsc`. Configure ts-rs with attributes and `Config`, never by editing
  its output, and keep `i64`/`u64` off the wire (they become `bigint`).
- **Ids and names are newtypes.** Declare an id with `wire_id! { PageId }` and a short text
  with `wire_name!` (`crates/api/src/newtypes.rs`), register the id in `WireIds` in
  `web/src/api/boundary.ts`, and use the types in DTO fields without `#[ts]` or `#[schema]`
  overrides. In the UI an id
  is a branded string: it comes from a response, or from a URL through `parseId("PageId", raw)`.
- **The UI reaches the server through `web/src/api/client.ts` only.** A new GET route is one line in
  `routes.ts`, checked against `api/openapi.json`. `boundary.ts` is the only module that may use a
  type assertion other than `as const`. eslint ignores comments that change its rules.
- **Errors are typed.** Handlers fail with `AppError`, which becomes a `zettel_server::ApiError` and
  renders `ApiErrorBody` (`{ code, message }`, `code` an `ApiErrorCode` enum) with the status the
  code maps to. No database text reaches a client: a constraint that client input can violate gets
  a variant and a fixed message in `zettel_db::Constraint`, looked up by table and constraint name.
  Any other database error is a logged 500 (or 503 when the database is unreachable).
  Add a code in `crates/api` and its status in `ApiError::status`; document failing routes with
  `(status = 4xx, response = ApiError)`, never with `body = ApiErrorBody` (a test checks this).
- **Pins move together.** rust, node and pnpm are each pinned in several files (see
  `ratchet:pins`). Change every copy in one commit.
- Task bodies run under POSIX `sh`, not bash. Anything longer goes in a bash script under
  `scripts/` that the task calls (`lint:shell` shellchecks them).

## Names

Crates are `zettel-*` (Rust paths `zettel_*`), the server binary is `zettel`, the UI package is
`zettel-web`, and the local image is `zettel:dev`. The project's own environment variables start
with `ZETTEL_` (`ZETTEL_BIND`, `ZETTEL_IMAGE`, `ZETTEL_API_URL`, `ZETTEL_TEST_DATABASE_URL`);
`DATABASE_URL` and `RUST_LOG` keep their conventional names. The first migration still says
`app_api` in a comment, because editing a shipped migration changes its checksum.
