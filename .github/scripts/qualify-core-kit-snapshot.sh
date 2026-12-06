#!/usr/bin/env bash
set -euo pipefail
scripts="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$scripts/../.." && pwd)"
source_dir="$1"
output="$2"
ci_receipt="$3"
sha="$(git -C "$source_dir" rev-parse HEAD)"
archive="tachiko-core-kit-${sha}.tar.gz"
kit="$output/core-kit"
digest="$(cut -d ' ' -f 1 < "$output/$archive.sha256" | tail -n 1)"
tools="$(bash "$scripts/core-kit-toolchain.sh")"

if [[ -f "$ci_receipt" ]] && jq -e --arg sha "$sha" --arg digest "$digest" \
  --arg run "$CI_RUN_ID" --arg attempt "$CI_ATTEMPT" --argjson tools "$tools" '
    .source == $sha and .run == $run and .attempt == $attempt and
    .browser == $digest and .carrier == $digest and
    .browserTools == $tools and .carrierTools == $tools
  ' "$ci_receipt" >/dev/null; then
  proof=main-ci
  gate_run="$CI_RUN_ID"
  gate_attempt="$CI_ATTEMPT"
else
  echo "Main CI receipt unavailable or different. Qualifying the exact snapshot candidate."
  evidence="$(mktemp -d)"
  trap 'rm -rf -- "$evidence"' EXIT
  cd "$source_dir"
  sudo apt-get update
  sudo apt-get install --yes --no-install-recommends ripgrep
  pnpm --dir packages/browser-client install --frozen-lockfile
  pnpm --dir packages/browser-client exec playwright install --with-deps chromium
  TACHIKO_CORE_KIT_SMOKE_DIGEST="$evidence/browser.sha256" \
    bash "$root/scripts/browser-client-check.sh" "$source_dir" "$kit"
  [[ "$(cat "$evidence/browser.sha256")" == "$digest" ]]
  node acceptance/scalar-carrier/run.mjs "$kit/designer_runtime.wasm" "$evidence/scalar"
  oracle=acceptance/bounded-text-capacity/rectangle_oracle.py
  python3 "$oracle" generate "$evidence/fixtures"
  node acceptance/bounded-text-capacity/rectangle_wire.mjs "$kit/designer_runtime.wasm" \
    "$evidence/fixtures" "$evidence/wire"
  python3 "$oracle" verify "$evidence/wire" "$evidence/fixtures"
  pnpm --dir packages/browser-client exec node e2e/rectangular-capacity.mjs \
    "$kit" "$evidence/fixtures" "$evidence/worker"
  python3 "$oracle" verify "$evidence/worker" "$evidence/fixtures"
  (cd "$output" && shasum -a 256 -c "$archive.sha256")
  WORK_CLIENT_KIT="$kit" WORK_CORE_COMMIT="$sha" node "$root/tests/consumer-kit/seed/tests/kit.mjs"

  proof=exact-candidate
  gate_run="$GITHUB_RUN_ID"
  gate_attempt="$GITHUB_RUN_ATTEMPT"
fi

jq -n --arg source "$sha" --arg manifest "$digest" --arg proof "$proof" \
  --arg ci_run "$CI_RUN_ID" --arg ci_attempt "$CI_ATTEMPT" \
  --arg gate_run "$gate_run" --arg gate_attempt "$gate_attempt" --argjson tools "$tools" \
  '$ARGS.named' > "$output/receipt.json"
