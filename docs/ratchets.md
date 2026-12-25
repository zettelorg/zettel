# Ratchets

A ratchet is a CI gate that lets a number move in one direction only. Each one has a cap, and an
exception list for the rare case where the cap is genuinely wrong for one file or function. The
exception list holds **frozen numbers**: the exact current value, plus a reason.

All of them live in `crates/xtask` and run through mise:

| Task                            | What it checks                                              |
| ------------------------------- | ----------------------------------------------------------- |
| `mise run ratchet:lines`        | no source file over 1000 lines                              |
| `mise run ratchet:complexity`   | cognitive complexity: function <= 25, file **sum** <= 200   |
| `mise run ratchet:suppressions` | per-file lint-suppression count may only fall               |
| `mise run ratchet:pins`         | toolchain pins and the supply-chain soak agree across files |
| `mise run ratchet`              | all four                                                    |
| `mise run ratchet:test`         | the ratchets' own unit tests                                |
| `mise run ci:parity`            | `ci.yml` and `[tasks.ci].depends` run the same set of tasks |

Exit codes are the same for all of them: `0` pass, `1` violation, `2` layout or tool error (a
missing file, an unparseable config). A layout error is never treated as a pass.

## The shared rules for frozen exceptions

`lines`, `complexity` and `suppressions` share one policy (`crates/xtask/src/ratchet/frozen.rs`).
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

**Why slack fails.** If a file shrinks from 1200 lines to 1100 and the entry still says 1200,
there are now 100 lines of headroom that anyone can grow back into without the gate noticing. The
improvement is only kept if the number moves with it. Failing on slack forces that edit into the
same commit as the improvement. That is the "ratchet" part: every improvement becomes the new
ceiling.

**Why stale fails.** An entry that outlives its fix would let the next change push that file back
over the cap without anyone noticing.

All exception lists **ship empty**. Keep them that way where you can. Adding an entry should be
rare enough that a reviewer asks about it.

Each ratchet also has a `MIN_SCANNED` floor. A scan that finds fewer files than that is treated as
broken (wrong root, broken git listing), not as clean. That stops the gate passing when it has
checked nothing. Raise the floor as the repo grows.

## `ratchet:lines`

- **Measures:** physical lines (comments and blanks included) of every file that is tracked or
  untracked-but-not-ignored (`git ls-files --cached --others --exclude-standard`) with extension
  `rs ts tsx js jsx mjs cjs css`. Generated code under `web/src/api/generated/` is skipped. Any
  governed file that contains a NUL byte also fails, and that cannot be excepted: git would treat
  the file as binary and drop it from every diff.
- **Cap:** 1000 lines, inclusive.
- **Exception list:** `EXCEPTIONS` in `crates/xtask/src/ratchet/lines.rs`.
- **Updating:** split the file along a seam that already exists. Only freeze it if splitting is
  genuinely wrong. When a frozen file shrinks, lower its number in the same commit.

## `ratchet:complexity`

- **Measures:** cognitive complexity (SonarSource's definition) of every function in every
  `crates/*/src/**/*.rs`. Crates are discovered from the git listing, not from a hand-kept list,
  because a hand-kept list goes out of date and quietly skips new crates. It uses the
  [`arborist-metrics`](https://crates.io/crates/arborist-metrics) crate, which parses with
  tree-sitter. This gate therefore builds only xtask, never the workspace, so it runs in the
  cheap `static` CI job.
- **Not clippy.** clippy's `cognitive_complexity` lint was measured to be badly off: a flat `match`
  dispatch scores 112 in clippy and 3 in arborist, and clippy's score followed raw line count more
  than branching. Do not enable that lint as a gate. The `cognitive-complexity-threshold` in
  `clippy.toml` does nothing unless someone opts into the lint.
- **Caps:** each function <= 25. Each file: the **sum** of its functions' scores <= 200.
- **The file cap is a sum.** Moving code into a helper function in the same file does not lower it,
  because the helper's score still counts toward the same file. To bring a file under the cap,
  move code into a sibling module. To bring a function under its cap, extracting a helper does
  work.
- **Exception lists:** `FUNCTION_EXCEPTIONS` (key `"crates/x/src/file.rs::fn_name"`, with a `#N`
  suffix when one file has several functions of the same name) and `FILE_EXCEPTIONS` (key: path).
  Both are in `crates/xtask/src/ratchet/complexity.rs`. Tolerance is +0.
- **No code from outside `src/`.** The same scan fails on an `include!` of code, and on a
  `#[path]` module that resolves outside its crate's `src/`: either compiles code these caps never
  measure. A `#[path]` to a sibling inside `src/` (a `*_tests.rs` file) is fine, and so are
  `include_str!` and `include_bytes!`, which are data. Move the code into `src/` as a module.

## `ratchet:suppressions`

- **Measures:** the number of lint escape hatches in each file. In Rust that is `#[allow(`,
  `#![allow(`, `#[expect(` and `#![expect(`, plus each `allow(` or `expect(` inside a
  `cfg_attr(…)` (a suppression applied under a condition), however many lines it spans. In TS/JS it is `eslint-disable` (in any form),
  `oxlint-disable`, `@ts-ignore`, `@ts-expect-error` and `@ts-nocheck`. Generated code is skipped.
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

- **rust:** `.mise/config.toml` `[tools].rust` = `rust-toolchain.toml` `channel` = `Dockerfile`
  `ARG RUST_VERSION`
- **pnpm:** `.mise/config.toml` `[tools].pnpm` = `web/package.json` `packageManager` =
  `web/package.json` `devEngines.packageManager.version` = `Dockerfile` `ARG PNPM_VERSION`. The
  same `devEngines` entry must also say `"onFail": "error"`, so `npm install` in `web/` fails.
- **node:** `.mise/config.toml` `[tools].node` = `Dockerfile` `ARG NODE_VERSION`, and it must satisfy
  the `>=` lower bound of `web/package.json` `engines.node`
- **soak:** every `minimumReleaseAge` in `.renovaterc.json5` (`"3 days"`) matches
  `web/pnpm-workspace.yaml` `minimumReleaseAge` (`4320` minutes). If the two disagree, Renovate
  opens PRs that pnpm then refuses to install.

**Updating:** change every copy in one commit. Renovate groups each tool's pins into a single PR
("rust toolchain", "node", "pnpm") for this reason. If a pin turns up in a new file, add it to
`crates/xtask/src/ratchet/pins.rs` and to the matching group in `.renovaterc.json5`.

## `ci:parity`

- **Checks:** the set of tasks that `.github/workflows/ci.yml` runs as `mise run` steps equals
  `[tasks.ci].depends` in `.mise/config.toml`, in both directions. If either set is empty, the
  check fails.
- **Also checks:** the workflow's job shape. Every job with a `mise run` step must be in the
  `needs:` of the `ci` job (the required status check), and `continue-on-error` may not appear
  anywhere in the file. Either would let a gate go red without turning the required check red.
- **Why:** `mise run ci` promises "if this passes locally it passes in CI". A gate added to only one
  side breaks that promise without anyone noticing.
- **Updating:** a new gate is a new task, one step in `ci.yml`, and one entry in `depends`, all
  added together. A new job goes in the `ci` job's `needs:` and its result in that job's check.
