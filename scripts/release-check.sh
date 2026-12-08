#!/usr/bin/env bash
# Release checks (plan 11.2). Usage:
#   scripts/release-check.sh version [vX.Y.Z]   tag (or $GITHUB_REF_NAME) matches Cargo + ui versions
#   scripts/release-check.sh size FILE...       every installer is at most 20 MB
#   scripts/release-check.sh sums DIR           writes DIR/SHA256SUMS.txt over the files in DIR
set -euo pipefail

MAX_BYTES=$((20 * 1024 * 1024))
root="$(cd "$(dirname "$0")/.." && pwd)"

case "${1:-}" in
version)
  tag="${2:-${GITHUB_REF_NAME:-}}"
  cargo_v="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)"
  ui_v="$(sed -n 's/^  "version": "\(.*\)",/\1/p' "$root/ui/package.json" | head -1)"
  [ "$cargo_v" = "$ui_v" ] || { echo "Cargo.toml $cargo_v != ui/package.json $ui_v" >&2; exit 1; }
  if [ -n "$tag" ] && [ "$tag" != "v$cargo_v" ]; then
    echo "tag $tag != v$cargo_v" >&2
    exit 1
  fi
  grep -q "^## \[$cargo_v\]" "$root/CHANGELOG.md" || { echo "CHANGELOG.md has no [$cargo_v] section" >&2; exit 1; }
  echo "version ok: $cargo_v"
  ;;
size)
  shift
  [ "$#" -gt 0 ] || { echo "size: no files" >&2; exit 1; }
  bad=0
  for f in "$@"; do
    n="$(wc -c <"$f" | tr -d ' ')"
    echo "$(basename "$f"): $((n / 1024)) KiB"
    [ "$n" -le "$MAX_BYTES" ] || { echo "  over 20 MB" >&2; bad=1; }
  done
  exit "$bad"
  ;;
sums)
  dir="${2:?sums: DIR}"
  if command -v sha256sum >/dev/null; then hash=(sha256sum); else hash=(shasum -a 256); fi
  (cd "$dir" && find . -maxdepth 1 -type f ! -name SHA256SUMS.txt -exec basename {} \; | LC_ALL=C sort |
    while read -r f; do "${hash[@]}" "$f"; done >SHA256SUMS.txt)
  cat "$dir/SHA256SUMS.txt"
  ;;
*)
  sed -n '2,5p' "$0" >&2
  exit 2
  ;;
esac
