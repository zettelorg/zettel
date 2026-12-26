#!/usr/bin/env bash
# CI only (`mise run ci:cargo-mirror`, before anything else that runs cargo): downloads crates through
# a crates.io mirror when the repository or its owner names one, and from crates.io when not.
#
#   CARGO_MIRROR_INDEX  the mirror's sparse index as cargo writes it: `sparse+https://<host>/<path>/`.
#                       An Actions variable, so that the host is not written into the repository.
#   KELLNR_TOKEN        the token cargo sends to the mirror (a kellnr server). A secret.
#
# Only this step gets the two. When both are set and the mirror answers, it writes CARGO_HOME's
# config.toml (crates.io replaced by the registry `kellnr-cratesio`) and credentials.toml, and a copy
# of both for the image build's secret mounts (ZETTEL_CARGO_MIRROR_DIR, scripts/ci/image-build.sh).
# When either is missing or the mirror does not answer, nothing changes.
#
# A mirror cannot change what is compiled: cargo checks every crate against the sha256 in Cargo.lock.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

index=${CARGO_MIRROR_INDEX:-}
token=${KELLNR_TOKEN:-}
registry=kellnr-cratesio

if [[ -z "$index" || -z "$token" ]]; then
  echo "crates come from crates.io (CARGO_MIRROR_INDEX and KELLNR_TOKEN are not both set)"
  exit 0
fi
case "$index" in
  sparse+https://*/) ;;
  *)
    annotate warning "CARGO_MIRROR_INDEX must look like sparse+https://<host>/<path>/; crates come from crates.io"
    exit 0
    ;;
esac
# Both go into TOML strings below.
if [[ "$index$token" == *[\"\\[:cntrl:]]* ]]; then
  annotate warning "CARGO_MIRROR_INDEX or KELLNR_TOKEN holds a quote, backslash or control character; crates come from crates.io"
  exit 0
fi

# The mirror must answer the token before cargo is pointed at it: a mirror that is down or
# refuses the token would otherwise fail every build instead of slowing it down. The header goes
# through stdin, so the token is on no command line.
if ! printf 'Authorization: %s\n' "$token" |
  curl -fsS --connect-timeout 5 --max-time 15 --retry 2 -o /dev/null -H @- "${index#sparse+}config.json"; then
  annotate warning "the crates.io mirror in CARGO_MIRROR_INDEX did not answer with KELLNR_TOKEN; crates come from crates.io"
  exit 0
fi

cargo_home="${CARGO_HOME:-$HOME/.cargo}"
if [[ -f "${cargo_home}/config.toml" ]] && grep -qE '^\[(source\.crates-io|registries\.kellnr-cratesio)\]' "${cargo_home}/config.toml"; then
  annotate warning "${cargo_home}/config.toml already configures crates.io's source; leaving it as it is"
  exit 0
fi

dir="${RUNNER_TEMP:-${TMPDIR:-/tmp}}/cargo-mirror"
mkdir -p "$dir" "$cargo_home"
chmod 0700 "$dir"
cat >"${dir}/config.toml" <<EOF
# Written by scripts/ci/cargo-mirror.sh for this CI job only.
[source.crates-io]
replace-with = "${registry}"

[registries.${registry}]
index = "${index}"
# An authenticated registry needs a credential provider named; this one reads credentials.toml.
credential-provider = "cargo:token"
EOF
(
  umask 077
  cat >"${dir}/credentials.toml" <<EOF
[registries.${registry}]
token = "${token}"
EOF
)

{
  echo
  cat "${dir}/config.toml"
} >>"${cargo_home}/config.toml"
(
  umask 077
  {
    echo
    cat "${dir}/credentials.toml"
  } >>"${cargo_home}/credentials.toml"
)
chmod 0600 "${cargo_home}/credentials.toml"

export_env ZETTEL_CARGO_MIRROR_DIR "$dir"
annotate notice "crates come from the CARGO_MIRROR_INDEX mirror"
