#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
source_dir="${1:-$root}"
scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT
bash "$root/.github/scripts/build-core-kit-snapshot.sh" "$source_dir" "$scratch"
