#!/bin/bash
# Sign the shortcuts and attach them to a GitHub release, so users can install them with one tap.
# Run on a Mac signed in to iCloud, with the GitHub CLI (gh) logged in:
#   ./shortcuts/release.sh v0.1.0
# GitHub Actions can't do this step: signing requires an Apple ID on a Mac.
set -euo pipefail
cd "$(dirname "$0")/.."
tag="${1:?usage: ./shortcuts/release.sh <tag>, e.g. v0.1.0}"
command -v gh >/dev/null || { echo "Install the GitHub CLI first: brew install gh && gh auth login"; exit 1; }
gh release view "$tag" >/dev/null 2>&1 || { echo "Release $tag does not exist yet (push the tag and wait for the Release workflow)."; exit 1; }

git fetch --quiet --tags
git checkout --quiet "$tag" -- shortcuts/unsigned   # sign exactly the shortcuts of this release
./shortcuts/sign.sh
gh release upload "$tag" shortcuts/signed/*.shortcut --clobber
git checkout --quiet HEAD -- shortcuts/unsigned
echo "Attached signed shortcuts to $tag:"
gh release view "$tag" --json assets --jq '.assets[].name'
