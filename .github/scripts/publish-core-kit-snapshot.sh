#!/usr/bin/env bash
set -euo pipefail
scripts="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
mode="$1"
sha="$2"
tag="core-kit-$sha"
archive="tachiko-core-kit-$sha.tar.gz"
sidecar="$archive.sha256"
repo="repos/$GITHUB_REPOSITORY"

fail() { echo "$*" >&2; exit 1; }

release_for_tag() {
  gh api --paginate "$repo/releases?per_page=100" |
    jq -cs --arg tag "$tag" 'map(.[]) | map(select(.tag_name == $tag)) | first // null'
}

tag_commit() {
  git ls-remote "https://github.com/$GITHUB_REPOSITORY.git" "refs/tags/$tag" "refs/tags/$tag^{}" |
    awk -v ref="refs/tags/$tag" '$2 == ref { tag = $1 }
      $2 == ref "^{}" { peeled = $1 } END { print (peeled ? peeled : tag) }'
}

verify_release() {
  local draft="$1" retry_attestation="${2:-false}" id download asset asset_id
  jq -e --arg tag "$tag" --arg archive "$archive" --arg sidecar "$sidecar" \
    --argjson draft "$draft" '
      .tag_name == $tag and .prerelease == true and .draft == $draft and .immutable == ($draft | not)
      and ([.assets[].name] | sort) == ([$archive, $sidecar] | sort)
      and all(.assets[]; .state == "uploaded")
    ' <<< "$release" >/dev/null || fail "Unexpected snapshot release metadata for $tag"
  [[ "$(tag_commit)" == "$sha" ]] || fail "$tag does not peel to $sha"

  id="$(jq -r '.id' <<< "$release")"
  download="$scratch/release-$id-$draft"
  mkdir "$download"
  for asset in "$archive" "$sidecar"; do
    asset_id="$(jq -r --arg name "$asset" '.assets[] | select(.name == $name) | .id' <<< "$release")"
    gh api -H 'Accept: application/octet-stream' "$repo/releases/assets/$asset_id" > "$download/$asset"
    if [[ -n "${output:-}" ]]; then cmp "$download/$asset" "$output/$asset"; fi
    if [[ "$draft" == false ]]; then
      if [[ "$retry_attestation" == true ]]; then
        verify_published_asset "$tag" "$download/$asset"
      else
        gh release verify-asset "$tag" "$download/$asset" --repo "$GITHUB_REPOSITORY"
      fi
    fi
  done
  python3 "$scripts/core-kit-archive.py" verify "$download/$archive" "$sha"
}

verify_published_asset() {
  local tag="$1" asset="$2" attempt output
  local -a delays=(2 4 8 16 20 20 20)
  for attempt in {0..7}; do
    if output="$(gh release verify-asset "$tag" "$asset" --repo "$GITHUB_REPOSITORY" 2>&1)"; then
      printf '%s\n' "$output"
      return 0
    fi
    if [[ "$output" != *"no attestations found for tag $tag"* ]] || (( attempt == 7 )); then
      printf '%s\n' "$output" >&2
      return 1
    fi
    printf '%s\n' "$output" >&2
    sleep "${delays[$attempt]}"
  done
}

scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT
release="$(release_for_tag)"
if [[ "$(jq -r '.draft' <<< "$release")" == false ]]; then
  verify_release false
  echo "Existing verified snapshot: $tag"
  if [[ "$mode" == existing ]]; then echo 'exists=true' >> "$GITHUB_OUTPUT"; fi
  exit 0
fi
if [[ "$mode" == existing ]]; then
  echo 'exists=false' >> "$GITHUB_OUTPUT"
  exit 0
fi

output="$(cd "$3" && pwd)"
python3 "$scripts/core-kit-archive.py" verify "$output/$archive" "$sha"
manifest="$(tail -n 1 "$output/$sidecar" | cut -d ' ' -f 1)"
jq -e --arg sha "$sha" --arg digest "$manifest" \
  '.source == $sha and .manifest == $digest' "$output/receipt.json" >/dev/null

target="$(tag_commit)"
if [[ -z "$target" ]]; then
  gh api -X POST "$repo/git/refs" -f ref="refs/tags/$tag" -f sha="$sha" >/dev/null || \
    fail "Could not create $tag. An authorized operator can create it at $sha and rerun."
fi
[[ "$(tag_commit)" == "$sha" ]] || fail "$tag does not peel to $sha"

if [[ "$release" == null ]]; then
  {
    printf 'Experimental browser core-kit snapshot at `%s`.\n' "$sha"
    echo
    echo 'Gate receipt'
    echo '```json'
    cat "$output/receipt.json"
    echo '```'
  } > "$scratch/notes"
  release="$(gh api -X POST "$repo/releases" -f tag_name="$tag" -F draft=true -F prerelease=true \
    -f make_latest=false -f name="Experimental Sheet core-kit snapshot at $sha" -F body=@"$scratch/notes")"
fi

# Resume a staged draft by uploading only absent assets. Refuse stale or partial
# uploads with conflicting bytes and leave them available for operator diagnosis.
jq -e --arg archive "$archive" --arg sidecar "$sidecar" --arg digest "$manifest" '
  .draft == true and .prerelease == true and (.body | contains($digest))
  and all(.assets[]; .state == "uploaded" and (.name == $archive or .name == $sidecar))
' <<< "$release" >/dev/null || fail "Conflicting snapshot draft for $tag"
for asset in "$archive" "$sidecar"; do
  uploaded_digest="$(jq -r --arg asset "$asset" '.assets[] | select(.name == $asset) | .digest' <<< "$release")"
  if [[ -z "$uploaded_digest" ]]; then
    gh release upload "$tag" "$output/$asset" --repo "$GITHUB_REPOSITORY"
  else
    [[ "$uploaded_digest" == "sha256:$(shasum -a 256 < "$output/$asset" | cut -d ' ' -f 1)" ]] ||
      fail "Conflicting draft asset $asset"
  fi
done
id="$(jq -r '.id' <<< "$release")"
release="$(gh api "$repo/releases/$id")"
verify_release true
# This is the sole publication call. The operator verifies the repository has
# immutable releases enabled before dispatch (the job token has no admin read).
release="$(gh api -X PATCH "$repo/releases/$id" -F draft=false -F prerelease=true -f make_latest=false)"
verify_release false true
echo "Published immutable snapshot: $tag"
