#!/usr/bin/env bash
set -euo pipefail

# The exporter deliberately resolves the name stable in a sanitized environment.
# Install the exact distribution in this runner's separate rustup home and give it
# that name, so later upstream stable updates cannot change the build.
toolchain=1.97.1
export RUSTUP_HOME="${RUNNER_TEMP}/core-kit-rustup"
rustup toolchain install "$toolchain" --no-self-update --profile minimal --component clippy,rustfmt --target wasm32-unknown-unknown
identity="$(rustup run "$toolchain" rustc -vV)"
host="$(sed -n 's/^host: //p' <<< "$identity")"
ln -s "$toolchain-$host" "$RUSTUP_HOME/toolchains/stable-$host"
[[ "$(rustup run stable rustc -vV)" == "$identity" ]]
rustup default stable
{
  echo "RUSTUP_HOME=$RUSTUP_HOME"
  echo 'RUSTUP_TOOLCHAIN=stable'
} >> "$GITHUB_ENV"
