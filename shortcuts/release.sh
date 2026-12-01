#!/bin/bash
# Sign the shortcuts and commit them to shortcuts/signed/. Every GitHub release then attaches them
# automatically, so this is only needed when tools/make-shortcuts.py changes (CI warns when the
# signed copies are older than the sources).
#
# Run on a Mac signed in to iCloud, with git and the GitHub CLI (gh) logged in:
#   ./shortcuts/release.sh
set -euo pipefail
cd "$(dirname "$0")/.."
command -v gh >/dev/null || { echo "Install the GitHub CLI first: brew install gh && gh auth login"; exit 1; }

git switch --quiet main
git pull --quiet --ff-only
./shortcuts/sign.sh
(cd shortcuts/unsigned && shasum -a 256 *.shortcut) > shortcuts/signed/SOURCE.sha256

if git diff --quiet -- shortcuts/signed && [ -z "$(git ls-files --others --exclude-standard shortcuts/signed)" ]; then
  echo "Signed shortcuts are already up to date."; exit 0
fi
branch="shortcuts/signed-$(date +%Y%m%d-%H%M%S)"
git switch --quiet -c "$branch"
git add shortcuts/signed
git commit --quiet -m "Signed shortcuts from $(git rev-parse --short main)"
git push --quiet -u origin "$branch"
gh pr create --fill
gh pr merge --auto --squash
git switch --quiet main
echo "Opened a pull request with the signed shortcuts. Once it merges, tag the release as usual."
