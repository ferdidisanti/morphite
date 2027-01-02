#!/usr/bin/env bash
# Publishes the version in Cargo.toml as a GitHub release.
# With --dry-run it only builds the files and the notes in dist/.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
if ! [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "The version in Cargo.toml is not like 1.2.3: $version"
  exit 1
fi
if [ "$version" = 0.0.0 ]; then
  echo "Version 0.0.0 is never published."
  exit 0
fi
tag="v$version"

if [ "${1:-}" != --dry-run ]; then
  found=$(git ls-remote origin "refs/tags/$tag")
  if [ -n "$found" ]; then
    echo "$tag exists, so there is nothing to publish."
    exit 0
  fi
fi

mkdir -p dist
# The notes are the part of CHANGELOG.md below the heading of this version.
awk -v version="$version" '
  /^## / { on = ($2 == version); next }
  on
' CHANGELOG.md > dist/notes.md
if ! grep -q "[^[:space:]]" dist/notes.md; then
  echo "CHANGELOG.md has no notes below \"## $version\"."
  exit 1
fi

pwsh -NoProfile -File scripts/package.ps1

folder=target/package
files=("morphite-$version-setup.exe" "morphite-$version-portable.zip")

printf '\n## SHA-256\n\n```\n%s\n```\n' "$(cd "$folder" && sha256sum -t "${files[@]}" | sed 's/ \*/  /')" >> dist/notes.md

if [ "${1:-}" = --dry-run ]; then
  cat dist/notes.md
  exit 0
fi

gh release create "$tag" "${files[@]/#/$folder/}" \
  --target "$(git rev-parse HEAD)" \
  --title "$tag - Morphite" \
  --notes-file dist/notes.md \
  --latest
