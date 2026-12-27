# CI

CI runs on Gitea Actions, on self-hosted runners. The workflows are in `.gitea/workflows/`:

| File            | What it does                                                 | Required |
| --------------- | ------------------------------------------------------------ | -------- |
| `ci.yaml`       | every gate of `mise run ci`, and publishing after them       | yes      |
| `pr-title.yaml` | the pull request title is a Conventional Commit (`pr:title`) | yes      |

Gitea ignores `.github/workflows/` as soon as `.gitea/workflows/` exists, so a workflow left there
never runs. `ci:parity` fails when it finds one.

## Jobs

| Job       | Runner              | What it runs                                                                                                   |
| --------- | ------------------- | -------------------------------------------------------------------------------------------------------------- |
| `lint`    | `duck-runner-big`   | linters, the Helm chart, ratchets, parity, clippy, codegen drift, docs, cargo-deny                             |
| `build`   | `duck-runner-huge`  | compiles the Rust tests once, into the cache                                                                   |
| `test`    | `duck-runner-big`   | `test:rust` with what `build` compiled, against a Postgres container                                           |
| `web`     | `duck-runner-big`   | formatting, the title search as WebAssembly, eslint, tsc, vitest, the UI build and its size, the Renovate file |
| `image`   | `duck-runner-big`   | builds the container image, smoke-tests it, runs the browser tests and restores a backup                       |
| `ci`      | `duck-runner-small` | fails unless every job above succeeded: the one required status check                                          |
| `publish` | `duck-runner-small` | after `ci`, and only for a push: gives the tested image its names, and publishes the Helm chart                |

The runner classes differ in memory: small has 4 GiB (nothing that compiles), big 12 GiB, huge 20 GiB.
Their labels are declared for actionlint in `.gitea/actionlint.yaml`. `CARGO_BUILD_JOBS` is 4 and debug
info is line tables only, because a pod sees all of its node's CPUs and one rustc for each would outgrow
its memory.

A job runs in an Ubuntu container of its own, with a docker daemon next to it. That daemon is remote
(`DOCKER_HOST`, over TLS). It cannot see the job's files, so there are no bind mounts and no host
networking, and a file gets into a container through `docker cp` or an image. A port that a container
publishes is reachable on `localhost`. Docker needs no plugin for Compose:
`test:restore` uses the one that mise installs (`ci:compose`). The registry credentials are mounted read-only at
`DOCKER_CONFIG`, so a job that builds an image or logs in to a registry first runs
`mise run ci:docker-config`, which gives its later steps a writable copy.

Every gate is one step that runs one mise task, so CI and `mise run ci` cannot differ. The other
steps only prepare the job. They are the `ci:*` tasks and `web:install`, listed as `SETUP_TASKS` in
`crates/xtask/src/ci_parity.rs`; the details of `ci:parity` are in
[ratchets.md](ratchets.md#ciparity).

## What is published

Only a push publishes something: one to `main`, or the tag of a release, which is a bare version such as `1.2.3`. It goes to the
registry of this forge, or to the one in the variable `REGISTRY`.

|       | A push to `main`                                       | The tag `1.2.3`                   |
| ----- | ------------------------------------------------------ | --------------------------------- |
| Image | `perf3ct/zettel:main-1a2b3c4` (the commit) and `:main` | `perf3ct/zettel:1.2.3`, `:latest` |
| Chart | `perf3ct/charts/zettel:1.2.4-main.57` (the run)        | `perf3ct/charts/zettel:1.2.3`     |

**The image that is published is the one that was tested**, byte for byte:

1. `image` builds it once, from nothing, and keeps it in `target/image`. The smoke test and the browser tests run what was loaded from there.
2. Then `ci:image:push` puts it into the registry under its digest alone, without a name. It first compares it with the one that docker has.
3. `publish` starts when every other job has succeeded. `publish:image` gives that digest its names. It builds nothing.
4. `publish:chart` makes sure that the registry has this image under this name, and only then packages the chart. The digest is in the chart, as its default
   image, so a chart always installs what was tested with it.

If one of the jobs fails, the image stays behind in the registry without a name. The forge lists it by its digest, and no chart and no tag leads to it.

The chart of `main` has the last released version with one more at the end, `-main.` and the number of the run. So it sorts after that release and before the
next one, and a later run sorts after an earlier one. Before the first release it is `0.1.0-main.57`. `main` and `latest` never go back: not when an older run ends
after a newer one, and not when an older version gets a correction.

**To run it again** after the registry was away, use "Re-run failed jobs". A run that starts all over builds another image, and moves the names of this commit to it.

**A release** needs nothing but its tag on a commit: `git tag 1.2.3 && git push origin 1.2.3`. Whoever may push tags can make one, so protect the pattern
`*.*.*` in the settings of the repository, as `main` is.

**The platform** is `linux/amd64`. For another one, add it to `--platform` in `scripts/ci/image-build.sh`, and give the builder a machine or an emulator for it. The rest
passes on whatever the build made. The tests run on the platform of the runner.

**The library of the chart** is in the repository, in `deploy/helm/zettel/charts/`, so neither a gate nor an installation depends on another registry. Renovate
proposes new versions, and somebody has to read them. By hand it is: change the version in `Chart.yaml` and in `deploy/examples/flux-app-template.yaml`, then

```sh
helm dependency update deploy/helm/zettel
mise run lint:helm
```

### Old images

CI deletes none. Every push to `main` adds an image, of which about 14 MB are new each time, and a chart of 180 kB. The forge can clean up by itself, with a
rule under the settings of the owner → **Packages → Cleanup rules**, for the type _Container_:

- keep the 30 most recent versions, and those that match `(charts/)?zettel/(main|latest|\d+\.\d+\.\d+)`;
- remove those that match `(charts/)?zettel/(.*main[-.].*|sha256:.*)` and are older than 30 days;
- **apply the patterns to the full package name.** A rule is for all packages of the owner, and would take away the ones of other projects otherwise.

The preview there shows what it would delete. Whoever still runs an image that is gone gets no new pod when a machine fails, so leave enough time for updates.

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
`main` uses. It could make a test pass there. It cannot get into what is published:

- Crates are safe regardless, because cargo checks each against `Cargo.lock`. The other objects are not
  checked again after they are restored.
- Nothing that runs code from npm sees the cache credentials. It runs in the `web` job, where only the steps
  that talk to the bucket get them, and inside the image build, which never does. The `web` job compiles
  some Rust too, and does it without sccache for this reason.
- The `web` job never holds the token of the crates.io mirror either. `ci:cargo-mirror` leaves it in
  `CARGO_HOME`, where every later step can read it, and such a token may be allowed to publish crates.
  That job gets its crates from the cache or from crates.io.
- **Nothing that is published is built from this cache.** For a push, the image job builds with `--no-cache`, in a
  builder that it has just made, and gets neither the cache credentials nor the mirror for that. It writes `main`'s layers into the cache only
  after the image has left. The `publish` job installs its tools from `.mise/mise.lock`.

The password of the registry reaches two places: the step that pushes the image after all its tests, and the job `publish`. For a pull request the
first one gets empty text, and the second does not run.

### Retention

CI deletes nothing but broken objects. The bucket needs a clean-up policy, which lives outside this
repository with the S3 server. It must name every prefix in the table above, and a new prefix must be
added there too. An object is written once and not touched when it is used, so its age says nothing
about whether it is still needed. For `artifacts/nextest/`, `tools/mise/`, `tools/rustup/`, `crates/`
and `web/node_modules/` keep the newest few of each. For `sccache/` and `buildx/` keep two weeks. A
missing object is only a slower job.

## Settings

Under Settings → Actions, of the repository or of its owner:

| Name                                              | Kind             | Used for                                                                                                   |
| ------------------------------------------------- | ---------------- | ---------------------------------------------------------------------------------------------------------- |
| `S3_CACHE_ENDPOINT`                               | secret           | the S3 server of the cache, as a URL or a host the runners reach                                           |
| `S3_SECRET_ACCESS_KEY_ID`, `S3_SECRET_ACCESS_KEY` | secret           | read and write access to the bucket `zettel-ci-cache`                                                      |
| `CARGO_MIRROR_INDEX`, `KELLNR_TOKEN`              | variable, secret | the crates.io mirror                                                                                       |
| `MISE_GITHUB_TOKEN`                               | secret           | a github.com token with no scopes, against its rate limit                                                  |
| `REGISTRY_USERNAME`, `REGISTRY_PASSWORD`          | secret           | an account of the registry, and its token with the scope `write:package`. The token of the job cannot push |
| `REGISTRY`                                        | variable         | another registry than this forge's own                                                                     |

Only `REGISTRY_PASSWORD` has to be there, or a push to `main` fails when it comes to publishing. Without the others CI is slower.
