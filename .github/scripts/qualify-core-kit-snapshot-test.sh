#!/usr/bin/env bash
set -euo pipefail

scripts="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT
source_dir="$scratch/source"
git init -q "$source_dir"
git -C "$source_dir" -c user.name=Fixture -c user.email=fixture@example.invalid commit --allow-empty -qm 'Core-kit fixture'
sha="$(git -C "$source_dir" rev-parse HEAD)"
versioned=tachiko-core-kit-1.0.0.tar.gz
mkdir "$scratch/qualifier" "$scratch/bin"
cp "$scripts/qualify-core-kit-snapshot.sh" "$scratch/qualifier/"
printf 'echo "{}"\n' > "$scratch/qualifier/core-kit-toolchain.sh"
printf '#!/usr/bin/env bash\nexit 0\n' > "$scratch/bin/node"
printf '#!/usr/bin/env bash\necho "Exact candidate qualification reached" >&2\nexit 73\n' > "$scratch/bin/sudo"
chmod +x "$scratch/bin/"{node,sudo}
export PATH="$scratch/bin:$PATH"

cd "$scratch"
python3 - "$scripts/core-kit-archive.py" <<'PY'
from pathlib import Path
import runpy
import sys

archive = runpy.run_path(sys.argv[1])
for name in sorted(archive["DIRECTORIES"]):
    Path(name).mkdir()
for name in archive["FILES"]:
    Path(name).write_text("{}\n")
PY
python3 "$scripts/core-kit-archive.py" pack | gzip -n > "$versioned"
shasum -a 256 "$versioned" > "$versioned.sha256"
digest="$(shasum -a 256 < core-kit/artifact-manifest.json | cut -d ' ' -f 1)"
if output="$(python3 "$scripts/core-kit-archive.py" verify "$versioned" "$sha" "${digest//?/0}" 2>&1)"; then
  echo "Versioned core-kit accepted a mismatching release smoke digest" >&2
  exit 1
fi
[[ "$output" == *"release smoke manifest digest mismatch"* ]] || { echo "$output" >&2; exit 1; }
python3 "$scripts/core-kit-archive.py" verify "$versioned" "$sha" "$digest"
echo "PASS: versioned archive rejects a mismatching release smoke digest"

export CI_RUN_ID=42 CI_ATTEMPT=1
shasum -a 256 "$versioned" core-kit/artifact-manifest.json > "tachiko-core-kit-$sha.tar.gz.sha256"
jq -n --arg source "$sha" --arg run "$CI_RUN_ID" --arg attempt "$CI_ATTEMPT" \
  --arg browser "$digest" --arg carrier "$digest" \
  '$ARGS.named + {browserTools: {}, carrierTools: {}}' > main-ci.json
bash "$scratch/qualifier/qualify-core-kit-snapshot.sh" "$source_dir" "$scratch" "$scratch/main-ci.json"
jq -e '.proof == "main-ci"' receipt.json >/dev/null
echo "PASS: matching main CI receipt qualifies the candidate"

status=0
output="$(bash "$scratch/qualifier/qualify-core-kit-snapshot.sh" "$source_dir" "$scratch" "" 2>&1)" || status=$?
[[ "$status" == 73 && "$output" == *"Exact candidate qualification reached"* ]] || {
  echo "Expected fallback qualification failure, got exit $status: $output" >&2
  exit 1
}
echo "PASS: no receipt falls back to exact candidate qualification and propagates failure"
