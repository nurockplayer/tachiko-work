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

runs="repos/$GITHUB_REPOSITORY/actions"
run="$(gh api --paginate "$runs/workflows/ci.yml/runs?branch=main&event=push&status=success&head_sha=$sha" |
  jq -sce --arg sha "$sha" --arg repo "$GITHUB_REPOSITORY" '
    first(.[].workflow_runs[] | select(.head_sha == $sha and .head_branch == "main"
      and .event == "push" and .conclusion == "success" and .head_repository.full_name == $repo))
  ')" || { echo "No successful main-push ci.yml run for $sha" >&2; exit 1; }
id="$(jq -r '.id' <<< "$run")"
attempt="$(jq -r '.run_attempt' <<< "$run")"
jobs="$(gh api --paginate "$runs/runs/$id/jobs?filter=latest&per_page=100")"
jq -se --argjson attempt "$attempt" '
  [.[].jobs[]] as $jobs |
  ["Browser client release-equivalent gate", "Browser client carrier evidence"] |
  all(. as $gate | any($jobs[]; .name == $gate and .conclusion == "success" and .run_attempt <= $attempt))
' <<< "$jobs" >/dev/null || { echo "CI run $id attempt $attempt lacks a required successful gate" >&2; exit 1; }

receipt_id=""
# Reruns may reuse successful jobs from earlier attempts. They admit the SHA,
# but only gates executed together in this attempt can qualify these bytes.
if jq -se --argjson attempt "$attempt" '
    [.[].jobs[]] as $jobs |
    ["Browser client release-equivalent gate", "Browser client carrier foundation",
      "Browser client carrier Worker acceptance", "Browser client carrier evidence"] |
    all(. as $gate | any($jobs[]; .name == $gate and .conclusion == "success" and .run_attempt == $attempt))
  ' <<< "$jobs" >/dev/null; then
  receipt="core-kit-receipt-${sha}-${attempt}"
  receipt_id="$(gh api --paginate "$runs/runs/$id/artifacts?name=$receipt" |
    jq -sr --arg name "$receipt" --arg sha "$sha" --argjson id "$id" '
      .[].artifacts[] | select(.name == $name and .expired == false
        and .workflow_run.id == $id and .workflow_run.head_sha == $sha) | .id
    ')"
fi
{
  echo "ci_run=$id"
  echo "ci_attempt=$attempt"
  echo "receipt_id=$receipt_id"
} >> "$GITHUB_OUTPUT"
