# CI

CI runs on GitHub Actions, on GitHub's own runners (`ubuntu-24.04`: 4 processors, 16 GB of memory). The desktop app is
also built and started on `macos-15` and `windows-2025`. The workflows are in `.github/workflows/`:

| File                   | What it does                                                              | Required |
| ---------------------- | ------------------------------------------------------------------------- | -------- |
| `ci.yaml`              | every gate of `mise run ci`, and publishing after them                    | yes      |
| `pr-title.yaml`        | the pull request title is a Conventional Commit (`pr:title`)              | yes      |
| `release-please.yaml`  | keeps the pull request of the next release, and tags it when it is merged | no       |
| `desktop-release.yaml` | after the gates of a release: the packages of the desktop app, on it      | no       |

`ci.yaml` runs for every pull request, for a push to `main`, for the tag of a release, and when somebody starts it by hand.
A new push to a pull request ends the run of the one before it. Each push to `main` keeps its own.

## Jobs

| Job              | What it runs                                                                                                                               | Without caches | With them    |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------ | -------------- | ------------ |
| `lint`           | linters, the Helm chart, ratchets, parity, the lockfile, cargo-deny, the script of a desktop release                                       | 1:00           | 0:40         |
| `clippy`         | `lint:rust`                                                                                                                                | 2:10           | 1:00         |
| `docs`           | `check:gen` and `check:docs`                                                                                                               | 4:20           | 1:00         |
| `web`            | formatting, eslint, tsc, the UI build and its size, the Renovate file                                                                      | 2:10           | 1:40         |
| `web-test`       | `test:ui`, shared by three jobs                                                                                                            | 3:10 to 3:45   | 2:45 to 3:00 |
| `build`          | compiles the Rust tests once                                                                                                               | 10:10          | 2:10         |
| `test`           | after `build`: `test:rust`, shared by six jobs, each with a Postgres container                                                             | 3:30 to 7:00   | the same     |
| `desktop`        | the desktop app on Linux, macOS and Windows: its lint and tests, the app started and driven, its packages built, one installed and started | 3:30 to 6:00   | the same     |
| `image`          | builds the container image and tries it                                                                                                    | 7:00 to 10:00  | 6:00         |
| `browser`        | after `image`: `test:e2e`, shared by six jobs                                                                                              | 2:10 to 5:30   | the same     |
| `operate`        | after `image`: restores a backup with it, and publishes image and chart to a registry of its own                                           | 2:20           | the same     |
| `desktop-server` | after `image`: `test:desktop:server`, the desktop app against that image                                                                   | 1:30           | the same     |
| `ci`             | fails unless every job above succeeded: the one required status check                                                                      | 0:05           | the same     |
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

**The desktop app runs on all three systems for every pull request.** The repository is public, so the runners cost nothing, and a fault
that only macOS or Windows has is found before it is merged and not at a release. On Linux the app runs in a container, on a screen that
exists in memory only (`desktop/e2e/Dockerfile`). The packages of a run are kept for a week, under _Artifacts_: none of them is signed.
GitHub has few Macs at times. A job that waits a quarter of an hour for one is ended by GitHub and not by a fault ("The job was not
acquired by Runner of type hosted even after multiple attempts"), and the run fails with it: **Re-run failed jobs** is the answer.

**What went wrong** is in the log of the job. When a browser test fails, its screenshots and traces are kept for a week: they are
at the bottom of the page of the run, under _Artifacts_. A failed test of the desktop app leaves what its window showed there too, and its
log has the lines that the app itself wrote about what went wrong.

**The tests run on dependencies that are optimized a little** (`scripts/ci/nextest-archive.sh`). They take half the time so. The own crates are compiled
as on your machine, and the image as `[profile.release]` says, no different from one that you build.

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

CI deletes none. Every push to `main` adds an image, of which about 14 MB are new each time, and a chart of 180 kB. Public packages cost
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
   change, and every later version is started on the data of a server of that release.

5. **The desktop app** follows by itself. When the gates of the tag have passed, `desktop-release.yaml` builds the
   packages for Linux, macOS and Windows from the commit of the tag, with the version of the tag, installs one on each
   system and starts it once, and puts them on the release with a checksum beside each
   ([desktop.md](desktop.md#install-it) has their names). The app for macOS is signed and notarized if
   [Apple's secrets](#settings) are set. Without them it is built unsigned, the run says so in a notice, and nothing
   fails. The packages for Linux and Windows are never signed.
   These are not the files that the run of CI for the tag built: that run has no version to give them and nothing to
   sign with. They are built by the same task (`build:desktop`) from the same commit.
   To build them once more for a release that is out, after the secrets were set or when a runner failed:
   **Actions → Desktop release → Run workflow**, on `main`, with the tag. A package that the release has already, with its
   checksum, is left as it is, so delete those that are to be replaced first. A package of which only one of the two is there is put there
   anew with the other.

For another version than the one it proposes, put `Release-As: 1.0.0` into the body of a commit on `main`. To see
what the next release would have without waiting for a push, start the workflow by hand: **Actions → Release Please →
Run workflow**.

A tag that somebody pushes by hand (`git tag 1.2.3 && git push origin 1.2.3`) is published in the same way, but
release-please knows nothing of it: the changelog and the next version would be wrong. Do not. The desktop app is not
built for such a tag unless its commit is in `main` and somebody has written a release for it.

## Caches

They are in GitHub's cache of this repository, which holds 10 GB. What nobody has used for a week goes, and beyond the 10 GB what was not
used for the longest time.

| Name                               | What it holds                     | Used by                                   |
| ---------------------------------- | --------------------------------- | ----------------------------------------- |
| `tests-…`, `clippy-…`, `docs-…`, … | `target/`, as cargo left it       | `$/.github/actions/setup` with `compiled` |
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

The cache may make a job faster and is not to make one fail. If it is empty or away, everything is compiled.

### Trust

**A pull request can do no harm by itself.** It runs the workflow of its own branch, so it can change every step. But no job that runs
for a pull request has a secret, and the token of a run can only read. From a fork it cannot be more, whatever the workflow says. Its caches
are its own: GitHub shows them to nobody else. What it uses are the runners.

**There is one secret for releases**, the key of the app that makes them, and only `release-please.yaml` uses it. With it somebody can write to
branches, pull requests and tags of this repository, as far as the rules below let the app, which is more than write access gives: the app
may make the tags of releases. So the key is in the environment `release`, which GitHub gives to a job of `main` and refuses to every other
branch, whatever its workflow says. The key is as safe as `main` is.

**Apple's secrets**, which sign the desktop app for macOS, are in the same environment, and only the job `mac` of `desktop-release.yaml` uses
them. Whoever has them can sign any program in the name of the project. That job has to run after the gates of a tag, and a run for a tag
is a run of the tag, which the environment refuses, and whose workflow is whatever the tag points at. So the workflow does not run for the tag. It is
started by the end of `ci.yaml` (`workflow_run`), and GitHub runs such a workflow from the default branch: the file is the one of `main`, the ref
is `main`, and the environment lets it in. A tag can bring no workflow of its own that way.

What a tag still chooses is the code that is built with the secrets. The first job, `verify`, runs `scripts/ci/desktop-release.sh` as `main` has
it, and goes on only if the tag is three numbers, the gates of that very tag have passed, there is a release for it, and its commit is in
the history of `main`. So what is signed is code that was merged, and a tag on anything else is refused before a job with a secret begins. The
jobs after it check out that commit by its hash, so moving the tag in between changes nothing. They take nothing from the run that started
them: no artifact, no cache. `mise run test:desktop:release` tries that script with a repository and a GitHub of its own, and is a gate.
Two steps of the job `mac` get the secrets: the one that writes the API key to a file, and the one that runs `build:desktop`. The packages of
npm are installed in a step before them, so the install that `build:desktop` begins with finds nothing left to do. Of what it runs after that, the
tool that packages and signs has the secrets in its environment, and the script that builds the app and the app that is started afterwards have not. The one permission to write in `desktop-release.yaml`, `contents: write`,
is in the job `attach`, which has no secret and builds nothing.

**Whoever can push a branch to this repository can publish from it**, because they can edit the workflow and ask for the permission. So
give write access only to people who may publish.

`main` reads only caches that `main` has written. Even so, **nothing that is published is built from a cache.** Code from npm runs in the
jobs of `main` too, and what writes a cache could put something into it. So the image that is published is built with `--no-cache`, from
what the lockfiles name, and `publish` has only tools that were compared with `.mise/mise.lock`. The layers for the branches are made by a
job of their own, `layers`.

The one permission to write in `ci.yaml`, `packages: write`, is in the job `publish`, and only the two steps that push get the token.

## Settings

The gates need no secrets and no variables. Releases need one app, and a signed desktop app for macOS needs an account with Apple. This
is what somebody has to set once who owns the organisation:

1. **Packages may be public:** the organisation → **Settings → Packages → Package creation → Public**.
2. **The image and the chart are public.** GitHub makes every new package private. After the first push to `main` that has passed, open
   [the image](https://github.com/orgs/zettelorg/packages/container/zettel/settings) and
   [the chart](https://github.com/orgs/zettelorg/packages/container/charts%2Fzettel/settings), and choose **Danger Zone → Change visibility → Public**
   in each. That cannot be undone. Until then, [kubernetes.md](kubernetes.md#1-whether-you-need-an-account) says how to get at them.
3. **`main` is protected:** the repository → **Settings → Rules → Rulesets → New branch ruleset**, for the default branch, with
   _Require a pull request before merging_ and _Require status checks to pass_: `CI` and `Conventional Commits`.
4. **So are the tags of releases:** a _New tag ruleset_ in the same place, for `*.*.*`, that restricts creations, updates and deletions to
   those who may release. The app of the next point is on its bypass list, or it cannot tag.
5. **The app that makes releases.** The organisation → **Settings → Developer settings → GitHub Apps → New GitHub App**: any name, any
   homepage, no webhook, and of the _Repository permissions_ **Contents**, **Issues** and **Pull requests**, each _Read and write_. Then
   **Install App**, for this repository only. Two secrets tell the workflow about it: `BOT_CLIENT_ID`, the _Client ID_ on the app's
   page, and `BOT_APP_PRIVATE_KEY`, the whole file that **Generate a private key** downloads. They are secrets of the environment
   `release` (**Settings → Environments**), whose _Deployment branches and tags_ are _Selected branches and tags_ with `main` alone, and
   not secrets of the repository, which every branch could read. Until both are there, `release-please.yaml` says so in its run and
   does nothing.
6. **Renovate**, if somebody is to propose updates: install [the app](https://github.com/apps/renovate) for this repository. It reads
   `.renovaterc.json5`, needs the issues of the repository for its dashboard, and makes its labels by itself.
7. **Signing the desktop app for macOS**, if it is to open without a warning. It needs a membership of the
   [Apple Developer Program](https://developer.apple.com/programs/), which costs money every year. Five secrets go into the environment
   `release`, beside those of point 5, and never into the secrets of the repository:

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

   With the first two alone the app is signed and not notarized, and macOS still asks before it opens it. Without them the app is built
   unsigned. The run of `desktop-release.yaml` says which it was, in a notice on its page. To sign a release that is out already, delete its two
   `.dmg` files and their checksums from the release and start the workflow by hand ([A release](#a-release)).

   Apple's secrets sit beside the key of the app that makes releases, so a job that may use one could use the other. To keep them apart, make a
   second environment for `main` alone, put the five secrets there, and name it in the job `mac`.
