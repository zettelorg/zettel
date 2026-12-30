# Ratchets

A ratchet is a CI gate that lets a number move in one direction only. Each one has a cap, and an
exception list for the rare case where the cap is genuinely wrong for one file or function. The
exception list holds **frozen numbers**: the exact current value, plus a reason.

All of them live in `crates/xtask` and run through mise:

| Task                            | What it checks                                               |
| ------------------------------- | ------------------------------------------------------------ |
| `mise run ratchet:lines`        | file length, per language                                    |
| `mise run ratchet:complexity`   | cognitive complexity per function and per file (**sum**)     |
| `mise run ratchet:suppressions` | per-file lint-suppression count may only fall                |
| `mise run ratchet:pins`         | toolchain pins and the supply-chain soak agree across files  |
| `mise run ratchet:sql`          | runtime strings become SQL in named files, checks at COMMIT  |
| `mise run ratchet:waits`        | no test waits a fixed time for something else                |
| `mise run ratchet`              | all six                                                      |
| `mise run ratchet:test`         | the ratchets' own unit tests                                 |
| `mise run ci:parity`            | `ci.yaml` and `[tasks.ci].depends` run the same set of gates |

The caps, all inclusive. They are stated here and in the code, nowhere else, and `ratchet:test`
compares the two:

| Cap                                         | Rust | TypeScript, JavaScript | CSS |
| ------------------------------------------- | ---- | ---------------------- | --- |
| lines per file                              | 600  | 400                    | 400 |
| cognitive complexity per function           | 15   | 15                     | —   |
| cognitive complexity per file, as a **sum** | 150  | 100                    | —   |

Exit codes are the same for all of them: `0` pass, `1` violation, `2` layout or tool error (a
missing file, an unparseable config). A layout error is never treated as a pass.

## The shared rules for frozen exceptions

`lines`, `complexity`, `suppressions` and `waits` share one policy (`crates/xtask/src/ratchet/frozen.rs`).
An entry is `Frozen { key, value, reason }`, and **the only passing state for a frozen entry is
"over the cap and exactly at its frozen number"**. Everything else fails:

| Outcome     | Meaning                                             | Fix                                  |
| ----------- | --------------------------------------------------- | ------------------------------------ |
| offender    | over the cap and not in the list                    | bring it under the cap               |
| regression  | frozen, and the value grew                          | bring it back down                   |
| slack       | frozen, and the value shrank                        | lower the frozen number, same commit |
| stale       | frozen, but now at or under the cap                 | delete the entry                     |
| unknown     | the frozen key matches nothing (renamed or deleted) | fix or delete the entry              |
| duplicate   | the same key frozen twice                           | merge them                           |
| unjustified | the reason is 20 characters or fewer                | say why, and what would remove it    |

**Why slack fails.** If a file shrinks from 900 lines to 800 and the entry still says 900, there
are now 100 lines of headroom that anyone can grow back into without the gate noticing. The
improvement is only kept if the number moves with it. Failing on slack forces that edit into the
same commit as the improvement. That is the "ratchet" part: every improvement becomes the new
ceiling.

**Why stale fails.** An entry that outlives its fix would let the next change push that file back
over the cap without anyone noticing.

All exception lists **ship empty**, but for the two of `waits`, which hold what was there before
that gate. Keep them that way where you can. Adding an entry should be rare enough that a reviewer
asks about it.

Each scan also has a floor. A scan that finds fewer files than that is treated as broken (wrong
root, broken git listing), not as clean. That stops the gate passing when it has checked nothing.
`lines` and `complexity` keep one floor per language, so losing all of `web/` fails even while every
Rust file is still found. Raise the floors as the repo grows.

## `ratchet:lines`

- **Measures:** physical lines (comments and blanks included) of every file that is tracked or
  untracked-but-not-ignored (`git ls-files --cached --others --exclude-standard`) with extension
  `rs`, `ts tsx mts cts js jsx mjs cjs` or `css`. Generated code under `web/src/api/generated/` is
  skipped. Any governed file that contains a NUL byte also fails, and that cannot be excepted: git
  would treat the file as binary and drop it from every diff.
- **Caps:** Rust gets more lines than the rest because its unit tests sit in the same file.
- **The only length limit.** eslint's `max-lines` is not enabled. It counts differently (it can skip
  blanks and comments), so the two would disagree about the same file, and it does not see CSS.
- **Exception lists:** `RUST.limit.exceptions` and `WEB.limit.exceptions` in
  `crates/xtask/src/ratchet/lines.rs`.
- **Updating:** split the file along a seam that already exists; a long Rust test module moves to a
  `<name>_tests.rs` sibling. Only freeze a file if splitting is genuinely wrong. When a frozen file
  shrinks, lower its number in the same commit.

## `ratchet:complexity`

- **Measures:** cognitive complexity (SonarSource's definition) in every `crates/*/src/**/*.rs`, and
  in every hand-written script in the repository, wherever it is (tests and configuration included). Files are discovered from the git listing, not from a hand-kept list, because a
  hand-kept list goes out of date and quietly skips new crates. It uses the
  [`arborist-metrics`](https://crates.io/crates/arborist-metrics) crate, which parses with
  tree-sitter. This gate therefore builds only xtask, never the workspace, so it runs in the
  first minute of the `lint` CI job.
- **Not clippy.** clippy's `cognitive_complexity` lint was measured to be badly off: a flat `match`
  dispatch scores 112 in clippy and 3 in arborist, and clippy's score followed raw line count more
  than branching. Do not enable that lint as a gate. The `cognitive-complexity-threshold` in
  `clippy.toml` does nothing unless someone opts into the lint.
- **Next to eslint's `complexity`.** That rule stays on at 15. It counts paths through a function
  (cyclomatic), which is a different number: a flat chain of conditions costs more there, deep
  nesting costs more here.
- **The file cap is a sum.** Moving code into a helper function in the same file does not lower it,
  because the helper's score still counts toward the same file. To bring a file under the cap,
  move code into a sibling module. To bring a function under its cap, extracting a helper does
  work.
- **What a function is.** Each outermost function. In Rust that is a `fn`, or a closure outside
  every `fn` (`LazyLock::new(|| …)` in a `static`, under the static's name). In TypeScript it is a
  declaration, an arrow or function expression, or a method, named after itself, its variable, its
  property, or the call it is passed to (`it("adds a row")`). Everything inside it counts toward it,
  one nesting level deeper: a nested `fn`, closures, `.map` callbacks.
- **React components and custom hooks** are measured apart from the functions written directly in
  them. Each handler, effect or `.map` callback is a function of its own, such as `List.onClick`,
  held to the cap per function with nesting starting at zero; functions inside it count toward it. What is left is the
  component's own score. The file sum still counts everything, once. A component is a function
  declared under a capitalized name (directly, or through `memo` or `forwardRef`) with JSX in it; a
  hook is one declared as `use` and a capital letter or digit. Neither counts as one when it is itself
  inside a function. Everything else, an object of closures for example, is one function.
  SonarSource's JavaScript rule (S3776) goes further and caps every function on its own score, in a
  component or not. Here the closures of an ordinary function stay in its score.
- **Measured apart:** code outside every function, as `<module>`, and in `*.test.*` and `*.spec.*`
  files each test in a `describe` callback.
- **Not measured: what a macro is given.** The body of `tokio::select!` or of a `macro_rules!` is
  only tokens to the parser, so branches in it score 0. Keep such bodies to calls, and put the
  branching in functions.
- **Conditionals in JSX** count. `a && <X />` costs 1. A ternary costs 1 plus its nesting level, so
  one nested in another, or inside a `.map` callback, costs more.
- **`else if` costs more than in SonarSource's definition**, in both languages: arborist charges the
  `else` and the nested `if`. Prefer a `match`, a `switch` or a lookup in a `Record`.
- **A file that does not parse fails.** tree-sitter recovers from errors and arborist does not
  report them, so a broken file would score near 0. The gate parses first and refuses any error, in
  both languages. The TypeScript grammar does not know two valid forms: `export type * from "…"`
  (name the types instead) and `in`/`out` variance annotations. The Rust grammar does not know one:
  a borrow of a variable called `raw`, as in `f(&raw)` (use another name).
- **Exception lists:** `function.exceptions` (key `"path/to/file.rs::fn_name"`, with a `#N`
  suffix when one file has several functions of the same name) and `file.exceptions` (key: path),
  one pair in `RUST` and one in `SCRIPT`, in `crates/xtask/src/ratchet/complexity.rs`. Tolerance is
  +0.
- **No scripts outside the rules for `web/`.** The same scan fails when `web/src/` loads a
  script from outside `web/src/`, or the rest of `web/` one from outside `web/`: through `import`,
  `export … from`, `import()`, `require`, `import.meta.glob`, `vi.importActual`, a
  `<reference path>`, a worker, or `new URL("….ts", import.meta.url)`. It also fails on a file under `web/src/` that is not `.ts` or `.tsx`,
  and on a second `eslint.config.*`, which eslint would prefer for the files near it.
- **No code from outside `src/`.** The same scan fails on an `include!` of code, and on a
  `#[path]` module that resolves outside its crate's `src/`: either compiles code these caps never
  measure. A `#[path]` to a sibling inside `src/` (a `*_tests.rs` file) is fine, and so are
  `include_str!` and `include_bytes!`, which are data. Move the code into `src/` as a module.

## `ratchet:suppressions`

- **Measures:** the number of lint escape hatches in each file. In Rust that is `#[allow(`,
  `#![allow(`, `#[expect(` and `#![expect(`, plus each `allow(` or `expect(` inside a
  `cfg_attr(…)` (a suppression applied under a condition), however many lines it spans. In TS/JS it is `eslint-disable` (in any form),
  `oxlint-disable`, `@ts-ignore`, `@ts-expect-error` and `@ts-nocheck`, plus a comment that sets a
  rule (`eslint` followed by a rule name and a colon). Generated code is skipped.
- **eslint ignores its comments anyway.** `noInlineConfig` is on, so no comment in a script turns a
  rule off, and one that tries is a warning, which fails `lint:ui`. An exception belongs in
  `web/eslint.config.js`.
- **Cap:** zero per file.
- **Exception list:** `BASELINE` in `crates/xtask/src/ratchet/suppressions.rs`, which records each
  file's exact count.
- **Updating:** prefer fixing the lint. If a suppression is really warranted, use `#[expect(…,
  reason = "…")]` over `#[allow]`: `expect` warns when the lint stops firing, so it cannot outlive
  its reason. Then freeze the file at its new count, with a reason. Removing a suppression means
  lowering the count in the same commit. Otherwise the gate fails on slack.

## `ratchet:pins`

This one has no exception list. It is an equality check between files that each hold a copy of
the same pin:

- **rust:** `.mise/config.toml` `[tools].rust` = `.mise/mise.lock` `[[tools.rust]]` =
  `rust-toolchain.toml` `channel` = `Cargo.toml` `[workspace.package].rust-version` = `Dockerfile`
  `ARG RUST_VERSION`
- **pnpm:** `.mise/config.toml` `[tools].pnpm` = `web/package.json` `packageManager` =
  `web/package.json` `devEngines.packageManager.version` = `Dockerfile` `ARG PNPM_VERSION`. The
  same `devEngines` entry must also say `"onFail": "error"`, so `npm install` in `web/` fails.
- **node:** `.mise/config.toml` `[tools].node` = `Dockerfile` `ARG NODE_VERSION` =
  `desktop/e2e/Dockerfile` `ARG NODE_VERSION`, and it must satisfy the `>=` lower bound of
  `web/package.json` `engines.node`
- **playwright:** `web/package.json` `@playwright/test` = `web/e2e/Dockerfile`
  `FROM mcr.microsoft.com/playwright:vX.Y.Z-noble`, the image with the browsers of that version, =
  the same line of `desktop/e2e/Dockerfile`, the image in which the desktop app is started
- **digest:** every image that `desktop/e2e/Dockerfile` starts from has `@sha256:` and its digest after the tag. The
  packages of a release for Linux are built in there, and a tag is a name that can be given to another image. The
  digest moves by hand with the version: Docker goes by it and does not look at the tag beside it.
- **desktop:** `desktop/package.json` is compared by `desktop/tooling/package.test.ts` and not here:
  its pnpm, its node and every package that it shares with `web/package.json` are the same there
- **postgres:** `POSTGRES_TAG` in `crates/test-support/src/container.rs` = the image of `dev:db` in
  `.mise/config.toml` = the one in `compose.yaml`. The scripts under `scripts/ci/` read the constant.
- **panic:** no profile in `Cargo.toml` or `.cargo/config.toml` has `panic = "abort"`. The server catches
  panics of the document engine and of the stemmer.
- **soak:** every `minimumReleaseAge` in `.renovaterc.json5` (`"3 days"`) matches
  `web/pnpm-workspace.yaml` and `desktop/pnpm-workspace.yaml` `minimumReleaseAge` (`4320` minutes).
  If they disagree, Renovate opens PRs that pnpm then refuses to install.

**Updating:** change every copy in one commit. Renovate groups each tool's pins into a single PR
("rust toolchain", "node", "pnpm") for this reason. If a pin turns up in a new file, add it to
`crates/xtask/src/ratchet/pins.rs` and to the matching group in `.renovaterc.json5`.

## `ratchet:sql`

- **Measures:** every use of sqlx's `AssertSqlSafe` in any `.rs` file, tests included. Lines that
  start with `//` are skipped. sqlx accepts a string literal as a statement and refuses a runtime
  string unless it is wrapped in that type, so each use is a place where an injection is possible.
- **Also refuses:** `SET CONSTRAINTS` in the sources and the migrations, tests excepted. The trigger
  that checks the access list of every changed page looks at the whole workspace once when there are
  many, and counts on running at the `COMMIT`, after the last change.
- **Allowed files:** `ALLOWED` in `crates/xtask/src/ratchet/sql.rs`, each with the reason it is
  safe there. A use in any other file fails, and so does an entry whose file no longer uses it.
- **Updating:** write the statement as a literal and `.bind(..)` the values. Add a file only when
  Postgres takes no parameter in that position (`CREATE DATABASE`) or the file is the one place
  that assembles statements from literal parts.
- **Banned in `clippy.toml`:** the other ways to run a runtime string. `sqlx::QueryBuilder` builds
  one; `copy_in_raw` and `copy_out_raw`, on a connection or a pool, take a plain `&str`; and a leaked
  `String`, `Box` or `Vec` passes for a literal.
- **For reviewers:** a string built at run time and kept in a `static` `OnceLock` or `LazyLock` is a
  `&'static str` as well, and no gate sees it. Look for one that ends up in a query.

## `ratchet:waits`

- **Measures:** every fixed wait in test code, for each file, and the cap is zero. In Rust that is a call of
  `sleep` or `sleep_until`, Postgres' `pg_sleep` in a statement included. In TypeScript and JavaScript it is
  Playwright's `waitForTimeout`, a timer that a promise waits for and that is set for longer than no time, and a
  call of `pause(…)`. A promise goes from the line with `new Promise` to the next line that is indented no further.
  A timer outside of one only runs something later, and nobody waits there: a timer that lets go of something which a
  test waits for by another way is not seen, so do not write one. Lines that are comments are skipped, and so is the
  deadline of a test (`test.setTimeout`).
- **Test code** is what never ships: `crates/e2e`, `crates/test-support`, the mocks, every `tests` folder and
  `*_tests.rs`, in a source file what follows `#[cfg(test)]` and its `mod`, and in `web/` the folders `e2e`,
  `tooling` and `src/test`, every `*.test.*` and `*.spec.*`, and the helpers of tests: a folder `testing`, and a
  file `testing.*` or `*-testing.*`.
- **Two lists** in `crates/xtask/src/ratchet/waits_kept.rs`, each with exact numbers and a reason. `ALLOWED` is
  short: the passing of real time is what is tested there, or it is the one helper that looks again after a moment.
  `OWED` is what has not been turned into a wait for the thing itself yet. A file may have what both say together,
  and not one more or fewer: the [shared rules](#the-shared-rules-for-frozen-exceptions) hold for that sum. Unlike
  the other lists, these two did not start empty.
- **Updating:** a new wait fails with what to use instead ([How a test waits](testing.md#how-a-test-waits)). When
  a wait goes, lower the number in the same commit, or take the entry out. `OWED` only gets shorter, and nothing is
  added to `ALLOWED` to get a red gate through.

## `ci:parity`

- **Checks:** the set of tasks that `.github/workflows/ci.yaml` runs as `mise run` steps equals
  `[tasks.ci].depends` in `.mise/config.toml`, in both directions. If either set is empty, the
  check fails.
- **Set-up tasks** are left out of that comparison: `SETUP_TASKS` in `crates/xtask/src/ci_parity.rs`
  lists the steps that only prepare something for another job or for the [caches](ci.md#caches). It fails on an entry that `ci.yaml` does not run or that is in `depends` as well. A task
  that can find a fault in the code is a gate and does not go in that list.
- **Also checks:** the workflow's job shape. Every job that runs a gate must be in the
  `needs:` of the `ci` job (the required status check), the `ci` job must go over the result of
  every job it needs in a `for result in …` loop that starts with
  `if [ "$result" != "success" ]; then` and runs `exit 1` in that branch, and `continue-on-error`
  may not appear anywhere in the file. Each would let a gate go red without turning the required
  check red.
- **The form of a step:** a task is run as `run: mise run <task>` with nothing after it, because
  `mise run x || true` or a script around it can lose the failure. A step has no `if:`, unless
  it only moves files (`actions/cache/save`, `actions/upload-artifact`) or is the second look of `changes` (below), and
  nothing sets `shell:`.
- **Shared gates:** where several jobs share the tests of a gate, `ZETTEL_SHARD` is
  `${{ strategy.job-index }}/${{ strategy.job-total }}` and nothing else, so that no number written by hand leaves
  tests out.
- **A job that is left out:** a job with a gate has no `if:` of its own, because `ci` fails for every commit that such a
  job does not run for. The one exception has one form (`crates/xtask/src/ci_left_out.rs`): the job `changes` says in an
  output named as the job whether there is something for it to test, the job needs `changes` and has the condition
  `needs.changes.outputs.<job> == 'yes'`, and `ci` needs `changes` too and takes the job for passed only if the run is for
  a pull request or a tag, `changes` has succeeded, has said `no`, and the job was skipped. Any other text for that is no check of
  the job at all. So a job that should have run and did not fails `ci`, like one that failed, and on `main` every job that
  did not run does. [ci.md](ci.md#jobs) says which jobs these are.
- **The job that leaves jobs out** (`changes`) is held whole, to the letter (`crates/xtask/src/ci_decider.rs`), because
  the tests of what it runs are in the jobs that it can turn off. It has the keys `name`, `runs-on`, `timeout-minutes`,
  `outputs` and `steps` and no other, so no `env`. Its outputs are what the step of each job said, under the name of the
  job. Its steps are the checkout with two commits, the set-up, and for each job two more: `run: mise run ci:<job>:changed`
  under the id of the job, and a step with `if: steps.<job>.outputs.<job> == 'no'` that asks git whether the pull request
  changes what makes the answer, and fails if it does. Only the version of the checkout is free. The task itself, in
  `.mise/config.toml`, is a description, `dir` and `run` with the two values that `ASKED` names, and nothing else. A job
  that may be left out and is not in `ASKED` fails. That second step is the one step beside those that move files which
  may have an `if:`, by its command to the letter.
- **Publishing:** a job with one of `PUBLISH_TASKS` needs `ci`, has the condition for `main` and releases, and
  runs no gate. No other job has a permission to write.
- **Misplaced workflows:** a file in `.github/workflows/` that is not `*.yaml` fails, because `lint:workflows` would
  not read it. So does one in a folder there, which GitHub does not read.
- **Why:** `mise run ci` promises "if this passes locally it passes in CI". A gate added to only one
  side breaks that promise without anyone noticing.
- **Updating:** a new gate is a new task, one step in `ci.yaml`, and one entry in `depends`, all
  added together. A new job goes in the `ci` job's `needs:` and its result in that job's loop.

## Best practices the tooling enforces

Only what fails a gate is listed. The gate is in brackets.

**Rust**

- No `unwrap`, `expect`, `panic!`, `dbg!` or `print*!` outside tests, and no `unreachable!`,
  `todo!` or `unsafe` anywhere (`lint:rust`).
- No integer `as` cast that can lose data, and no error dropped with `map_err(|_| …)` or a bare
  `.ok();` (`lint:rust`).
- No detached task and no unbounded channel (`lint:rust`; the bans are in `clippy.toml`).
- SQL is a string literal (`ratchet:sql`), and only the database crates depend on `sqlx`
  (`check:deny`).
- No unused dependency (`lint:rust`).
- Docs build without warnings and doc examples run (`check:docs`).
- Every `match` on an enum names its variants; no wildcard arm (`lint:rust`).
- Every crate inherits the workspace lints (`ratchet:test`), and none is silenced
  (`ratchet:suppressions`).
- Functions and files stay under the caps above (`ratchet:complexity`, `ratchet:lines`).
- Every type in the OpenAPI document has a ts-rs export and the reverse, and `bigint` and `any` never
  appear in one (`test:rust`, in `crates/server/tests/wire_types.rs`).
- Anything on the wire that is named like an id (`id`, `ids`, `*_id`, `*_ids`, `*Id`, `*Ids`) or has
  `format: uuid` is a `wire_id!` type, and an alias of a plain type is a `wire_name!` type
  (`test:rust`, same file).
- The documented length and `pattern` of a `wire_name!` type accept what the server accepts
  (`test:rust`, for every character there is).

**TypeScript**

- `strict`, plus unchecked index access, exact optional properties, bracket access for index
  signatures, erasable syntax only (no `enum`, `namespace` or parameter properties), and no unused or
  unreachable code (`check:types`; the options are in `web/tsconfig.base.json`).
- No type assertion but `as const`, no `!`, no `any`, explicit or implied. `src/api/boundary.ts`
  is the one module that may assert or name `__brand`, and only it and `client.ts` may declare a
  type predicate (`lint:ui`). Two ways to claim an id remain: an overload signature that the
  implementation does not keep, and `Object.assign` of an existing id onto another string.
- A `switch` over a union has a case for each member and no `default` (`lint:ui`).
- No promise is left unhandled or passed where `void` is expected (`lint:ui`).
- Hooks follow the rules of hooks, and JSX passes the strict accessibility rules (`lint:ui`).
- Outside `src/api/client.ts`, UI code does not name `fetch`, `XMLHttpRequest`, `WebSocket`,
  `EventSource`, `WebTransport` or `sendBeacon`, as a global or as a property of any object, and no UI
  code imports one of the HTTP client packages listed in `web/tooling/http-clients.js` (`lint:ui`). This
  stops the usual ways, not every way: a package that is not on the list, a computed property name or
  a URL in markup gets through.
- `request` takes only the routes of the API, each with its own path, query, body and answer
  (`check:types`). The table is generated from the OpenAPI document (`check:gen`).
- `web/src/` is in layers, `lib` ← `ui`, `api` ← `features` ← `app`, and a feature imports another only
  through its `index.ts` (`lint:ui`).
- Every error code has a behaviour in the UI, and no other code has one (`check:types`).
- API types come only from the generated files, through `src/api/types.ts`, which alone imports its parts (`lint:ui`, `test:ui`).
- A response is trusted to have its type only in `client.ts`; nothing else may import `responseBody`
  (`lint:ui`).
- The code of each screen is fetched through `fetched` in `src/app/code.ts` (`lint:ui`), and a test
  that ends waits for what is still under way (`test:ui`, `src/test/rest.test.ts`).
- `web/src/` loads scripts only from `web/src/`, the rest of `web/` only from `web/`, and `web/src/`
  holds only `.ts` and `.tsx` (`ratchet:complexity`).
- Functions and files stay under the caps above (`ratchet:complexity`, `ratchet:lines`).

`web/tooling/` holds the tests that show the eslint and compiler settings failing on bad code. Add a
case there with each new rule.
