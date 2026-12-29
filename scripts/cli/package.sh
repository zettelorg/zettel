#!/usr/bin/env bash
# `mise run build:cli`: packs `ztl` for this system into target/ztl/, starts it once, and writes a checksum
# beside each package. A release has these files (.github/workflows/cli-release.yaml), and docs/ztl.md says
# what to do with them. ZETTEL_VERSION is the version (default 0.0.0-dev), as for the server.
#
# On Linux it is built with musl and needs nothing of the system that it runs on, so one file is for every
# distribution. On macOS both kinds of processor are built on either. Windows is not among them: ztl does not
# compile there.
#
# It also runs under the bash of macOS, which is 3.2.
set -euo pipefail
cd "$(dirname "$0")/../.."

version=${ZETTEL_VERSION:-0.0.0-dev}
if [[ ! "$version" =~ ^[0-9A-Za-z][0-9A-Za-z.-]*$ ]]; then
  echo "ZETTEL_VERSION is no version: ${version}" >&2
  exit 1
fi

# The name of each package, and the target of Rust that it is built for. The first one is started.
machine="$(uname -s)-$(uname -m)"
case "$machine" in
  Linux-x86_64) packages=(linux-x86_64:x86_64-unknown-linux-musl) ;;
  Linux-aarch64) packages=(linux-arm64:aarch64-unknown-linux-musl) ;;
  Darwin-arm64) packages=(mac-arm64:aarch64-apple-darwin mac-x64:x86_64-apple-darwin) ;;
  Darwin-x86_64) packages=(mac-x64:x86_64-apple-darwin mac-arm64:aarch64-apple-darwin) ;;
  *)
    echo "ztl is not packed on ${machine}" >&2
    exit 1
    ;;
esac

# The files belong to root in the package, or root would unpack them as those of a stranger with that number.
case "$machine" in
  Linux-*) of_root=(--owner=root:0 --group=root:0) ;;
  *) of_root=(--uid 0 --gid 0 --uname root --gname wheel) ;;
esac

checksum() {
  if command -v sha256sum >/dev/null; then
    sha256sum "$1"
  else
    shasum --algorithm 256 "$1"
  fi
}

out=$PWD/target/ztl
rm -rf "$out"
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

started=
for package in "${packages[@]}"; do
  name=ztl-${version}-${package%%:*}.tar.gz
  target=${package#*:}
  rustup target add "$target"
  if [[ "$target" == *-musl ]]; then
    # The one part in C is of `ring`, and uses nothing of a C library that musl has not. So the compiler of this
    # system will do, but for the checked functions of glibc, which it would call by itself.
    export "CC_${target//-/_}=${CC:-cc}" "CFLAGS_${target//-/_}=-U_FORTIFY_SOURCE"
  fi
  ZETTEL_VERSION=$version cargo build --release --locked --package zettel-cli --bin ztl --target "$target"
  built=${CARGO_TARGET_DIR:-target}/${target}/release/ztl

  if [[ "$target" == *-musl ]] && LC_ALL=C readelf --program-headers --wide "$built" | grep --quiet INTERP; then
    echo "${name}: ztl needs libraries of the system, and would not run on every Linux" >&2
    exit 1
  fi

  rm -rf "$work/ztl" "$work/LICENSE" "$work/unpacked"
  install -m 755 "$built" "$work/ztl"
  install -m 644 LICENSE "$work/LICENSE"
  # COPYFILE_DISABLE: or macOS packs a second file with what it knows of each.
  COPYFILE_DISABLE=1 tar "${of_root[@]}" -czf "$out/$name" -C "$work" ztl LICENSE
  (cd "$out" && checksum "$name" >"$name.sha256")

  # What people get is started, from the package. The second one of macOS is for another processor.
  if [[ -z "$started" ]]; then
    started=$name
    mkdir "$work/unpacked"
    tar -xzf "$out/$name" -C "$work/unpacked"
    says=$("$work/unpacked/ztl" --version)
    if [[ "$says" != "ztl ${version}" ]]; then
      echo "${name}: ztl says that it is \"${says}\", and not \"ztl ${version}\"" >&2
      exit 1
    fi
  fi
done

echo "packed, and ${started} was started:"
ls -l "$out"
