#!/usr/bin/env bash
# Runs Kairo with hot reload: save a UI file and the open window changes, with
# no restart. Needs the Dioxus CLI in its own folder (Deno also has a `dx`):
#
#   cargo install dioxus-cli --version 0.7.10 --locked --root ~/.local/dioxus-cli
#
# Only code that draws is patched. Stop this before adding or changing struct
# fields (the running app can crash), startup code or Cargo.toml, then run again.
set -euo pipefail
cd "$(dirname "$0")/.."

dx="${KAIRO_DX:-$HOME/.local/dioxus-cli/bin/dx}"
if [[ ! -x "$dx" ]]; then
  echo "dev-hot: no Dioxus CLI at $dx. Install it with:" >&2
  echo "  cargo install dioxus-cli --version 0.7.10 --locked --root ~/.local/dioxus-cli" >&2
  exit 1
fi

# dx builds only the app; the engine sits beside the ordinary build.
cargo build -p kairo-engine
export KAIRO_ENGINE_BINARY="$PWD/target/debug/kairo-engine"
exec "$dx" serve --hot-patch --desktop --package kairo --features hot-reload "$@"
