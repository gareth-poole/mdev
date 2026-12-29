#!/bin/bash
# Install a local build through Homebrew without registering a remote repository.
set -euo pipefail
cd "$(dirname "$0")/.."
export HOMEBREW_NO_AUTO_UPDATE=1
formula=mdev/local/mdev
tap=$(brew --repository mdev/local)
if [[ -e "$tap" && ! -f "$tap/.mdev-local" ]]; then
  echo "Existing tap at $tap is not managed by this script." >&2
  exit 1
fi
./packaging/homebrew.py
if [[ ! -d "$tap" ]]; then
  brew tap-new --no-git mdev/local
  touch "$tap/.mdev-local"
fi
mkdir -p "$tap/Formula"
cp target/homebrew/local/Formula/mdev.rb "$tap/Formula/mdev.rb"
if brew list --versions "$formula" >/dev/null 2>&1; then
  brew reinstall "$formula"
else
  brew install "$formula"
fi
brew test "$formula"
