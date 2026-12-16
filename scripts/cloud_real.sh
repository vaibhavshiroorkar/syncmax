#!/usr/bin/env bash
# Runs the cloud end-to-end test against real providers (M3 step 10): two
# homes that are never online together sync through each target, then the
# test searches every stored object for the file's name and content and
# deletes its run folder. Targets and logins come from the gitignored
# .env; scripts/cloud-real.env.example lists the variables.
#
# Usage, from the repo root in Git Bash:
#   bash scripts/cloud_real.sh
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ ! -f .env ]]; then
  echo "no .env: copy scripts/cloud-real.env.example to .env and fill it in" >&2
  exit 1
fi
# Git Bash would turn a ROOT of /x into C:/Program Files/Git/x.
export MSYS_NO_PATHCONV=1
set -a
# shellcheck disable=SC1091
source .env
set +a
: "${SYNCMAX_CLOUD_TARGETS:?set SYNCMAX_CLOUD_TARGETS in .env}"
cargo test -p syncmax-cli --test cloud -- --ignored --nocapture real_stores
