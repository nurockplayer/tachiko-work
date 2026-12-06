#!/usr/bin/env bash
set -euo pipefail
# JSON string values keep the full compiler identity and runner/tool versions.
jq -n \
  --arg rust "$(rustup run stable rustc -vV)" \
  --arg cargo "$(rustup run stable cargo -V)" \
  --arg node "$(node --version)" --arg pnpm "$(pnpm --version)" \
  --arg cc "$(cc --version)" --arg gzip "$(gzip --version)" \
  --arg python "$(python3 --version)" --arg image "${ImageOS:-local}" \
  --arg image_version "${ImageVersion:-local}" \
  '$ARGS.named'
