#!/usr/bin/env bash
# CI only (`mise run ci:tools`, right after the mise-action step that installs mise alone): installs
# every tool in .mise/config.toml, restoring the installed trees from the cache when an earlier job
# left them there, and uploading them when none had.
#
# Not mise-action's own cache: that lives on the runner's cache disk, which every repository on the
# runner shares, and when it is full each save fails after a round of retries.
#
# Two trees, two objects, downloaded side by side:
#
#   tools/mise/<key>    mise's data directory (every tool but Rust). The key hashes everything that
#                       decides what `mise install --locked` writes: the [tools] and [settings]
#                       tables, .mise/mise.lock, the mise version, the OS and architecture, and the
#                       data directory (shebangs and symlinks hold absolute paths).
#   tools/rustup/<key>  the Rust toolchain. mise installs it through rustup into RUSTUP_HOME,
#                       outside its data directory. The key hashes the `rust` line of [tools],
#                       [settings], the host triple, RUSTUP_HOME and the platform.
#
# A change to any input is a miss, never a stale hit.
#
# The cache is read with s5cmd, itself a mise tool. It is installed first and alone, by the same
# `mise install --locked`, so its download is checked against mise.lock.
#
# A restored tree is not checked against mise.lock again: docs/ci.md, "Trust".
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

if ! cache_ready; then
  mise install --locked
  exit 0
fi

mise install --locked aqua:peak/s5cmd
PATH="$(dirname "$(mise which s5cmd)"):$PATH"
if ! cache_bucket_ready; then
  mise install --locked
  exit 0
fi

data_dir="${MISE_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/mise}"
rustup_home="${RUSTUP_HOME:-$HOME/.rustup}"

tools_key() {
  {
    echo "mise-tools-v1"
    awk '/^\[/ { keep = ($0 ~ /^\[(tools|settings)([].]|$)/) } keep' .mise/config.toml
    cat .mise/mise.lock
    mise --version
    platform_id
    echo "data=${data_dir}"
  } | sha256sum | cut -c1-64
}

# rustup's host triple: the toolchain directory is <version>-<host>.
rust_host() {
  local host=""
  if command -v rustup >/dev/null; then
    host=$(rustup show 2>/dev/null | awk '/^Default host:/ { print $3 }') || host=""
  fi
  echo "${host:-$(uname -m)-unknown-linux-gnu}"
}

rust_key() {
  {
    echo "rustup-toolchain-v1"
    awk '/^\[/ { tools = ($0 == "[tools]") } tools && /^rust *=/' .mise/config.toml
    awk '/^\[/ { keep = ($0 ~ /^\[settings([].]|$)/) } keep' .mise/config.toml
    echo "toolchain=${toolchain}"
    echo "rustup_home=${rustup_home}"
    platform_id
  } | sha256sum | cut -c1-64
}

rust_version=$(mise config get tools.rust.version)
toolchain="${rust_version}-$(rust_host)"
# Each key on a line of its own: in the middle of another command its failure would go unseen.
key=$(tools_key)
tools_object=$(cache_object "tools/mise/${key}.tar.zst")
key=$(rust_key)
rust_object=$(cache_object "tools/rustup/${key}.tar.zst")

SECONDS=0
cache_restore "$rust_object" "$rustup_home" &
rust_pid=$!

tools_status=0
cache_restore "$tools_object" "$data_dir" || tools_status=$?
case "$tools_status" in
  0) annotate notice "mise tools restored in ${SECONDS}s" ;;
  2)
    # A torn tree must not pass for installed tools: start over from nothing.
    annotate warning "could not unpack ${tools_object##*/}: installing every tool from scratch"
    rm -rf "${data_dir:?}/installs"
    mise install --locked aqua:peak/s5cmd
    ;;
esac

rust_status=0
wait "$rust_pid" || rust_status=$?
case "$rust_status" in
  0) annotate notice "Rust ${toolchain} restored in ${SECONDS}s" ;;
  2)
    annotate warning "could not unpack ${rust_object##*/}: installing Rust from scratch"
    rm -rf "${rustup_home:?}/toolchains/${toolchain}" "${rustup_home:?}/update-hashes/${toolchain}"
    ;;
esac

if [[ $rust_status -eq 3 && -z "${ZETTEL_CACHE_OFF:-}" ]]; then
  # That download ran in a shell of its own, so this one does not know yet.
  ZETTEL_CACHE_OFF=1
fi

SECONDS=0
mise install --locked
# The restored tree brings no shims; a later step that is not a mise task reaches tools through them.
mise reshim
echo "mise install --locked took ${SECONDS}s"

if [[ $tools_status -ne 0 ]]; then
  # installs/rust is a link into RUSTUP_HOME, and would dangle.
  cache_save "$tools_object" "$data_dir" --exclude=installs/rust installs
fi
if [[ $rust_status -ne 0 ]]; then
  parts=()
  for part in "toolchains/${toolchain}" "update-hashes/${toolchain}"; do
    if [[ -e "${rustup_home}/${part}" ]]; then
      parts+=("$part")
    fi
  done
  if [[ ${#parts[@]} -gt 0 ]]; then
    cache_save "$rust_object" "$rustup_home" "${parts[@]}"
  else
    annotate warning "no toolchain ${toolchain} under RUSTUP_HOME after the install: not caching Rust"
  fi
fi
