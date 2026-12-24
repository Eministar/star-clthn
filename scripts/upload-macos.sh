#!/bin/bash
# Adds the macOS packages to the draft release <tag> of <owner/repo>. The file
# names must match PACKAGE_SUFFIX in app/src-tauri/src/updater.rs.
set -euo pipefail
tag="$1" repo="$2"
bundle=target/universal-apple-darwin/release/bundle
name="STAR.Clothing.Manager_${tag#v}_universal"
out=$(mktemp -d)
cp "$bundle"/dmg/*.dmg "$out/$name.dmg"
cp "$bundle"/macos/*.app.tar.gz "$out/$name.app.tar.gz"
cp "$bundle"/macos/*.app.tar.gz.sig "$out/$name.app.tar.gz.sig"
cd "$out"

gh release download "$tag" --repo "$repo" -p latest.json -p SHA256SUMS.txt
# One universal package serves both architectures.
jq --arg url "https://github.com/$repo/releases/download/$tag/$name.app.tar.gz" --rawfile sig "$name.app.tar.gz.sig" \
  '{url: $url, signature: ($sig | rtrimstr("\n"))} as $p | .platforms += {"darwin-x86_64": $p, "darwin-aarch64": $p}' latest.json > new.json
mv new.json latest.json
grep -v "$name" SHA256SUMS.txt > sums || true
shasum -a 256 "$name.dmg" "$name.app.tar.gz" >> sums
mv sums SHA256SUMS.txt
gh release upload "$tag" --repo "$repo" --clobber "$name.dmg" "$name.app.tar.gz" "$name.app.tar.gz.sig" latest.json SHA256SUMS.txt
