#!/usr/bin/env bash
set -euo pipefail

repo_root="${1:-$(cd -- "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)}"
consumer_dir="${repo_root}/examples/experimental-designer-client"
vendor_dir="${consumer_dir}/vendor/tachiko"
tmp_root="$(cd -- "${TMPDIR:-/tmp}" && pwd -P)" || {
  echo "experimental-designer-client-smoke: could not resolve TMPDIR: ${TMPDIR:-/tmp}" >&2
  exit 1
}
case "${tmp_root}/" in
  "${repo_root}/"*)
    tmp_root="$(cd -- /tmp && pwd -P)" || {
      echo "experimental-designer-client-smoke: could not resolve /tmp" >&2
      exit 1
    }
    case "${tmp_root}/" in
      "${repo_root}/"*)
        echo "experimental-designer-client-smoke: no temporary directory outside the source checkout" >&2
        exit 1 ;;
    esac ;;
esac
check_dir="$(mktemp -d "${tmp_root}/tachiko-experimental-client-smoke.XXXXXX")"
check_dir="$(cd -- "${check_dir}" && pwd -P)"
acceptance_runner="${repo_root}/scripts/experimental-designer-client-acceptance.sh"

smoke_completed=0
rm -rf -- "${consumer_dir}/vendor"
cleanup() {
  local status="$?"
  local primary_export="${check_dir}/primary-vendor"
  trap - EXIT

  if [[ "${status}" -eq 0 && "${smoke_completed}" -eq 1 ]]; then
    if ! rm -rf -- "${consumer_dir}/vendor" "${check_dir}"; then
      echo "experimental-designer-client-smoke: could not clean successful smoke outputs" >&2
      exit 1
    fi
    exit 0
  fi

  if [[ "${status}" -eq 0 ]]; then
    echo "experimental-designer-client-smoke: smoke exited before completion; retaining diagnostics" >&2
    status=1
  fi
  if [[ -d "${vendor_dir}" && ! -L "${vendor_dir}" ]]; then
    if mv -- "${vendor_dir}" "${primary_export}"; then
      echo "experimental-designer-client-smoke: retained primary export: ${primary_export}" >&2
    else
      echo "experimental-designer-client-smoke: could not retain primary export; leaving sole evidence at: ${vendor_dir}" >&2
    fi
  fi
  if [[ -d "${check_dir}/kit" && ! -L "${check_dir}/kit" ]]; then
    echo "experimental-designer-client-smoke: retained comparison export: ${check_dir}/kit" >&2
  fi
  echo "experimental-designer-client-smoke: retained diagnostic directory: ${check_dir}" >&2
  exit "${status}"
}
trap cleanup EXIT

[[ -x "${acceptance_runner}" ]] || {
  echo "experimental-designer-client-smoke: acceptance runner is missing or not executable" >&2
  exit 1
}
source_commit="$(git -C "${repo_root}" rev-parse --verify HEAD^{commit})" ||
  { echo "experimental-designer-client-smoke: HEAD must resolve to a source commit" >&2; exit 1; }
[[ "${source_commit}" =~ ^[0-9a-f]{40}$ ]] ||
  { echo "experimental-designer-client-smoke: source Git object format must provide a 40-character commit ID" >&2; exit 1; }

require_no_matches() {
  local boundary="$1"
  local status
  shift

  if "$@"; then
    echo "experimental-designer-client-smoke: ${boundary}" >&2
    exit 1
  else
    status=$?
  fi

  if [[ ${status} -ne 1 ]]; then
    echo "experimental-designer-client-smoke: source-boundary scan failed (rg exit ${status})" >&2
    exit 1
  fi
}

if [[ $# -eq 2 ]]; then
  mkdir -p "$(dirname "${vendor_dir}")"
  cp -R -- "$2" "${vendor_dir}"
else
  bash "${repo_root}/scripts/export-experimental-designer-client.sh" "${vendor_dir}"
  bash "${repo_root}/scripts/export-experimental-designer-client.sh" "${check_dir}/kit"
  diff -qr "${vendor_dir}" "${check_dir}/kit"
fi

expected_files=$'README.md\nartifact-manifest.json\ndesigner_runtime.wasm\nexperimental-client.d.ts\nexperimental-client.js\nexperimental-client.worker.d.ts\nexperimental-client.worker.js\nhost/project-transfer.d.ts\nhost/project-transfer.js\nnotices/LICENSE-APACHE\nnotices/LICENSE-MIT\nnotices/THIRD_PARTY_LICENSES.md\npackage.json\nruntime/client.d.ts\nruntime/client.js\nruntime/interop-protocol.d.ts\nruntime/interop-protocol.js\nruntime/protocol.d.ts\nruntime/protocol.js\nruntime/wasm-bridge.d.ts\nruntime/wasm-bridge.js\nruntime/worker-client.d.ts\nruntime/worker-client.js\nruntime/worker-runtime.d.ts\nruntime/worker-runtime.js'
actual_files="$(find "${vendor_dir}" -type f -print | sed "s#${vendor_dir}/##" | LC_ALL=C sort)"
if [[ "${actual_files}" != "${expected_files}" ]]; then
  echo "experimental-designer-client-smoke: exported kit shape changed unexpectedly" >&2
  diff -u <(printf '%s\n' "${expected_files}") <(printf '%s\n' "${actual_files}") || true
  exit 1
fi

# diff -qr proves two exports match. This independently verifies that one
# export names every artifact byte and notice, while excluding only the
# manifest from its own digest list.
pnpm --dir "${repo_root}/packages/browser-client" exec node --input-type=module --eval '
  import assert from "node:assert/strict";
  import {createHash} from "node:crypto";
  import {lstat,readFile,readdir} from "node:fs/promises";
  import path from "node:path";
  const root=process.argv[1];
  const manifest=JSON.parse(await readFile(path.join(root,"artifact-manifest.json"),"utf8"));
  assert.equal(manifest.sourceRepository,"nurockplayer/tachiko-work");
  assert.match(manifest.sourceCommit,/^[a-f0-9]{40}$/);
  assert.equal(manifest.stability,"experimental");
  assert.equal(manifest.entry,"experimental-client.js");
  assert.ok(Array.isArray(manifest.files)&&manifest.files.length>0);
  assert.deepEqual(manifest.licenseNotices,["notices/LICENSE-APACHE","notices/LICENSE-MIT","notices/THIRD_PARTY_LICENSES.md"]);
  const declared=new Map();
  for(const file of manifest.files){
    assert.equal(typeof file.path,"string");
    assert.match(file.sha256,/^[a-f0-9]{64}$/);
    assert.ok(!declared.has(file.path),`duplicate manifest asset: ${file.path}`);
    declared.set(file.path,file.sha256);
    const absolute=path.join(root,file.path);
    assert.equal((await lstat(absolute)).isSymbolicLink(),false,`symlinked asset: ${file.path}`);
    assert.equal(createHash("sha256").update(await readFile(absolute)).digest("hex"),file.sha256,`digest mismatch: ${file.path}`);
  }
  const actual=[];
  async function walk(directory,prefix=""){
    for(const item of await readdir(directory,{withFileTypes:true})){
      assert.equal(item.isSymbolicLink(),false,`symlink in artifact: ${prefix}${item.name}`);
      const relative=prefix+item.name;
      if(item.isDirectory()) await walk(path.join(directory,item.name),relative+"/");
      else actual.push(relative);
    }
  }
  await walk(root);
  assert.deepEqual(actual.filter(file=>file!=="artifact-manifest.json").sort(),[...declared.keys()].sort());
  for(const notice of manifest.licenseNotices) assert.ok(declared.has(notice),`undeclared notice: ${notice}`);
' "${vendor_dir}"

require_no_matches "consumer imports private Designer source" \
  rg -n 'apps/designer|src/runtime|src/host' "${consumer_dir}/src"
require_no_matches "emitted JavaScript retains source-only imports" \
  rg -n '\.ts"' "${vendor_dir}" -g '*.js'
pnpm --dir "${repo_root}/packages/browser-client" exec node \
  --eval 'const manifest = JSON.parse(require("node:fs").readFileSync(process.argv[1], "utf8")); if (manifest.private !== true || manifest.packageManager !== "pnpm@11.25.0") process.exit(1);' \
  "${vendor_dir}/package.json"

pnpm --dir "${repo_root}/packages/browser-client" exec tsc \
  --project "${consumer_dir}/tsconfig.json" \
  --noEmit \
  --pretty false

pnpm --dir "${repo_root}/packages/browser-client" exec node "${repo_root}/tests/consumer-kit/display-name-repair.mjs" "${vendor_dir}"

# Worker parity must compare against fresh native results from this tree.
export TACHIKO_FIELD_EXPLANATION_CAPTURE="${check_dir}/field-explanation-capture.json"
cargo test \
  --manifest-path "${repo_root}/packages/browser-client/runtime/Cargo.toml" \
  --locked --test field_explanation_acceptance

pnpm --dir "${repo_root}/packages/browser-client" exec playwright test \
  --config playwright.config.ts \
  --output "${check_dir}/playwright-results"

# This consumes the just-built primary vendor kit without rebuilding it. It
# proves the preserved C1 and runtime-canary contracts against the same source
# identity captured before export; a manifest cannot vouch for itself.
bash "${acceptance_runner}" "${vendor_dir}" "${source_commit}"

if [[ -n "${TACHIKO_V3_CI_EVIDENCE_ROOT:-}" ]]; then
  bash "${repo_root}/scripts/v3-worker-ci.sh" "${TACHIKO_V3_CI_EVIDENCE_ROOT}"
fi

if [[ -n "${TACHIKO_CORE_KIT_SMOKE_DIGEST:-}" ]]; then
  shasum -a 256 < "${vendor_dir}/artifact-manifest.json" | cut -d ' ' -f 1 > "${TACHIKO_CORE_KIT_SMOKE_DIGEST}"
fi

smoke_completed=1
echo "experimental Designer client smoke passed"
