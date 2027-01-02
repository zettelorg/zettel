# CI

CI runs on GitHub Actions, on GitHub's own runners (`ubuntu-24.04`: 4 processors, 16 GB of memory). The desktop app is
also built and started on `macos-15` and `windows-2025`, for `main` and for a pull request that changes something of it. The workflows are in `.github/workflows/`:

| File                   | What it does                                                              | Required |
| ---------------------- | ------------------------------------------------------------------------- | -------- |
| `ci.yaml`              | every gate of `mise run ci`, and publishing after them                    | yes      |
| `pr-title.yaml`        | the pull request title is a Conventional Commit (`pr:title`)              | yes      |
| `release-please.yaml`  | keeps the pull request of the next release, and tags it when it is merged | no       |
| `desktop-release.yaml` | after the gates of `main`, for the commit of a release: the desktop app   | no       |
| `cli-release.yaml`     | the same for the command line, `ztl`                                      | no       |
| `retry.yaml`           | starts a run for `main` again when GitHub had no machine for a job        | no       |

`ci.yaml` runs for every pull request, for a push to `main`, for the tag of a release, and when somebody starts it by hand.
A new push to a pull request ends the run of the one before it. Each push to `main` keeps its own.

## Jobs

| Job              | What it runs                                                                                                                               | Without caches | With them    |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------ | -------------- | ------------ |
| `lint`           | linters, the Helm chart, ratchets, parity, the lockfile, cargo-deny, the script of a desktop release                                       | 1:00           | 0:40         |
| `clippy`         | `lint:rust`                                                                                                                                | 2:10           | 1:00         |
| `docs`           | `check:gen` and `check:docs`                                                                                                               | 4:20           | 1:00         |
| `meaning`        | `test:meaning`: the model behind search by meaning, which it gets from Hugging Face, and what searches find with it                        | not measured   | not measured |
| `web`            | formatting, eslint, tsc, the UI build and its size, the Renovate file                                                                      | 2:10           | 1:40         |
| `web-test`       | `test:ui`, shared by three jobs                                                                                                            | 3:10 to 3:45   | 2:45 to 3:00 |
| `build`          | compiles the Rust tests once                                                                                                               | 10:10          | 2:10         |
| `test`           | after `build`: `test:rust`, shared by six jobs, each with a Postgres container                                                             | 3:30 to 7:00   | the same     |
| `changes`        | whether the pull request changes something that `desktop` tests. Always yes for `main` and a run by hand                                   | 0:10           | the same     |
| `desktop`        | the desktop app on Linux, macOS and Windows: its lint and tests, the app started and driven, its packages built, one installed and started | 3:30 to 6:00   | the same     |
| `image`          | builds the container image and tries it                                                                                                    | 7:00 to 10:00  | 6:00         |
| `browser`        | after `image`: `test:e2e`, shared by six jobs                                                                                              | 2:10 to 5:30   | the same     |
| `operate`        | after `image`: restores a backup with it, and publishes image and chart to a registry of its own                                           | 2:20           | the same     |
| `desktop-server` | after `image`: `test:desktop:server`, the desktop app against that image, and a browser beside it                                          | 1:30           | the same     |
| `cli`            | `build:cli`: packs `ztl` for Linux as a release does, and starts it                                                                        | 3:40           | the same     |
| `ci`             | fails unless every job above succeeded, or was rightly left out: the one required status check                                             | 0:05           | the same     |
| `publish`        | after `ci`, for `main` and releases: puts the image and the Helm chart into the registry                                                   | —              | —            |
| `layers`         | after `ci`, for `main` only: writes the layers of the image into the cache. Nobody waits for it                                            | 10:00          | 6:30         |
|                  | **Until `ci` is there**                                                                                                                    | **17:00**      | **11:00**    |

The times are minutes and seconds from December 2026, and GitHub's machines are not all equally fast. "With them" is a commit that changes one
file of the server. The image for `main` is always built without them ([Trust](#trust)).

Every gate is one step that runs one mise task, so CI and `mise run ci` cannot differ. The other
steps only prepare the job. The tasks that do are `ci:*`, listed as `SETUP_TASKS` in
`crates/xtask/src/ci_parity.rs`; the details of `ci:parity` are in [ratchets.md](ratchets.md#ciparity).

**Gates that take long are shared** between jobs that run at the same time. `ZETTEL_SHARD=1/3` tells `test:rust`, `test:ui` and
`test:e2e` to run the second third of their tests, and GitHub fills it in from the number of jobs. For more or fewer jobs,
change the list `part` in `ci.yaml` and nothing else. GitHub's free plan allows 20 jobs at once for
the organisation, and the others wait. In its first hours this organisation got no more than 6 to 12.

**The desktop app runs on all three systems, for `main` and for every pull request that changes something of it.** The repository is
public, so the runners cost nothing, and a fault that only macOS or Windows has is found before it is merged and not at a release. On Linux
the app runs in a container, on a screen that exists in memory only (`desktop/e2e/Dockerfile`). The packages of a run are kept for a week,
under _Artifacts_: none of them is signed.

**A pull request that changes nothing of the desktop app leaves the three jobs `desktop` out.** GitHub has few Macs at times, and a job
that waits a quarter of an hour for one is ended by GitHub and not by a fault ("The job was not acquired by Runner of type hosted even
after multiple attempts"). That turned pull requests red that had nothing to do with the app. So the job `changes` looks first, on Linux:

- For a push to `main` and a run by hand the answer is always yes. So `main` is tested on all three systems after
  every merge, whatever the pull request was.
- For the tag of a release the answer is no if its commit has one parent and changes `.release-please-manifest.json` and at most
  `CHANGELOG.md` beside it. The run for `main` tests that same commit on all three systems, and begins seconds before the one for the
  tag. So the image and the chart of a release do not wait for a Mac. They also do not wait for what `main` finds out about the desktop
  app: if that is red, the server is out and the desktop app is not, because its packages are built only after a green `main`.
- For a pull request GitHub checks out a commit of its own, the merge of the branch into `main` as `main` is now. `changes` compares
  that commit with its first parent, which is `main`. That is what the pull request changes, and nothing that a merge of `main` into
  the branch has brought along. If one of those files is on the list `TESTED` in `desktop/scripts/tested.ts`, the answer is yes.
- For a pull request into another branch than `main` the answer is yes. Such a branch has not been tested as `main` has, and a pull
  request that is pointed at `main` afterwards does not run again.
- If anything is not as expected (another commit is checked out, or one that is no merge), the answer is yes.

The list has everything that the three jobs read: `desktop/`, this workflow, the action that each job begins with, the tasks and the
versions of the tools (the whole folder `.mise/`), the files of `web/` that the app is built with or compared with,
`api/openapi.json`, and the files that its tests read. A `.gitattributes` counts in whatever folder it is: it says how git hands out
the files beside it, line endings among that. And a file of mise counts by how its path begins (`OF_MISE`: `mise`, `.mise`,
`.config/mise`, `.tool-versions`), since mise looks for a task, a version or a setting in many more places than `.mise/`, and a task
of the same name in some of them wins over ours: `mise.toml`, `.config/mise/`, `mise-tasks/`, and a `.miserc.toml` that names an
environment, with the `mise.<name>.toml` that mise then reads. None of those is there today, and a pull request that makes one is
tested. `desktop/tooling/tested.test.ts` holds the list against what the package reaches for outside of itself: the paths that are
written in its files, what goes into its container, and the tasks of the jobs. A test there reads a file of the repository through
`desktop/tooling/repo.ts`, which gives none that is not on the list. `desktop-server` is not among the three: it tests the app with
the server and the pages of `web/`, and runs for every pull request.

**`changes` does not take its own word for a change to itself.** What makes the answer is the script with the folder that it is in,
this workflow and its action, and every file of mise (`DECIDES`, beside the list). A pull request that changes one of them could
make the answer "no", and the tests that would notice are in the jobs that "no" leaves out. So after a "no" the job asks git once
more, in a step that uses nothing of the repository: `git diff --quiet` of the merge against `main`, for those paths. If one of them
differs the job fails, the three jobs are skipped for no excuse, and the pull request is red. A true "no" is never about such a
change, since each of those paths is on the list. `ci:parity` holds every line of the job `changes`, and its task, which is one
command in one folder ([ratchets.md](ratchets.md#ciparity)).

The `ci` job takes `desktop` for passed when the run is for a pull request or a tag **and** `desktop` was skipped **and** `changes` has
succeeded **and** has said no. Skipped for any other reason, or after a `changes` that failed or said nothing, it is a failure like
any other, and for `main` and a run by hand a `desktop` that did not run is always one: whatever is merged is tested
whole. `ci:parity` holds the one form in which `ci.yaml` may say that
([ratchets.md](ratchets.md#ciparity)). GitHub's own `paths` filter could not do this: it is for a whole
workflow, and the required check of a workflow that did not run never arrives, so the pull request would wait for ever.

**On `main` a job that got no runner is tried again by itself.** `retry.yaml` starts when a run of `ci.yaml` for `main` has failed, and
`scripts/ci/retry-lost.sh` runs the failed jobs again if each of them was ended by GitHub for want of a machine. If one failed in any
other way, it does nothing. It stops after the eighth attempt, about two hours. For a pull request that does change the app, and after
those eight, **Re-run failed jobs** is still the answer. `mise run test:retry` tries the script, and is a gate.

**What went wrong** is in the log of the job. When a browser test fails, its screenshots and traces are kept for a week: they are
at the bottom of the page of the run, under _Artifacts_. A failed test of the desktop app leaves what its window showed there too, and its
log has the lines that the app itself wrote about what went wrong.

**The tests run on dependencies that are optimized a little** (`[profile.dev.package."*"]` in `Cargo.toml`). They take half the time so, here
and on your machine. The own crates are compiled without that, and the image as `[profile.release]` says, no different from one that you build.

**Backtraces have no lines.** The tests are compiled without debug information (`CARGO_PROFILE_DEV_DEBUG`), which makes what
the jobs hand to each other less than half the size. A failed assertion and a panic say their line all the same.

## What is published

Only a push to `main` publishes something, or the tag of a release, which is a bare version such as `1.2.3`. It goes to GitHub's
registry:

|       | A push to `main`                                                 | The tag `1.2.3`                             |
| ----- | ---------------------------------------------------------------- | ------------------------------------------- |
| Image | `ghcr.io/zettelorg/zettel:main-1a2b3c4` (the commit) and `:main` | `ghcr.io/zettelorg/zettel:1.2.3`, `:latest` |
| Chart | `ghcr.io/zettelorg/charts/zettel:1.2.4-main.57` (the run)        | `ghcr.io/zettelorg/charts/zettel:1.2.3`     |

**The image that is published is the one that was tested**, byte for byte:

1. `image` builds it once, from nothing, and hands it on as a file with its digest. `browser`, `operate` and `desktop-server` run what is in
   there, and refuse anything with another digest.
2. `publish` starts when every other job has succeeded. `publish:image` pushes that same file, under the digest, and gives it its names. It
   builds nothing.
3. `publish:chart` makes sure that the registry has this image under this name, and only then packages the chart. The digest is in the
   chart, as its default image, so a chart always installs what was tested with it.

If one of the jobs fails, nothing reaches the registry.

The chart of `main` has the last released version with one more at the end, `-main.` and the number of the run. So it sorts after that
release and before the next one, and a later run sorts after an earlier one. Before the first release it is `0.1.0-main.57`. `main` and
`latest` never go back: not when an older run ends after a newer one, and not when an older version gets a correction.

**To try it** on any branch: `mise run test:publish` does all of this with a registry on this machine that ends with it. It is a gate,
so a pull request that would break the publishing is red before it is merged.

**To run it again** after the registry was away, use "Re-run failed jobs", within a week. A run that starts all over builds another
image, and moves the names of this commit to it.

**The platform** is `linux/amd64`. For another one, add it to `--platform` in `scripts/ci/image-build.sh`, and give the builder a machine
or an emulator for it. The rest passes on whatever the build made. The tests run on the platform of the runner.

**The library of the chart** is in the repository, in `deploy/helm/zettel/charts/`, so neither a gate nor an installation depends on
another registry. Renovate proposes new versions, and somebody has to read them. By hand it is: change the version in `Chart.yaml` and in
`deploy/examples/flux-app-template.yaml`, then

```sh
helm dependency update deploy/helm/zettel
mise run lint:helm
```

### Old images

CI deletes none. Every push to `main` adds an image, of which about 14 MB are new each time, and a chart of 180 kB. The model behind search by meaning, 230 MB, is a layer with the same bytes in each of them, so it is
stored once. Public packages cost
nothing. Whoever still runs an image that is gone gets no new pod when a machine fails, so if you delete old ones by hand, leave enough
time for updates.

## A release

**Merge the pull request "chore(release): 1.2.3".** [release-please](https://github.com/googleapis/release-please) keeps
it: after every push to `main`, `release-please.yaml` brings it up to date with what has landed since the last release.

1. **The version** comes from the Conventional Commits since then. Below 1.0.0 a commit of any type, `docs` and `ci`
   included, gives the next patch (`0.3.1` → `0.3.2`) and a breaking change (`feat!:`) the next minor (`0.4.0`). From
   1.0.0 on a `feat` gives the next minor, a breaking change the next major and anything else the next patch. So there
   is a pull request of the next release as soon as anything has landed, and it waits until somebody wants one. The
   first release is `0.1.0`. `release-please-config.json` has these rules, and `.release-please-manifest.json` the last
   version, which only release-please writes.
2. **`CHANGELOG.md`** gets a section for that version in the same pull request, with a line for every commit and a link
   to it, sorted by type. The pull request title check reads its types from the same file, so a title that would be in
   no section does not pass.
3. **Merging it is the release.** The run of `release-please.yaml` for that merge puts the tag `1.2.3` on the commit
   and writes the release on GitHub, with that section as its text. The tag starts `ci.yaml`, and when every gate has
   passed, `publish` gives the image and the chart their names (the table above).
4. **Afterwards**, once, and before the next migration is merged: `bash scripts/dev/ship-migrations.sh release`, and
   commit what it writes ([testing.md](testing.md#upgrades)). From then on the migrations of that release cannot
   change, nothing of its API goes without a reason that is written down, and every later version is started on the data of a server of that release.

5. **The desktop app** follows by itself. When the gates of `main` have passed for the commit of the release, which is the
   run of `ci.yaml` for the merge and not the one for the tag, `desktop-release.yaml` builds the packages for Linux, macOS
   and Windows from that commit, with its version, installs one on each system and starts it once, and puts them on the
   release with a checksum beside each ([desktop.md](desktop.md#install-it) has their names). The app for macOS is
   signed and notarized if [Apple's secrets](#settings) are set. With none of them it is built unsigned, the run says so
   in a notice, and nothing fails: that is so as long as nobody is named who signs (`SIGNER` in
   `desktop/scripts/signing.ts`). Once somebody is, a release without the secrets fails and builds nothing for macOS. With
   some of them and not the others the job fails and names those that are missing.
   The packages for Linux and Windows are never signed.
   These are not the files that the run of CI built: that run has no version to give them and nothing to sign with. They
   are built by the same task (`build:desktop`) from the same commit.
   To build them once more for a release that is out, after the secrets were set or when a runner failed:
   **Actions → Desktop release → Run workflow**, on `main`, with the tag. A package of which the release has only one of
   the two, the file or its checksum, is put there anew with the other, so a run that ended half way is completed by
   running it again. A package that the release has with its checksum is left if both are the very bytes that this run has
   built. If either is anything else, the run fails and changes nothing: two builds of a package are seldom the same
   bytes, so **delete every package of the desktop app from the release first**, and their checksums.
   A file on the release that is named like a package of the desktop app and that the run did not build is left there,
   and the run says so in a warning: somebody put it there, and somebody has to look at it.

6. **The command line**, `ztl`, follows in the same way, by `cli-release.yaml`: for Linux and macOS, each for processors of Intel's
   kind and of ARM's, with a checksum beside each ([ztl.md](ztl.md#1-install) has their names). The files are on the release and
   nowhere in the repository. It is a workflow of its own, so neither waits for the other, and it has no secret: `ztl` is not
   signed. It begins with the same `verify`, and puts its files there by the same rules as the desktop app.
   If one system fails, as when GitHub has no Mac, the others are put on the release all the same and the run is red.
   **Re-run failed jobs** adds what is missing, within three days. After that, delete the packages of `ztl` from the release and
   start it by hand: **Actions → Command line release → Run workflow**, on `main`, with the tag. A release up to 0.2.0
   cannot get `ztl` that way, because its commit has no `build:cli`.
   Pull requests and `main` build `ztl` for Linux only, so a fault that only macOS has shows at the release.

For another version than the one it proposes, put `Release-As: 1.0.0` into the body of a commit on `main`. To see
what the next release would have without waiting for a push, start the workflow by hand: **Actions → Release Please →
Run workflow**.

A tag that somebody pushes by hand (`git tag 1.2.3 && git push origin 1.2.3`) is published in the same way, but
release-please knows nothing of it: the changelog and the next version would be wrong. Do not. The desktop app is not
built for such a tag: it is built for the commit that changed the version in `.release-please-manifest.json` on `main`,
and for no other ([Trust](#trust)).

## Caches

They are in GitHub's cache of this repository, which holds 10 GB. What nobody has used for a week goes, and beyond the 10 GB what was not
used for the longest time.

| Name                               | What it holds                     | Used by                                   |
| ---------------------------------- | --------------------------------- | ----------------------------------------- |
| `tests-…`, `clippy-…`, `docs-…`, … | `target/`, as cargo left it       | `$/.github/actions/setup` with `compiled` |
| `model-…`                          | the model of `meaning`, 230 MB    | `meaning`, `image`, `layers`              |
| `buildkit-…`, `index-buildkit-…`   | the layers of the container image | `image`, `layers`                         |

**Only `main` writes them.** Everybody else reads what `main` has, so a branch compiles what is different from `main`, and
the room is not used up by branches.

**A `target/` in the cache is worth something because of the times of the files.** Cargo compiles a crate again when a file of it is newer than
what was made of it, and a checkout makes every file new. `scripts/ci/compiled.sh` gives each file the time at which its content came
into that `target/`. So a job compiles what has changed, as on your own machine. With other crates, another compiler or another `ci.yaml`,
`main` begins with an empty one, so that they do not grow for ever. That run takes as long as without a cache. A pull request takes the old one then,
and compiles what does not fit.

**Everything else is downloaded.** All tools of mise take 4 seconds, Rust 12, the crates 5 and `node_modules` 3. A cache of them would take
as long, and without it each one is compared with the checksum in its lockfile every time.

The model behind search by meaning is the exception, because it comes from a place that is not made for that many downloads. Its name in the cache is made of its
checksums, and `fetch:model` compares them all the same. The jobs that build the image take it from there as well, so a release does not depend on that place. Only if
GitHub has thrown the cache away, as it does after a week without a run, the build asks for the model there.

The cache may make a job faster and is not to make one fail. If it is empty or away, everything is compiled.

### Trust

**A pull request can do no harm by itself.** It runs the workflow of its own branch, so it can change every step. But no job that runs
for a pull request has a secret, and the token of a run can only read. From a fork it cannot be more, whatever the workflow says. Its caches
are its own: GitHub shows them to nobody else. What it uses are the runners.

**There is one secret for releases**, the key of the app that makes them, and only `release-please.yaml` uses it. With it somebody can write to
branches, pull requests and tags of this repository, as far as the rules below let the app, which is more than write access gives: the app
may make the tags of releases. So the key is in the environment `release`, which GitHub gives to a job of `main` and refuses to every other
branch, whatever its workflow says. The key is as safe as `main` is.

**Apple's secrets**, which sign the desktop app for macOS, are in an environment of their own, `signing`, and only the job `mac` of
`desktop-release.yaml` uses them. Whoever has them can sign any program in the name of the project. No job names both environments, so a job
that may read the key of the app that makes releases cannot read the certificate, and the other way round. `signing` is for `main` alone, like
`release`. A run for a tag is a run of the tag, which such an environment refuses, and whose workflow is whatever the tag points at. So the
workflow does not run for a tag. It is started by the end of `ci.yaml` (`workflow_run`), and GitHub runs such a workflow from the default branch:
the file is the one of `main`, the ref is `main`, and the environment lets it in. Nothing that somebody pushes brings a workflow of its own that way.

What is left to choose is the code that is built with the secrets. No tag chooses it, and nothing that the run says which started the workflow,
but for its commit. The first job, `verify`, runs `scripts/ci/desktop-release.sh` as `main` has it, and goes on only if all of this is true of
that commit:

1. **It is one of `main`'s own commits**, the line of first parents. A commit that came to `main` inside a merged branch is in its history
   too, but `main` never was that commit, and nobody looked at it as a state of the code.
2. **It made the release:** `.release-please-manifest.json` names the version at that commit, and something else in the commit before it.
   So an older commit cannot be built as a new version, and no commit that does not change the version can be built at all. If the
   manifest goes back to a version later, as with a revert, that commit names the version anew, and only the tag says which of the
   two is the release.
3. **`main` stood there**, by GitHub's own list of what was pushed to `main`. A commit that a rebase put on the line of point 1 fails here.
4. **`ci.yaml` has passed for a push to `main` at that commit.** The run of CI for the tag is not asked: for a tag GitHub takes the workflow
   from the tagged commit, which says what its author wants it to say.
5. **The tag of that version is at that commit**, and the release is there to put the packages on.
6. **It changes nothing but `.release-please-manifest.json` and `CHANGELOG.md`**, compared with the commit before it on `main`. Those are
   the two files that release-please writes. So the code that is built is the code of a commit that `main` was before, and no change of
   code comes in with a version, in a pull request where nobody looks for one. A submodule that points at another commit is such a
   change, also where the repository tells git to say nothing of its submodules.

So what is built and signed is a commit at which `main` stood with its gates passed, and which changed the version and nothing else. No
setting of the repository is needed for that, and it is all that the rule says. It does not say who may merge such a commit: whoever can
merge a change of the manifest into `main` makes a release, of the code that `main` has, once the tag and the release are there. That is
why `main` and the tags have rules ([Settings](#settings)). The jobs after `verify` check out the commit
by its hash, so moving a tag in between changes nothing. They take nothing from the run that started them: no artifact, no cache.
`mise run test:desktop:release` tries the script with a repository and a GitHub of its own, each rule with a commit that breaks only that one,
and is a gate.

**What somebody with write access can still do** when all of that holds: start the workflow by hand for a release that is out. It builds the
same commit as the same version once more, signed if the secrets are there, and its packages go on the release only where the release has
none: beside other bytes the job that writes refuses. And without this workflow: put any file on a release, or take one away, since a release takes files from everybody who may write
to the repository. No rule here stops that. For macOS the signature shows it ([desktop.md](desktop.md#macos)), and for Linux and Windows
nothing does.

Two steps of the job `mac` get the secrets: the one that writes the API key to a file, and the one that runs `build:desktop`. The packages of
npm are installed in a step before them, so the install that `build:desktop` begins with finds nothing left to do. Of what it runs after that, the
tool that packages and signs has the secrets in its environment, and the script that builds the app and the app that is started afterwards have
not. The program of Electron that goes into a package is the one whose checksum is in the package `electron` of npm, which the lockfile names,
for the tests and for the packages alike. The one permission to write in `desktop-release.yaml`, `contents: write`, is in the job `attach`,
which has no secret and builds nothing. It compares each checksum with the bytes that the run built, and with what the release has already.

**Whoever can push a branch to this repository can publish from it**, because they can edit the workflow and ask for the permission. So
give write access only to people who may publish.

`main` reads only caches that `main` has written. Even so, **nothing that is published is built from a cache.** Code from npm runs in the
jobs of `main` too, and what writes a cache could put something into it. So the image that is published is built with `--no-cache`, from
what the lockfiles name, and `publish` has only tools that were compared with `.mise/mise.lock`. The layers for the branches are made by a
job of their own, `layers`.

The one permission to write in `ci.yaml`, `packages: write`, is in the job `publish`, and only the two steps that push get the token.

`retry.yaml` has `actions: write`, to start jobs again. It runs the file and the script of `main`, and takes nothing of the run that
started it but its number.

## Settings

The gates need no secrets and no variables. Releases need one app, and a signed desktop app for macOS needs an account with Apple. This
is what somebody has to set once who owns the organisation:

1. **Packages may be public:** the organisation → **Settings → Packages → Package creation → Public**.
2. **The image and the chart are public.** GitHub makes every new package private. After the first push to `main` that has passed, open
   [the image](https://github.com/orgs/zettelorg/packages/container/zettel/settings) and
   [the chart](https://github.com/orgs/zettelorg/packages/container/charts%2Fzettel/settings), and choose **Danger Zone → Change visibility → Public**
   in each. That cannot be undone. Until then, [kubernetes.md](kubernetes.md#1-whether-you-need-an-account) says how to get at them.
3. **Pull requests are squashed:** the repository → **Settings → General → Pull Requests**, with _Allow squash merging_ on, and
   _Allow merge commits_ and _Allow rebase merging_ off. Then every commit of `main` is one pull request, as it was reviewed and as CI saw
   it, and its subject is the title that `pr-title.yaml` has checked.
4. **`main` is protected:** the repository → **Settings → Rules → Rulesets → New branch ruleset**, _Active_, for _the default branch_,
   with nobody on the bypass list, and these rules: _Restrict deletions_, _Block force pushes_, _Require a pull request before merging_
   with _Squash_ as the one allowed way to merge, and _Require status checks to pass_ with `CI` and `Conventional Commits`. _Required
   approvals_ is 1: more than one person can merge here, and what one of them merges is what is released and signed.
5. **So are the tags of releases:** a _New tag ruleset_ in the same place, _Active_, for the pattern `*.*.*`, with _Restrict creations_,
   _Restrict updates_ and _Restrict deletions_. The app of the next point is on its bypass list, alone, or it cannot tag.
6. **The app that makes releases.** The organisation → **Settings → Developer settings → GitHub Apps → New GitHub App**: any name, any
   homepage, no webhook, and of the _Repository permissions_ **Contents**, **Issues** and **Pull requests**, each _Read and write_. Then
   **Install App**, for this repository only. Two secrets tell the workflow about it: `BOT_CLIENT_ID`, the _Client ID_ on the app's
   page, and `BOT_APP_PRIVATE_KEY`, the whole file that **Generate a private key** downloads. They are secrets of the environment
   `release` (**Settings → Environments**), whose _Deployment branches and tags_ are _Selected branches and tags_ with `main` alone, and
   not secrets of the repository, which every branch could read. Until both are there, `release-please.yaml` says so in its run and
   does nothing.
7. **Renovate**, if somebody is to propose updates: install [the app](https://github.com/apps/renovate) for this repository. It reads
   `.renovaterc.json5`, needs the issues of the repository for its dashboard, and makes its labels by itself. Some of what it proposes
   it merges by itself when the gates pass. Nothing under `desktop/` is among that, and no action of `desktop-release.yaml` or of
   `release-please.yaml`: those run beside the certificate or beside the key of the app of point 6, so a person reads each of them.
8. **Signing the desktop app for macOS**, if it is to open without a warning. It needs a membership of the
   [Apple Developer Program](https://developer.apple.com/programs/), which costs money every year. **No secret of Apple exists before
   `main` has its ruleset** (point 4): without it, whoever may write pushes the workflow and the script that decide what is signed. Then
   do these four in this order.

   **First, try whether an environment keeps a branch out.** Both workflows with secrets name their environment with `deployment: false`,
   so that no deployment is written down for every run. GitHub's pages say that the reviewers of an environment still hold then. They do
   not say it of the branches. So try it once, before a secret of Apple exists: make two environments, `probe-main` with
   _Deployment branches and tags_ → _Selected branches and tags_ → `main`, and `probe-any` without that, and give each a secret `PROBE`
   with any text. Push a branch `probe-environment` with this one file, `.github/workflows/probe.yaml`:

   ```yaml
   name: Probe
   on:
     push:
       branches: [probe-environment]
   permissions: {}
   jobs:
     closed:
       runs-on: ubuntu-24.04
       environment:
         name: probe-main
         deployment: false
       steps:
         - env:
             PROBE: ${{ secrets.PROBE }}
           run: |
             if [ -n "$PROBE" ]; then
               echo "::error::this branch has read the secret of an environment that is for main alone"
               exit 1
             fi
             echo "the secret is empty here"
     open:
       runs-on: ubuntu-24.04
       environment:
         name: probe-any
         deployment: false
       steps:
         - env:
             PROBE: ${{ secrets.PROBE }}
           run: |
             if [ -z "$PROBE" ]; then
               echo "::error::no secret arrived, so this run says nothing about the other job"
               exit 1
             fi
             echo "the secret is here"
   ```

   The answer has to be: `open` passes with "the secret is here", and `closed` either never starts, because GitHub says that the branch
   may not use the environment, or passes with "the secret is empty here". **If `closed` fails with the line about `main` alone, put no
   secret into `signing`**, take `deployment: false` out of `desktop-release.yaml` and `release-please.yaml`, and make a new key for the
   app of point 6: a branch could have read the old one. Afterwards delete the branch, its run and both environments.

   **Then the environment:** **Settings → Environments → New environment**, with the name `signing`. _Deployment branches and tags_:
   _Selected branches and tags_, with `main` alone. _Required reviewers_: on, with whoever may sign in the name of the project, so
   that the job `mac` waits until one of them has looked at the run. _Prevent self-review_ stays off while there is one such person, or
   nobody could approve the release that they merged. _Allow administrators to bypass configured protection rules_: off. **Make it now**,
   by hand, also if signing is for later: the workflow is on `main`, and a job that names an environment which is not there makes
   GitHub create one, without any rule. The next release does that, and so can any branch with a workflow of its own. Such an
   environment holds no secret, and the app is built unsigned. **If `signing` is there already when you come to this, it was made that
   way: look at its rules first**, and set them as above before anything goes into it.

   **Then the name of the certificate**, in a pull request of its own: `SIGNER` in `desktop/scripts/signing.ts`, and the sentence in
   [desktop.md](desktop.md#macos) that says what a signed app has to name. It is what Keychain Access shows behind "Developer ID
   Application: ", such as `Example Person (ABCDE12345)`, and it is no secret: every signed app shows it. A build signs as the one who
   is named there or not at all. With the secrets and without the name, the job `mac` fails and says so. With the name, it signs with
   a certificate of that name only, and **the release of an app that has a name is never built unsigned**: if none of the five
   secrets arrives, as when the environment was renamed or deleted or the secrets were taken out, the job fails. That is how a build
   knows that the app was signed before. It needs no secret and no setting for it: no release is signed before `main` has the name,
   and every commit of `main` after that has it. Only a commit that takes the name out makes the app one that nobody signs again.

   **Then the five secrets**, in that environment and nowhere else: not in the secrets of the repository, which every branch reads, and
   not in `release`.

   | Secret                        | What goes in it                                                                                     |
   | ----------------------------- | --------------------------------------------------------------------------------------------------- |
   | `MACOS_CERTIFICATE`           | the certificate "Developer ID Application" with its private key, as a `.p12` file, in base64        |
   | `MACOS_CERTIFICATE_PASSWORD`  | the password that the `.p12` file was exported with                                                 |
   | `APP_STORE_CONNECT_KEY`       | the whole text of the `.p8` file of an API key, from `-----BEGIN PRIVATE KEY-----` to its last line |
   | `APP_STORE_CONNECT_KEY_ID`    | the _Key ID_ of that key, ten letters and digits                                                    |
   | `APP_STORE_CONNECT_ISSUER_ID` | the _Issuer ID_ of the team, which looks like `1a2b3c4d-5e6f-7a8b-9c0d-1e2f3a4b5c6d`                |

   **The certificate**, on a Mac: in Keychain Access, **Certificate Assistant → Request a Certificate From a Certificate Authority**, saved
   to disk. At [developer.apple.com](https://developer.apple.com/account/resources/certificates/list), **Certificates → +** →
   _Developer ID Application_, which only the holder of the account may make, with that request. Download the `.cer` file and open it, so that it is
   in the keychain. In Keychain Access under _My Certificates_, choose "Developer ID Application: …" with the key below it, **Export**, as
   `.p12`, with a new password. Then `base64 -i certificate.p12 | pbcopy` puts what the first secret wants on the clipboard, and the
   password is the second. Delete the `.p12` file afterwards.

   **The API key** lets the build show the app to Apple (notarization) without the password of a person. In
   [App Store Connect](https://appstoreconnect.apple.com/access/integrations/api), **Users and Access → Integrations → App Store Connect API →
   Team Keys → +**, with the access _Developer_. The page shows the _Issuer ID_ above the list and the _Key ID_ in it, and lets you download the
   `.p8` file once.

   With none of the five and nobody named, the app is built unsigned, and the run says so in a notice. With none of them and a name,
   a release fails, and a pull request is still built unsigned: it has no secret and is no release. With the first two alone the app
   is signed and not notarized, macOS still asks before it opens it, and the run says so in a warning. Every other mix is a mistake:
   the job `mac` fails before it builds, and names the secrets that are missing. A release that is out already can be signed later if
   its commit has the name: delete every package of the desktop app from the release, with the checksums, and start the workflow by
   hand ([A release](#a-release)). A release from before the name cannot: its commit names nobody, so make a new release.

9. **Actions are named by their hash:** **Settings → Actions → General**, _Require actions to be pinned to a full-length commit SHA_: on.
10. **Secrets are looked for:** **Settings → Advanced Security**, _Secret Protection_ and, under it, _Push protection_: both on. A push
    with a key in it is refused then.
11. **A release still takes files:** **Settings → General → Releases**, _Enable release immutability_: off, as it is. With it on, a
    release takes no file once it is published. release-please publishes the release at the merge, and the packages of the desktop
    app come a quarter of an hour later, when the gates of `main` have passed: the job `attach` would fail for every release.

**What a signed release rests on.** The rule of the job `verify` ([Trust](#trust)) holds without any of these. This is what each of them
adds to it, and whether what is signed is still only a release of `main` without it:

| Setting                           | Without it                                                                                                                                                                                                                                                                                                                                                                    |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 3, squashed pull requests         | still safe: a commit from inside a merged or rebased branch is refused by the rule                                                                                                                                                                                                                                                                                            |
| 4, the rules of `main`            | **not safe**: whoever may write pushes to `main`, and with it the workflow and the script that decide                                                                                                                                                                                                                                                                         |
| 5, the rules of tags              | still safe for the desktop app: a tag brings no code. Without them whoever may write makes the tag and the release for a commit of `main` that changed the version and nothing else, which is a release that release-please did not make, and after a revert chooses which of two such commits is built. The image is published for any such tag: for that it is the one hold |
| 8, the probe                      | **not known**: if an environment lets a branch in, every branch reads the secrets                                                                                                                                                                                                                                                                                             |
| 8, `signing` for `main` alone     | **not safe**: a branch names the environment in a workflow of its own                                                                                                                                                                                                                                                                                                         |
| 8, its reviewers, and no bypass   | still safe. With them a person sees each run before the certificate is used, also when `main` itself is at fault                                                                                                                                                                                                                                                              |
| 8, the secrets in `signing` alone | **not safe** anywhere else: every branch reads a secret of the repository                                                                                                                                                                                                                                                                                                     |
| 9, actions by their hash          | still safe: every action of the workflows with secrets has one, and a test fails for one without                                                                                                                                                                                                                                                                              |
| 10, secret scanning               | still safe: it has no part in the rule, and stops a key that is committed by mistake                                                                                                                                                                                                                                                                                          |
| 11, releases that take files      | still safe. With immutable releases no package of the desktop app reaches a release, signed or not                                                                                                                                                                                                                                                                            |
