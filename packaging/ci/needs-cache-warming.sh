#!/usr/bin/env bash
# Prints warm=true when the release caches on main need rebuilding, otherwise
# warm=false. A version bump alone changes nothing those caches hold.
#
#   needs-cache-warming.sh <commit before the push>
#
# Reads the cache list with `gh`. Any doubt (no earlier commit, no cache list)
# means warm=true.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
before="${1:-}"
warm() { echo "warm=true"; echo "needs warming: $1" >&2; exit 0; }

git cat-file -e "$before^{commit}" 2>/dev/null || git fetch -q --depth=1 origin "$before" 2>/dev/null ||
  warm "no earlier commit to compare with"

git diff --quiet "$before" HEAD -- packaging .github/workflows/warm-release-cache.yml rust-toolchain.toml .cargo ||
  warm "the packaging, toolchain or this workflow changed"
# Changed lines, without the file headers. Only third-party packages have a source or checksum.
changed() { git diff -U0 "$before" HEAD -- "$@" | grep -E '^[+-]' | grep -vE '^(\+\+\+|---) ' || true; }
changed Cargo.lock | grep -E '^.(source|checksum) = ' >/dev/null && warm "third-party packages changed"
changed '*Cargo.toml' | grep -vE '^.version = "[^"]*"$' >/dev/null && warm "a manifest changed"

caches="$(gh cache list --ref refs/heads/main --key v0-rust-package- --limit 100 --json key --jq '.[].key')" ||
  warm "cannot list the caches"
for name in windows-x64 linux-x64 macos-arm64 macos-x86_64; do
  grep "^v0-rust-package-$name-" <<<"$caches" >/dev/null || warm "the $name cache is gone"
done
echo "warm=false"
