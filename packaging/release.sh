#!/bin/bash
# Stage a release candidate for review. No upload, tag, push or tap changes.
set -euo pipefail
cd "$(dirname "$0")/.."
repo=${1%/}
if [[ ! $repo =~ ^https://github\.com/[[:alnum:]_-]+/[[:alnum:]_.-]+$ ]]; then
  echo 'Supply the source repository URL https://github.com/OWNER/REPO' >&2
  exit 2
fi
version=$(cargo metadata --locked --no-deps --format-version=1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["packages"][0]["version"])')
asset="mdev-$version-arm64-macos.tar.gz"
out=target/homebrew/release
./packaging/homebrew.py --homepage "$repo" --asset-base "$repo/releases/download/v$version"
# Keep a previous version out of the artifact upload.
if find "$out" -name '*.tar.gz' ! -name "$asset" | grep -q .; then
  echo 'Move earlier archives out of target/homebrew/release before staging a new version.' >&2
  exit 1
fi
cp "target/homebrew/$asset" "$out/"
cd "$out"
shasum -a 256 "$asset" > SHA256SUMS
grep -Fq "$(cut -d' ' -f1 SHA256SUMS)" Formula/mdev.rb
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tar -xzf "$asset" -C "$tmp"
codesign --verify "$tmp/mdev"
test "$("$tmp/mdev" --version)" = "mdev $version"
(cd "$tmp" && ./mdev init 18080 nginx && grep -qx 'server: nginx' .mdev.yaml)
echo "Prepared v$version in $PWD. Nothing was published."
