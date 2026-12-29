#!/usr/bin/env bash
# `mise run test:desktop:release`: tries scripts/ci/desktop-release.sh, the door between a release and the
# jobs that build the desktop app, sign it and build `ztl`, with a repository and a GitHub that exist only as long as this runs. The
# GitHub is a program called `gh` that answers from files. It answers with everything it knows, also what
# was not asked for, so that it is the script that has to pick the one line that counts.
set -euo pipefail
script=$(cd "$(dirname "$0")" && pwd)/desktop-release.sh

work=$(mktemp -d)
cleanup() {
  rm -rf "$work"
}
trap cleanup EXIT

failed=0
# expect WHAT STATUS WORDS command…: the command ends with STATUS and says WORDS.
expect() {
  local what=$1 status=$2 words=$3 said got=0
  shift 3
  said=$("$@" 2>&1) || got=$?
  if [[ "$got" -ne "$status" || "$said" != *"$words"* ]]; then
    echo "FAIL: ${what}: ended with ${got} (wanted ${status}), and said: ${said}" >&2
    failed=1
  else
    echo "ok: ${what}"
  fi
}

# ── A GitHub: what was pushed to main, which runs of CI there were, and the releases with their files ──
bin="$work/bin"
state="$work/github"
mkdir -p "$bin" "$state/releases"
: >"$state/pushes"
: >"$state/runs"
: >"$state/uploads"
cat >"$bin/gh" <<'GH'
#!/usr/bin/env bash
# Answers what desktop-release.sh asks of GitHub, from the files of $GH_STATE.
set -euo pipefail
case "$1 $2" in
  "api --method")
    case " $* " in
      *"/activity "*) printf '%s\n' "${GH_PUSHES_SAY-$(<"$GH_STATE/pushes")}" ;;
      *"/actions/workflows/ci.yaml/runs "*) printf '%s\n' "${GH_RUNS_SAY-$(<"$GH_STATE/runs")}" ;;
      *) echo "gh: not expected: $*" >&2; exit 2 ;;
    esac
    ;;
  "release view")
    release="$GH_STATE/releases/$3"
    [[ -d "$release" ]] || { echo "release not found" >&2; exit 1; }
    for file in "$release"/*; do
      [[ -e "$file" ]] || continue
      sum=$(sha256sum "$file")
      echo "sha256:${sum%% *} $(basename "$file")"
    done
    ;;
  "release upload")
    release="$GH_STATE/releases/$3"
    shift 5
    how=plain
    if [[ "$1" == --clobber ]]; then
      how=clobber
      shift
    fi
    echo "$how $(basename -a "$@" | tr '\n' ' ')" >>"$GH_STATE/uploads"
    count=0
    for file in "$@"; do
      # As GitHub, which takes no second file of a name unless it is told to replace the first.
      if [[ "$how" == plain && -e "$release/$(basename "$file")" ]]; then
        echo "gh: a file of that name is there" >&2
        exit 1
      fi
      if [[ "$count" -ge "${GH_UPLOAD_ENDS_AFTER:-100}" ]]; then
        echo "gh: HTTP 502" >&2
        exit 1
      fi
      cp "$file" "$release/"
      count=$((count + 1))
    done
    ;;
  *)
    echo "gh: not expected: $*" >&2
    exit 2
    ;;
esac
GH
chmod +x "$bin/gh"

github() {
  env --unset=TAG --unset=TESTED_SHA PATH="$bin:$PATH" GH_STATE="$state" GH_TOKEN=none \
    GITHUB_REPOSITORY=example/zettel GITHUB_ACTIONS="" GITHUB_OUTPUT="$work/output" "$@"
}
# GitHub's record of it: main was moved to this commit.
pushed() {
  echo "refs/heads/main $1" >>"$state/pushes"
}
# ran BRANCH EVENT CONCLUSION COMMIT: a run of CI. A run for a tag says the tag as its branch.
ran() {
  echo "$1 $2 $3 $4" >>"$state/runs"
}
# All that GitHub would know of a commit that main was at, with green gates.
on_main() {
  pushed "$1"
  ran main push success "$1"
}
released() {
  mkdir -p "$state/releases/$1"
}

# ── A repository ──────────────────────────────────────────────────────────────────────────────────
repo="$work/repo"
git init --quiet --initial-branch=main "$repo"
cd "$repo"
git config user.name "A test"
git config user.email "test@example.org"
# Whoever runs this may sign everything by their own settings, and this repository has no key.
git config commit.gpgSign false
git config tag.gpgSign false

# feature WORDS: a commit that is no release. Prints the commit.
feature() {
  git commit --quiet --allow-empty -m "feat: $1"
  git rev-parse HEAD
}
# release VERSION: the commit that release-please makes, which writes the version down. Prints the commit.
release() {
  printf '{".":"%s"}\n' "$1" >.release-please-manifest.json
  git add .release-please-manifest.json
  git commit --quiet -m "chore(release): $1"
  git rev-parse HEAD
}

manifest_and_changelog=$'.release-please-manifest.json\nCHANGELOG.md'

feature "one" >/dev/null
# A release whose tag is not on its commit, but on the one after it.
on_main "$(release 0.9.0)"
later=$(feature "two")
on_main "$later"
git tag 0.9.0 "$later"
released 0.9.0
# A release of which only the run of CI for the tag has passed: the one for main has failed, and one for a
# pull request has passed.
unproven=$(release 1.0.0)
pushed "$unproven"
ran 1.0.0 push success "$unproven"
ran main push failure "$unproven"
ran main pull_request success "$unproven"
git tag 1.0.0
released 1.0.0
# An old commit of main, under a version that it never was.
old=$(feature "three")
on_main "$old"
git tag 9.9.9
released 9.9.9
# A pull request that is merged with a merge commit. Its first commit does harm and names a version, its
# second takes both back, so what a reviewer sees of the two is harmless. Its gates are of its own writing,
# and GitHub knows them as passed, here even "for main".
git switch --quiet --create harmful
echo "send the certificate somewhere" >build.sh
git add build.sh
hidden=$(release 7.7.7)
git rm --quiet build.sh
release 1.0.0 >/dev/null
git switch --quiet main
git merge --quiet --no-ff harmful -m "Merge pull request #7"
on_main "$(git rev-parse HEAD)"
on_main "$hidden"
git tag 7.7.7 "$hidden"
released 7.7.7
# The release that is one: the pull request of release-please, merged with a merge commit as this
# repository does it. main was at the merge, and never at the commit of the pull request.
git switch --quiet --create release-please
proposed=$(release 1.1.0)
git switch --quiet main
git merge --quiet --no-ff release-please -m "Merge pull request #8"
good=$(git rev-parse HEAD)
on_main "$good"
on_main "$proposed"
ran 1.1.0 push success "$good"
git tag --annotate 1.1.0 -m "1.1.0"
released 1.1.0
# A release that GitHub has no release for.
on_main "$(release 1.2.0)"
git tag 1.2.0
# A release whose commit came to main with others in one push, as a rebase does it: main was never there.
# CI has passed "for main" all the same, as it does for a tag that is called main.
rebased=$(release 1.3.0)
ran main push success "$rebased"
git tag 1.3.0
released 1.3.0
# A release whose tag is on another commit, and one that has no tag.
moved=$(release 2.0.0)
on_main "$moved"
git tag 2.0.0 "$rebased"
released 2.0.0
untagged=$(release 2.1.0)
on_main "$untagged"
released 2.1.0
# A release that brings a change of code with it in one commit, as the squashed pull request of somebody
# who can make the tag and the release too.
echo "something else" >build.sh
git add build.sh
riding=$(release 2.2.0)
on_main "$riding"
git tag 2.2.0
released 2.2.0
# The same in a pull request that is merged with a merge commit: the code in its first commit, the version
# in its second, which changes nothing else.
git switch --quiet --create with-code
echo "more" >>build.sh
git commit --quiet --all -m "feat: more"
release 2.3.0 >/dev/null
git switch --quiet main
git merge --quiet --no-ff with-code -m "Merge pull request #9"
carried=$(git rev-parse HEAD)
on_main "$carried"
git tag 2.3.0
released 2.3.0
# A release that moves a file to where the changelog is: taken for a move, only the changelog would be named.
git mv build.sh CHANGELOG.md
moving=$(release 2.4.0)
on_main "$moving"
git tag 2.4.0
released 2.4.0
# A release with a file whose name is both of the names that a release may change, one in each line.
echo "anything" >"$manifest_and_changelog"
git add -- "$manifest_and_changelog"
named=$(release 2.5.0)
on_main "$named"
git tag 2.5.0
released 2.5.0
git rm --quiet -- "$manifest_and_changelog"
git commit --quiet -m "chore: take it away"
# And two with a file whose name begins as the name of one of the two does.
mkdir .release-please-manifest.json.d
echo "anything" >.release-please-manifest.json.d/build.sh
git add .release-please-manifest.json.d
on_main "$(release 2.5.1)"
git tag 2.5.1
released 2.5.1
echo "anything" >CHANGELOG.md.sh
git add CHANGELOG.md.sh
on_main "$(release 2.5.2)"
git tag 2.5.2
released 2.5.2
# A release that moves what a submodule points at, in a repository that tells git not to show such a change
# (`ignore = all`): `git diff` then leaves the submodule out unless it is told otherwise. The file that
# says so stays to the end, as it would be there in a checkout of the release.
printf '[submodule "vendor"]\n\tpath = vendor\n\turl = ./vendor\n\tignore = all\n' >.gitmodules
git add .gitmodules
git update-index --add --cacheinfo "160000,${old},vendor"
git commit --quiet -m "chore: a submodule"
on_main "$(git rev-parse HEAD)"
git update-index --cacheinfo "160000,${later},vendor"
on_main "$(release 2.5.3)"
git tag 2.5.3
released 2.5.3
# And the release that release-please makes: the version and the changelog.
echo "## 2.6.0" >>CHANGELOG.md
git add CHANGELOG.md
whole=$(release 2.6.0)
on_main "$whole"
git tag 2.6.0
released 2.6.0
tip=$(feature "last")
on_main "$tip"
git update-ref refs/remotes/origin/main "$tip"
# What was never merged, and a manifest that release-please did not write.
git switch --quiet --create somebody
unmerged=$(release 3.0.0)
on_main "$unmerged"
git tag 3.0.0
released 3.0.0
printf '{".":"4.0.0","web":"4.0.0"}\n' >.release-please-manifest.json
git commit --quiet --all -m "chore(release): 4.0.0"
odd=$(git rev-parse HEAD)
git tag 4.0.0
git switch --quiet main

# ── verify ────────────────────────────────────────────────────────────────────────────────────────
: >"$work/output"
expect "a release, when CI has ended for main at its commit" 0 "1.1.0 is a release" \
  github env TESTED_SHA="$good" bash "$script" verify
expect "what it hands to the jobs that build" 0 "tag=1.1.0" cat "$work/output"
expect "and the commit to build" 0 "sha=${good}" cat "$work/output"
expect "the same, started by hand" 0 "1.1.0 is a release" \
  github env TAG=1.1.0 bash "$script" verify

: >"$work/output"
expect "a commit of main that is no release" 0 "is no release" \
  github env TESTED_SHA="$tip" bash "$script" verify
expect "which hands on nothing" 0 "" test ! -s "$work/output"

# 1. One of main's own commits.
expect "a commit inside a merged pull request, which main never was" 1 "is not one of main's own commits" \
  github env TAG=7.7.7 bash "$script" verify
expect "the same, when CI has ended for it" 1 "is not one of main's own commits" \
  github env TESTED_SHA="$hidden" bash "$script" verify
expect "the commit of the pull request of a release, and not what it became on main" 1 "is not one of main's own commits" \
  github env TESTED_SHA="$proposed" bash "$script" verify
expect "a tag on a commit that was never merged" 1 "is not one of main's own commits" \
  github env TAG=3.0.0 bash "$script" verify
# 2. The commit that made this release.
expect "an old commit of main under a new version" 1 "names \"1.0.0\" and not 9.9.9" \
  github env TAG=9.9.9 bash "$script" verify
expect "a commit after the one that made the release" 1 "names 0.9.0 already" \
  github env TAG=0.9.0 bash "$script" verify
expect "a manifest that release-please did not write" 1 "is not what release-please writes" \
  github env TESTED_SHA="$odd" bash "$script" verify
expect "the same, by its tag" 1 "is not what release-please writes" \
  github env TAG=4.0.0 bash "$script" verify
# 3. main was there.
expect "a commit that main was never at, though it is on its line" 1 "main was never at" \
  github env TAG=1.3.0 bash "$script" verify
# 4. The gates of main.
expect "a release of which only the run for its tag has passed" 1 "CI has not passed for main" \
  github env TAG=1.0.0 bash "$script" verify
# 5. The tag and the release.
expect "a release whose tag is on another commit" 1 "somebody has moved it" \
  github env TESTED_SHA="$moved" bash "$script" verify
expect "a release without a tag" 1 "there is no tag 2.1.0" \
  github env TESTED_SHA="$untagged" bash "$script" verify
expect "a tag without a release" 1 "there is no release 1.2.0" \
  github env TAG=1.2.0 bash "$script" verify
expect "a tag that is not there" 1 "there is no tag" \
  github env TAG=8.0.0 bash "$script" verify
# 6. Nothing but the version and the changelog.
expect "a release that brings a change of code with it" 1 "changes more than .release-please-manifest.json and CHANGELOG.md: build.sh." \
  github env TAG=2.2.0 bash "$script" verify
expect "the same, when CI has ended for it" 1 "changes more than" \
  github env TESTED_SHA="$riding" bash "$script" verify
expect "a merge that brings code and a version, of which only the last commit is the release" 1 ": build.sh." \
  github env TESTED_SHA="$carried" bash "$script" verify
expect "a release that moves a file to where the changelog is" 1 ": build.sh." \
  github env TAG=2.4.0 bash "$script" verify
expect "a file that is named as both of the two are" 1 "changes more than" \
  github env TAG=2.5.0 bash "$script" verify
expect "a file in a folder whose name begins as the one of the manifest" 1 ": .release-please-manifest.json.d/build.sh." \
  github env TAG=2.5.1 bash "$script" verify
expect "a file whose name begins as the one of the changelog" 1 ": CHANGELOG.md.sh." \
  github env TAG=2.5.2 bash "$script" verify
expect "a submodule that points elsewhere, of which git was told to say nothing" 1 ": vendor." \
  github env TAG=2.5.3 bash "$script" verify
: >"$work/output"
expect "nothing of all that was handed on" 0 "" test ! -s "$work/output"
expect "a release that changes the version and the changelog" 0 "2.6.0 is a release" \
  github env TESTED_SHA="$whole" bash "$script" verify
expect "which is handed on" 0 "sha=${whole}" cat "$work/output"
: >"$work/output"

for name in main somebody v1.1.0 1.1 1.1.0-rc.1 "1.1.0; id" "\$(id)" "../1.1.0" 01.1.0 1.01.0 1.1.00 $'1.1.0\n'; do
  expect "a name that is no release: \"${name}\"" 1 "is not the tag of a release" \
    github env TAG="$name" bash "$script" verify
done
for commit in "" main "${good:0:12}" "\$(id)" "${good}x"; do
  expect "a commit that is none: \"${commit}\"" 1 "neither the tag of a release nor the commit" \
    github env TESTED_SHA="$commit" bash "$script" verify
done
expect "a commit that is not in the repository" 1 "is not in this repository" \
  github env TESTED_SHA=0000000000000000000000000000000000000001 bash "$script" verify

# An answer of GitHub that is not what was asked for is no "yes".
for answer in "" 1 '{"message":"Not Found"}' $'0\n0' "x[\$(echo ran >&2)]" "main push success" "refs/heads/main"; do
  expect "GitHub says of the runs: \"${answer}\"" 1 "CI has not passed for main" \
    github env GH_RUNS_SAY="$answer" TAG=1.1.0 bash "$script" verify
  expect "GitHub says of the pushes: \"${answer}\"" 1 "main was never at" \
    github env GH_PUSHES_SAY="$answer" TAG=1.1.0 bash "$script" verify
done

# ── attach ────────────────────────────────────────────────────────────────────────────────────────
# built VERSION WORDS: a folder with two packages of that version and their checksums, as a run leaves
# them. Prints the folder.
built() {
  local folder name
  folder=$(mktemp -d -p "$work")
  for name in "zettel-desktop-$1-linux-amd64.deb" "zettel-desktop-$1-mac-arm64.dmg"; do
    echo "$2: ${name}" >"$folder/$name"
    (cd "$folder" && sha256sum "$name" >"$name.sha256")
  done
  echo "$folder"
}
# agrees FOLDER CHECKSUM: the file in FOLDER is what the checksum beside it says.
agrees() {
  (cd "$1" && sha256sum --check --strict --quiet "$2")
}
attached() {
  github env TAG="$1" bash "$script" attach desktop "$2"
}

released 5.0.0
first=$(built 5.0.0 "a first build")
expect "the packages of a release" 0 "has the 2 packages" attached 5.0.0 "$first"
expect "which the release has then" 0 "zettel-desktop-5.0.0-mac-arm64.dmg.sha256" ls "$state/releases/5.0.0"
expect "put there without leave to replace anything" 0 "plain zettel-desktop-5.0.0-linux-amd64.deb" \
  cat "$state/uploads"
: >"$state/uploads"
expect "the same run once more" 0 "already, as this run built them" attached 5.0.0 "$first"
expect "which puts nothing there" 0 "" test ! -s "$state/uploads"
expect "another build for a release that has its packages" 1 "has other bytes than this run built" \
  attached 5.0.0 "$(built 5.0.0 "a second build")"
expect "which changes nothing" 0 "a first build" cat "$state/releases/5.0.0/zettel-desktop-5.0.0-mac-arm64.dmg"

# Somebody put a package there by hand before the run came, with a checksum that is true of it.
released 5.1.0
dmg=zettel-desktop-5.1.0-mac-arm64.dmg
echo "put there by hand" >"$state/releases/5.1.0/$dmg"
(cd "$state/releases/5.1.0" && sha256sum "$dmg" >"$dmg.sha256")
expect "a package that somebody put there before" 1 "has other bytes than this run built of: ${dmg}" \
  attached 5.1.0 "$(built 5.1.0 "the build")"
expect "beside which nothing is put" 0 "" test ! -e "$state/releases/5.1.0/zettel-desktop-5.1.0-linux-amd64.deb"

# A package that was replaced after the run, under the checksum of the first: a later run does not call it well.
released 5.2.0
second=$(built 5.2.0 "the build")
expect "a release that is whole" 0 "has the 2 packages" attached 5.2.0 "$second"
echo "replaced later" >"$state/releases/5.2.0/zettel-desktop-5.2.0-mac-arm64.dmg"
expect "of which a package was replaced since" 1 "has other bytes than this run built" attached 5.2.0 "$second"
# The same for a checksum that was replaced, by the true checksum of another file.
released 5.3.0
third=$(built 5.3.0 "the build")
expect "another release that is whole" 0 "has the 2 packages" attached 5.3.0 "$third"
sha256sum "$script" >"$state/releases/5.3.0/zettel-desktop-5.3.0-mac-arm64.dmg.sha256"
expect "of which a checksum was replaced since" 1 "has other bytes than this run built" attached 5.3.0 "$third"

# One of the two alone is half of something: both come anew, and are the ones of this run.
released 5.4.0
fourth=$(built 5.4.0 "the build")
dmg=zettel-desktop-5.4.0-mac-arm64.dmg
deb=zettel-desktop-5.4.0-linux-amd64.deb
echo "other bytes, without a checksum" >"$state/releases/5.4.0/$dmg"
echo "a checksum without its package" >"$state/releases/5.4.0/$deb.sha256"
: >"$state/uploads"
expect "a package without its checksum, and a checksum without its package" 0 "has the 2 packages" \
  attached 5.4.0 "$fourth"
expect "which are replaced, and only they with leave to" 0 "clobber ${deb} ${deb}.sha256 ${dmg} ${dmg}.sha256" \
  cat "$state/uploads"
expect "by the package of this run" 0 "the build" cat "$state/releases/5.4.0/$dmg"
expect "with its checksum" 0 "" agrees "$state/releases/5.4.0" "$dmg.sha256"
expect "and the other with its own" 0 "" agrees "$state/releases/5.4.0" "$deb.sha256"

# An upload that ends half way is a failed run, and the same run once more makes the release whole.
released 5.5.0
fifth=$(built 5.5.0 "the build")
expect "an upload that ends after one file" 1 "HTTP 502" \
  github env GH_UPLOAD_ENDS_AFTER=1 TAG=5.5.0 bash "$script" attach desktop "$fifth"
expect "after which the run once more" 0 "has the 2 packages" attached 5.5.0 "$fifth"
expect "leaves each package with its checksum" 0 "" agrees "$state/releases/5.5.0" "zettel-desktop-5.5.0-linux-amd64.deb.sha256"

# A file under the name of a package that no run builds: it stays, and the run says that it is there.
released 5.6.0
sixth=$(built 5.6.0 "the build")
arm=zettel-desktop-5.6.0-linux-arm64.deb
echo "put there by hand" >"$state/releases/5.6.0/$arm"
echo "of the server" >"$state/releases/5.6.0/zettel-5.6.0.tgz"
expect "a package on the release that this run does not build" 0 "also has ${arm}, which this run did not build" \
  attached 5.6.0 "$sixth"
expect "which stays as it was" 0 "put there by hand" cat "$state/releases/5.6.0/$arm"
expect "and is said of every run that finds it" 0 "also has ${arm}, which this run did not build" \
  attached 5.6.0 "$sixth"
said=$(attached 5.6.0 "$sixth" 2>&1)
expect "nothing is said of a file of the release that is not of the desktop app" 1 "" \
  grep --quiet --fixed-strings "zettel-5.6.0.tgz" <<<"$said"
expect "nor of the packages of this run" 1 "" grep --quiet "which this run did not build" \
  <<<"$(attached 5.5.0 "$fifth" 2>&1)"

# What a run may bring: packages of this release, each with one line that is its own checksum.
released 6.0.0
dmg=zettel-desktop-6.0.0-mac-arm64.dmg
wrong=$(built 6.0.0 "the build")
echo "other bytes" >"$wrong/$dmg"
expect "a package that is not what its checksum says" 1 "is not the checksum of ${dmg}" attached 6.0.0 "$wrong"
wrong=$(built 6.0.0 "the build")
(cd "$wrong" && sha256sum "$script" >"$dmg.sha256")
expect "a checksum that is true, of another file" 1 "is not the checksum of ${dmg}" attached 6.0.0 "$wrong"
wrong=$(built 6.0.0 "the build")
(cd "$wrong" && sha256sum "$script" >>"$dmg.sha256")
expect "a checksum of two lines" 1 "is not the checksum of ${dmg}" attached 6.0.0 "$wrong"
wrong=$(built 6.0.0 "the build")
sed -i 's/mac-arm64/mac-x64/' "$wrong/$dmg.sha256"
expect "a checksum under another name" 1 "is not the checksum of ${dmg}" attached 6.0.0 "$wrong"
wrong=$(built 6.0.0 "the build")
rm "$wrong/$dmg.sha256"
expect "a package without a checksum" 1 "has no checksum beside it" attached 6.0.0 "$wrong"
wrong=$(built 6.0.0 "the build")
echo "a checksum" >"$wrong/zettel-desktop-6.0.0-win-x64.exe.sha256"
expect "a checksum without a package" 1 "is the checksum of a package that is not there" attached 6.0.0 "$wrong"
wrong=$(built 6.0.0 "the build")
echo "anything" >"$wrong/zettel-desktop-6.0.0-x.dmg#Zettel for macOS"
expect "a name with a label for GitHub in it" 1 "is not a package of 6.0.0" attached 6.0.0 "$wrong"
expect "the packages of another release" 1 "is not a package of 6.0.0" attached 6.0.0 "$first"
expect "a release that is no version" 1 "is not the tag of a release" attached 06.0.0 "$first"
expect "after all of which the release has nothing" 0 "" test -z "$(ls "$state/releases/6.0.0")"
mkdir "$work/empty"
expect "no packages at all" 1 "there are no packages" attached 6.0.0 "$work/empty"

# `ztl` goes on a release by the same rules, under its own name, and neither of the two minds the other.
attached_ztl() {
  github env TAG="$1" bash "$script" attach ztl "$2"
}
released 7.0.0
desktop=$(built 7.0.0 "the build")
ztl="$work/ztl"
mkdir "$ztl"
linux="ztl-7.0.0-linux-x86_64.tar.gz"
mac="ztl-7.0.0-mac-arm64.tar.gz"
echo "for Linux" >"$ztl/$linux"
(cd "$ztl" && sha256sum "$linux" >"$linux.sha256")
expect "ztl beside a release without the desktop app" 0 "has the 1 packages of ztl" attached_ztl 7.0.0 "$ztl"
said=$(attached 7.0.0 "$desktop" 2>&1)
expect "the desktop app beside ztl, of which nothing is said" 1 "" grep --quiet "which this run did not build" <<<"$said"
expect "and it is there" 0 "zettel-desktop-7.0.0-linux-amd64.deb" ls "$state/releases/7.0.0"
# The Mac came later than the rest: the run once more has both, and leaves the one that is there.
echo "for macOS" >"$ztl/$mac"
(cd "$ztl" && sha256sum "$mac" >"$mac.sha256")
: >"$state/uploads"
expect "ztl once more, with a system that was missing" 0 "has the 2 packages of ztl" attached_ztl 7.0.0 "$ztl"
expect "of which only the new one is put there" 0 "plain ${mac} ${mac}.sha256" cat "$state/uploads"
expect "a package of ztl as one of the desktop app" 1 "is not a package of 7.0.0" attached 7.0.0 "$ztl"
expect "a package of the desktop app as one of ztl" 1 "is not a package of 7.0.0" attached_ztl 7.0.0 "$desktop"
expect "a package of something else" 1 "is nothing that is put on a release" \
  github env TAG=7.0.0 bash "$script" attach server "$ztl"

if [[ "$failed" -ne 0 ]]; then
  exit 1
fi
echo "desktop-release.sh lets a release through, and nothing else"
