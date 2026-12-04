#!/usr/bin/env bash
set -euo pipefail
scripts="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source_dir="$(cd "$1" && pwd)"
output="$(cd "$2" && pwd)"
sha="$(git -C "$source_dir" rev-parse HEAD)"
archive="tachiko-core-kit-${sha}.tar.gz"

# Exporter owns and cleans a fresh source, target and Cargo home on each call.
# Keep its physical scratch slot stable across calls, as required by the producer.
scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT
for run in first second; do
  mkdir "$scratch/$run"
  bash "$source_dir/scripts/export-experimental-designer-client.sh" "$scratch/$run/core-kit"
  (cd "$scratch/$run" && python3 "$scripts/core-kit-archive.py" pack | gzip -n > "$archive")
done
diff -qr "$scratch/first/core-kit" "$scratch/second/core-kit"
cmp "$scratch/first/$archive" "$scratch/second/$archive"

(
  cd "$scratch/first"
  shasum -a 256 "$archive" core-kit/artifact-manifest.json > "$archive.sha256"
  shasum -a 256 -c "$archive.sha256"
  python3 "$scripts/core-kit-archive.py" verify "$archive" "$sha"
)
mv "$scratch/first/$archive" "$scratch/first/$archive.sha256" "$output"
# Candidate tree stays out of the artifact passed to the publisher.
mv "$scratch/first/core-kit" "$output"
