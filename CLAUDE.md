# CLAUDE.md

A Rust (axum) API with a React/Vite UI in `web/`, built from a template. Tools and tasks all come
from mise (`.mise/config.toml`).

## Definition of done

**`mise run ci` passes.** It runs exactly the gates CI runs (`ci:parity` enforces this). Do not
call a change done while any of them is red. Run a single gate with `mise run <task>`.

## Layout

- `crates/api` (`app-api`): DTOs shared by the server and the UI (serde + utoipa + ts-rs).
- `crates/server` (`app-server`, binary `app`): the axum router, Swagger UI at `/api/docs`, the
  SPA fallback behind the `embed-ui` feature, and the `gen` codegen binary. `router(AppState)`
  takes the state (the `PgPool`). Handler errors are `app_error::AppError` (one `IntoResponse`).
- `crates/test-support` (`app-test-support`): test-only Postgres harness, a dev-dependency of
  `app-server` only. It holds the nextest setup script (`nextest-postgres`) and `TestDb`.
- `crates/xtask`: the ratchets and `ci-parity`. It must not depend on the app crates or on
  `app-test-support`.
- `migrations/`: sqlx migrations, embedded by `sqlx::migrate!` in the server and in test-support.
- `web/` (`app-web`): React + TanStack Query. It imports types from `web/src/api/generated/`.
- `api/openapi.json` and `web/src/api/generated/` are **generated and committed**.

## Tasks

| Task                                                                    | Purpose                                        |
| ----------------------------------------------------------------------- | ---------------------------------------------- |
| `dev:db`, `dev:server`, `dev:ui`                                        | Postgres (Docker) / API (:8080) / Vite         |
| `fmt`, `fmt:check`                                                      | cargo fmt + oxfmt                              |
| `lint:rust`, `lint:ui`, `lint:workflows`, `lint:shell`, `lint:renovate` | linters                                        |
| `check:types`, `check:lock`, `check:deny`, `check:gen`                  | typecheck, lockfile, cargo-deny, codegen drift |
| `test`, `test:rust`, `test:ui`                                          | nextest / vitest                               |
| `ratchet`, `ratchet:{lines,complexity,suppressions,pins,test}`          | forward-only gates (docs/ratchets.md)          |
| `gen`                                                                   | regenerate OpenAPI + TS types                  |
| `build`, `build:ui`, `build:image`                                      | release binary / web/dist / container image    |
| `changelog`                                                             | git-cliff -> CHANGELOG.md                      |
| `ci`, `ci:parity`                                                       | the full gate / CI-list parity                 |

## Database and tests

- The server needs `DATABASE_URL` (Postgres) at startup and applies pending migrations then.
  `dev:server` defaults it to the `dev:db` container. `gen` and `ApiDoc` never touch a database.
- Use sqlx's runtime API (`sqlx::query`, `query_as`, `query_scalar`), never the `query!` macros:
  no build may need a database or a `.sqlx` cache. A new migration is a new file in
  `migrations/`; never edit one that has shipped.
- `test:rust` needs Docker (or `APP_TEST_DATABASE_URL` pointing at a Postgres you provide). A
  nextest setup script starts one container per run, migrates the `app_template` database, and
  removes the container when nextest exits. Every test that needs a database does
  `let db = TestDb::new().await?;` and ends with `db.close().await`. Its database is a fresh
  clone, so tests never share rows. Plain `cargo test` cannot run these tests.
- The setup script runs for tests matching `rdeps(app-test-support) - package(app-test-support)`
  in `.config/nextest.toml`, which also puts them in the `postgres` test group (16 at a time).
- Forgejo/Gitea act runners need Docker access for `test:rust`, or a Postgres service with
  `APP_TEST_DATABASE_URL` set.

## Principles

- **Ratchets only tighten.** Never raise a cap. Never add an exception entry to get a red gate
  through. Bring the code under the cap instead: split the file, extract a function, or move code
  to a sibling module. When a frozen number improves, lower it in the same commit, because slack
  fails the gate. Complexity is measured by arborist (tree-sitter, SonarSource cognitive
  complexity), not clippy. The limits are 25 per function and a **sum** of 200 per file. A file
  over the file cap needs code moved to another module; a helper in the same file does not help.
  Details are in `docs/ratchets.md`.
- **Strong types.** Model states with enums and newtypes, not strings and bools. The workspace
  lints deny `unwrap`/`expect` outside tests, wildcard enum arms, `todo!`, `dbg!` and `print*!`
  (write to `std::io::stdout()` explicitly). Do not add `#[allow]` to silence a lint. Fix the code.
- **Codegen is one-way.** Change the Rust types in `crates/api`, run `mise run gen`, and commit the
  output. Never hand-edit `api/openapi.json` or `web/src/api/generated/**`; `check:gen` fails on
  any drift.
- **ts-rs is the only source of wire types.** Every type that crosses the HTTP boundary (bodies,
  errors, and everything they contain) lives in `crates/api`, derives serde + `ToSchema` + `TS`,
  and is reachable from `app_api::export_typescript`. `crates/server/tests/wire_types.rs` fails if
  the OpenAPI schemas and the ts-rs exports differ in either direction; a type no route mentions
  goes in `components(schemas(..))` on `ApiDoc`. The UI imports wire types only from
  `web/src/api/types.ts` (eslint forbids importing `generated/` elsewhere; `types.test.ts` fails if
  a generated type is missing from it) and never declares API JSON shapes itself. Branch on
  generated unions exhaustively (`Record<HealthStatus, …>`, `satisfies Record<ApiErrorCode, …>`) so
  a new Rust variant breaks `tsc`. Configure ts-rs with attributes and `Config`, never by editing
  its output, and keep `i64`/`u64` off the wire (they become `bigint`).
- **Errors are typed.** Handlers fail with `app_server::ApiError`, which renders `ApiErrorBody`
  (`{ code, message }`, `code` an `ApiErrorCode` enum) with the status the code maps to. Add a
  code in `crates/api` and its status in `ApiError::status`; document failing routes with
  `(status = 4xx, response = ApiError)`.
- **Pins move together.** rust, node and pnpm are each pinned in several files (see
  `ratchet:pins`). Change every copy in one commit.
- Task bodies run under POSIX `sh`, not bash. Anything longer goes in a bash script under
  `scripts/` that the task calls (`lint:shell` shellchecks them).

## Renaming the template's crates

The `app-*` names are placeholders. To rename them, for example to `acme`:

1. In `crates/*/Cargo.toml`, rename the packages `app-api` → `acme-api` and `app-server` →
   `acme-server`, the `[[bin]] name = "app"`, and the `app-api` dependency in the server.
2. Update the Rust paths: `app_api::` → `acme_api::`, `app_server::` → `acme_server::`.
3. Update `-p app-server` and `--bin app` in `.mise/config.toml`, the Dockerfile, and
   `.dockerignore` if needed. Also rename the `APP_BIND` env var if you want to, and the `app`
   names in `scripts/ci/image-build.sh` (`APP_IMAGE`, `app:dev`).
4. Rename `app-web` in `web/package.json`.
5. Run `cargo update -w`, `mise run gen`, then `mise run ci`.
