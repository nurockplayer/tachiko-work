#!/usr/bin/env bash
set -euo pipefail
sha="$1"
[[ "$sha" =~ ^[0-9a-f]{40}$ ]] || { echo "Expected a full lowercase commit SHA" >&2; exit 1; }
git merge-base --is-ancestor "$sha^{commit}" HEAD || {
  echo "$sha is outside the dispatch commit's main history" >&2
  exit 1
}
[[ "$(git rev-parse "$sha^{commit}")" == "$sha" ]]

scripts="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
bash "$scripts/publish-core-kit-snapshot.sh" existing "$sha"
if grep -qx "exists=true" "$GITHUB_OUTPUT"; then exit 0; fi
exec bash "$scripts/admit-core-kit-ci.sh" "$sha"
