#!/usr/bin/env bash
# `mise run test:desktop:release`: tries scripts/ci/desktop-release.sh, the door between a tag and the job
# that signs the desktop app, with a repository and a GitHub that exist only as long as this runs. The
# GitHub is a program called `gh` that answers from files.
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

# ── A repository: main, a release on it, and a tag on a commit that was never merged ──────────────
repo="$work/repo"
git init --quiet --initial-branch=main "$repo"
cd "$repo"
git config user.name "A test"
git config user.email "test@example.org"
# Whoever runs this may sign everything by their own settings, and this repository has no key.
git config commit.gpgSign false
git config tag.gpgSign false
git commit --quiet --allow-empty -m "feat: one"
git tag 1.0.0
git commit --quiet --allow-empty -m "feat: two"
git tag --annotate 1.1.0 -m "1.1.0"
merged=$(git rev-parse HEAD)
git update-ref refs/remotes/origin/main "$merged"
git switch --quiet --create somebody
git commit --quiet --allow-empty -m "feat: never merged"
git tag 9.9.9
git switch --quiet main

# ── A GitHub: which runs of CI have passed, and which releases there are, with their files ───────
bin="$work/bin"
state="$work/github"
mkdir -p "$bin" "$state/releases/1.1.0" "$state/releases/9.9.9"
# One line for each run of CI that has passed: the tag, and its commit.
echo "1.1.0 ${merged}" >"$state/passed"
echo "9.9.9 $(git rev-parse 9.9.9)" >>"$state/passed"
cat >"$bin/gh" <<'GH'
#!/usr/bin/env bash
# Answers what desktop-release.sh asks of GitHub, from the files of $GH_STATE.
set -euo pipefail
case "$1 $2" in
  "api --method")
    sha=$(printf '%s\n' "$@" | sed -n 's/^head_sha=//p')
    tag=$(printf '%s\n' "$@" | sed -n 's/.*head_branch == "\([0-9.]*\)".*/\1/p')
    grep --count --line-regexp --fixed-strings -- "${tag} ${sha}" "$GH_STATE/passed" || true
    ;;
  "release view")
    [[ -d "$GH_STATE/releases/$3" ]] || { echo "release not found" >&2; exit 1; }
    ls "$GH_STATE/releases/$3"
    ;;
  "release upload")
    tag=$3
    # As GitHub, which takes no second file of a name unless it is told to replace the first.
    [[ "$6" == --clobber ]] || { echo "gh: a file of that name may be there" >&2; exit 2; }
    shift 6
    cp "$@" "$GH_STATE/releases/$tag/"
    ;;
  *)
    echo "gh: not expected: $*" >&2
    exit 2
    ;;
esac
GH
chmod +x "$bin/gh"

github() {
  env PATH="$bin:$PATH" GH_STATE="$state" GH_TOKEN=none GITHUB_REPOSITORY=example/zettel \
    GITHUB_ACTIONS="" GITHUB_OUTPUT="$work/output" "$@"
}

# ── verify ────────────────────────────────────────────────────────────────────────────────────────
: >"$work/output"
expect "a release whose commit is in main" 0 "1.1.0 is a release" \
  github env TAG=1.1.0 TESTED_SHA="$merged" bash "$script" verify
expect "what it hands to the jobs that build" 0 "sha=${merged}" cat "$work/output"
expect "the same, started by hand" 0 "1.1.0 is a release" \
  github env TAG=1.1.0 bash "$script" verify

: >"$work/output"
expect "a tag on a commit that was never merged" 1 "not in the history of main" \
  github env TAG=9.9.9 bash "$script" verify
expect "which hands on nothing" 0 "" test ! -s "$work/output"
expect "a tag that was moved after its CI" 1 "somebody has moved it" \
  github env TAG=1.1.0 TESTED_SHA="$(git rev-parse 1.0.0)" bash "$script" verify
expect "a tag whose CI has not passed" 1 "CI has not passed" \
  github env TAG=1.0.0 bash "$script" verify
expect "a tag that is not there" 1 "there is no tag" \
  github env TAG=2.0.0 bash "$script" verify
for name in main somebody v1.1.0 1.1 1.1.0-rc.1 "1.1.0; id" "\$(id)" "../1.1.0" ""; do
  expect "a name that is no release: \"${name}\"" 1 "is not the tag of a release" \
    github env TAG="$name" bash "$script" verify
done
git tag 1.2.0
echo "1.2.0 ${merged}" >>"$state/passed"
expect "a tag without a release" 1 "there is no release 1.2.0" \
  github env TAG=1.2.0 bash "$script" verify

# agrees FOLDER CHECKSUM: the file in FOLDER is what the checksum beside it says.
agrees() {
  (cd "$1" && sha256sum --check --strict --quiet "$2")
}

# ── attach ────────────────────────────────────────────────────────────────────────────────────────
packages="$work/packages"
mkdir "$packages"
for name in zettel-desktop-1.1.0-linux-amd64.deb zettel-desktop-1.1.0-mac-arm64.dmg; do
  echo "the bytes of ${name}" >"$packages/$name"
  (cd "$packages" && sha256sum "$name" >"$name.sha256")
done
expect "the packages of a release" 0 "has the 2 packages" \
  github env TAG=1.1.0 bash "$script" attach "$packages"
expect "which the release has then" 0 "zettel-desktop-1.1.0-mac-arm64.dmg.sha256" \
  ls "$state/releases/1.1.0"

# A second run completes the first. A package that is there with its checksum is left, whatever was built
# this time. One of which only the checksum is there comes anew with a checksum of its own: this time the
# build made other bytes, as it does when it signs.
dmg=zettel-desktop-1.1.0-mac-arm64.dmg
echo "what somebody has downloaded" >"$state/releases/1.1.0/zettel-desktop-1.1.0-linux-amd64.deb"
rm "$state/releases/1.1.0/$dmg"
echo "the bytes of a second build" >"$packages/$dmg"
(cd "$packages" && sha256sum "$dmg" >"$dmg.sha256")
expect "a second run" 0 "has zettel-desktop-1.1.0-linux-amd64.deb and its checksum already" \
  github env TAG=1.1.0 bash "$script" attach "$packages"
expect "which leaves what was there" 0 "what somebody has downloaded" \
  cat "$state/releases/1.1.0/zettel-desktop-1.1.0-linux-amd64.deb"
expect "and brings what was missing" 0 "the bytes of a second build" \
  cat "$state/releases/1.1.0/$dmg"
expect "with the checksum of these bytes, and not the one of the first run" 0 "" \
  agrees "$state/releases/1.1.0" "$dmg.sha256"
# The same the other way round: the package is there, and its checksum is gone.
rm "$state/releases/1.1.0/$dmg.sha256"
echo "the bytes of a third build" >"$packages/$dmg"
(cd "$packages" && sha256sum "$dmg" >"$dmg.sha256")
expect "a run for a package without its checksum" 0 "has the 2 packages" \
  github env TAG=1.1.0 bash "$script" attach "$packages"
expect "which replaces both" 0 "" \
  agrees "$state/releases/1.1.0" "$dmg.sha256"

echo "other bytes" >"$packages/zettel-desktop-1.1.0-mac-arm64.dmg"
expect "a package that is not what its checksum says" 1 "is not what its checksum says" \
  github env TAG=1.1.0 bash "$script" attach "$packages"
rm "$packages/zettel-desktop-1.1.0-mac-arm64.dmg.sha256"
expect "a package without a checksum" 1 "has no checksum beside it" \
  github env TAG=1.1.0 bash "$script" attach "$packages"
echo "a checksum" >"$packages/zettel-desktop-1.1.0-win-x64.exe.sha256"
expect "a checksum without a package" 1 "is the checksum of a package that is not there" \
  github env TAG=1.1.0 bash "$script" attach "$packages"
rm "$packages/zettel-desktop-1.1.0-win-x64.exe.sha256"
expect "the packages of another release" 1 "is not a package of 9.9.9" \
  github env TAG=9.9.9 bash "$script" attach "$packages"
expect "which gets nothing" 0 "" test -z "$(ls "$state/releases/9.9.9")"
mkdir "$work/empty"
expect "no packages at all" 1 "there are no packages" \
  github env TAG=1.1.0 bash "$script" attach "$work/empty"

if [[ "$failed" -ne 0 ]]; then
  exit 1
fi
echo "desktop-release.sh lets a release through, and nothing else"
