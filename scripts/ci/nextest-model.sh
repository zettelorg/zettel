#!/usr/bin/env bash
# The setup script `model` of nextest (.config/nextest.toml), for the tests of crates/embed and for
# `tests/meaning/` in crates/search-eval: says where the model behind
# search by meaning is, or that there is none and that the tests of the real one test nothing. It gets nothing: that is
# `mise run fetch:model`.
set -euo pipefail
cd "$(dirname "$0")/../.."

# As `zettel` does for itself: `rten` starts a thread for each core otherwise.
echo "RTEN_NUM_THREADS=1" >>"$NEXTEST_ENV"

# Whoever names a folder means it. The tests fail if the model is not there.
if [[ -n "${ZETTEL_MEANING_MODEL:-}" ]]; then
  exit 0
fi
folder=$PWD/models/bekko-embedding-v1-a25m
if [[ -f "$folder/tokenizer.json" && -f "$folder/onnx/model.onnx" ]]; then
  echo "ZETTEL_MEANING_MODEL=$folder" >>"$NEXTEST_ENV"
else
  echo "SKIPPED: the tests of the real model in crates/embed and crates/search-eval. \`mise run fetch:model\` gets it (230 MB)." >&2
fi
