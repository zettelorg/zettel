# CI

CI runs on Gitea Actions, on self-hosted runners. The workflows are in `.gitea/workflows/`:

| File                      | What it does                                                 | Required |
| ------------------------- | ------------------------------------------------------------ | -------- |
| `ci.yaml`                 | every gate of `mise run ci`                                  | yes      |
| `pr-title.yaml`           | the pull request title is a Conventional Commit (`pr:title`) | yes      |
| `claude-code-review.yaml` | an AI review of the pull request                             | no       |

Gitea ignores `.github/workflows/` as soon as `.gitea/workflows/` exists, so a workflow left there
never runs. `ci:parity` fails when it finds one.

## Jobs

| Job     | Runner              | What it runs                                                                                                   |
| ------- | ------------------- | -------------------------------------------------------------------------------------------------------------- |
| `lint`  | `duck-runner-big`   | linters, ratchets, parity, clippy, codegen drift, docs, cargo-deny                                             |
| `build` | `duck-runner-huge`  | compiles the Rust tests once, into the cache                                                                   |
| `test`  | `duck-runner-big`   | `test:rust` with what `build` compiled, against a Postgres container                                           |
| `web`   | `duck-runner-big`   | formatting, the title search as WebAssembly, eslint, tsc, vitest, the UI build and its size, the Renovate file |
| `image` | `duck-runner-big`   | builds the container image, smoke-tests it and runs the browser tests; nothing is pushed                       |
| `ci`    | `duck-runner-small` | fails unless every job above succeeded: the one required status check                                          |

The runner classes differ in memory: small has 4 GiB (nothing that compiles), big 12 GiB, huge 20 GiB.
Their labels are declared for actionlint in `.gitea/actionlint.yaml`. `CARGO_BUILD_JOBS` is 4 and debug
info is line tables only, because a pod sees all of its node's CPUs and one rustc for each would outgrow
its memory.

A job runs in an Ubuntu container of its own, with a docker daemon next to it. That daemon is remote
(`DOCKER_HOST`, over TLS). It cannot see the job's files, so there are no bind mounts and no host
networking, and a file gets into a container through `docker cp` or an image. A port that a container
publishes is reachable on `localhost`. The registry credentials are mounted read-only at
`DOCKER_CONFIG`, so a job that builds an image or logs in to a registry first runs
`mise run ci:docker-config`, which gives its later steps a writable copy.

Every gate is one step that runs one mise task, so CI and `mise run ci` cannot differ. The other
steps only prepare the job. They are the `ci:*` tasks and `web:install`, listed as `SETUP_TASKS` in
`crates/xtask/src/ci_parity.rs`; the details of `ci:parity` are in
[ratchets.md](ratchets.md#ciparity).

## The cache

CI keeps what it built or downloaded in an S3 bucket, `zettel-ci-cache`, on the server that the secret
`S3_CACHE_ENDPOINT` names. Each key is a hash of everything that decides the content, so a change is a
miss and never a stale hit.

| Prefix              | What it holds                                                 | Task                               |
| ------------------- | ------------------------------------------------------------- | ---------------------------------- |
| `sccache/`          | compiled crates, one object per rustc call                    | `ci:cache:setup`                   |
| `artifacts/nextest` | the compiled Rust tests and the test Postgres's start program | `ci:tests:build`, `ci:tests:fetch` |
| `tools/mise`        | the tools mise installed                                      | `ci:tools`                         |
| `tools/rustup`      | the Rust toolchain                                            | `ci:tools`                         |
| `crates/`           | every crate in `Cargo.lock`, as downloaded                    | `ci:crates`                        |
| `web/node_modules`  | `web/node_modules`                                            | `ci:web:restore`, `ci:web:save`    |
| `buildx/`           | the layers of the image build, per branch                     | `build:image`                      |

**The cache may make a job faster and is not to make one fail.** The first step that wants it checks that
the server answers and accepts the credentials. If not, it warns, and the job goes on without a cache:
tools, crates and packages are downloaded, and everything is compiled in the job that needs it. The
same happens without the secrets, on a fork's pull request and in a local run. An object that does not
unpack is deleted and rebuilt.

A server that stalls, or is very slow, costs time before that. An object gets 90 seconds, and the first
that takes longer turns the cache off for the rest of the job. The image build gets 15 minutes with the
layer cache before it starts again without, and 5 minutes to write it. **sccache has no such limit.**
When the server stalls in the middle of a compile, sccache waits up to a minute for each crate, and
the job can run into its time limit and fail. Run it again: its first step then finds the server down.

`mise-action`'s own cache is off. It lives on a disk that all repositories on the runner share.

**Crates through a mirror.** When the variable `CARGO_MIRROR_INDEX` (a sparse index, written
`sparse+https://<host>/<path>/`) and the secret `KELLNR_TOKEN` are both set and the mirror answers,
`ci:cargo-mirror` makes cargo download from it, in the image build and in every job that compiles Rust
but `web` ([Trust](#trust)). Otherwise crates come from crates.io. `Cargo.lock` holds the checksum of
every crate, so a mirror cannot change what is compiled.

### Trust

**Whoever can push a branch to this repository can read all its secrets.** A pull request runs the
workflow files of its own branch, so one that edits them can print or send away every secret that the
repository has, those it inherits from its owner included, before anyone has reviewed it. Masking in the
log does not prevent that. So give write access only to people who may have the secrets, and give each
token the narrowest scopes that work ([Settings](#settings)). A pull request from a fork gets no
secrets.

For the cache this means that someone with write access can also plant an object that a later run on
`main` uses. Those runs only test: they publish nothing.

- Crates are safe regardless, because cargo checks each against `Cargo.lock`. The other objects are not
  checked again after they are restored.
- Nothing that runs code from npm sees the cache credentials. It runs in the `web` job, where only the steps
  that talk to the bucket get them, and inside the image build, which never does. The `web` job compiles
  some Rust too, and does it without sccache for this reason.
- The `web` job never holds the token of the crates.io mirror either. `ci:cargo-mirror` leaves it in
  `CARGO_HOME`, where every later step can read it, and such a token may be allowed to publish crates.
  That job gets its crates from the cache or from crates.io.
- **Nothing that is published may be built from this cache.** A release workflow has to install its
  tools cold, compile without sccache, build the image with `--no-cache`, and never see the cache
  credentials.

### Retention

CI deletes nothing but broken objects. The bucket needs a clean-up policy, which lives outside this
repository with the S3 server. It must name every prefix in the table above, and a new prefix must be
added there too. An object is written once and not touched when it is used, so its age says nothing
about whether it is still needed. For `artifacts/nextest/`, `tools/mise/`, `tools/rustup/`, `crates/`
and `web/node_modules/` keep the newest few of each. For `sccache/` and `buildx/` keep two weeks. A
missing object is only a slower job.

## Claude review

`claude-code-review.yaml` runs Claude Code on every pull request that is ready for review, as the bot
account `claude`. It keeps one summary comment up to date and posts its findings on their lines. A push
to the pull request is reviewed incrementally. It skips drafts, Renovate's pull requests, changes to
generated files only, and any pull request with `[skip-review]` in its title or body.

Its instructions are in `.gitea/prompts/` and are read from the pull request's base branch, so an edit of
those files does not change how that pull request is judged. **That protects the prompts and nothing
else.** The workflow itself runs as the branch has it: a pull request that edits
`claude-code-review.yaml` can drop the review, change its rules or post a verdict of its own. The review
is advice, and a change to `.gitea/` needs a human to read it. To try a new rubric, start the workflow by
hand with `pr_number` and `rubric_ref`; the comments it posts are real.

The model reads the checkout and nothing else. It has the tools Read, Grep, Glob and Task, and no shell,
because text in a pull request could make it publish a token it can reach:

- The diff and its own earlier findings are put into the checkout, in `.review-input/`, by a step that
  runs before it, and every write to the forge is a step that runs after it. It needs no forge command.
- The action writes the bot's token into the URL of git's `origin`. A step moves the git directory to
  the runner's temporary directory first, where the model may not read, so the checkout has no token.

## Settings

Under Settings → Actions, of the repository or of its owner:

| Name                                              | Kind             | Used for                                                         |
| ------------------------------------------------- | ---------------- | ---------------------------------------------------------------- |
| `S3_CACHE_ENDPOINT`                               | secret           | the S3 server of the cache, as a URL or a host the runners reach |
| `S3_SECRET_ACCESS_KEY_ID`, `S3_SECRET_ACCESS_KEY` | secret           | read and write access to the bucket `zettel-ci-cache`            |
| `CARGO_MIRROR_INDEX`, `KELLNR_TOKEN`              | variable, secret | the crates.io mirror                                             |
| `MISE_GITHUB_TOKEN`                               | secret           | a github.com token with no scopes, against its rate limit        |
| `CLAUDE_BOT_TOKEN`                                | secret           | the review: an access token of the `claude` account              |
| `CLAUDE_CODE_OAUTH_TOKEN`                         | secret           | the review: a `claude setup-token` token                         |

Only the last two are needed for something to work at all, and only for the review.

`CLAUDE_BOT_TOKEN` is readable by everyone with write access ([Trust](#trust)), so keep it small:

- **Scopes:** `write:issue` (the summary comment), `read:repository` and `read:user`. No others. Without
  `write:repository` Gitea refuses the comments on single lines, and the findings are listed in the
  summary instead. That scope would let whoever holds the token push to every repository that the
  account can write to.
- **Account:** a token reaches every repository that its account reaches. Make `claude` a collaborator
  of the repositories it reviews and of nothing else, and not an administrator.

The review's actions come from a private repository of the same owner, which has to be listed under the
owner's Settings → Actions → General → Cross-Repository Access.
