#!/bin/bash
# Sign Syncta's generated shortcuts so iPhone, iPad and Mac can import them.
# Run on a Mac signed in to iCloud:   ./shortcuts/sign.sh
# Output: shortcuts/signed/*.shortcut  (AirDrop them to your iPhone/iPad, or double-click on the Mac)
set -euo pipefail
cd "$(dirname "$0")"
command -v shortcuts >/dev/null || { echo "The 'shortcuts' command needs macOS 12 or later."; exit 1; }
mkdir -p signed
status=0
for f in unsigned/*.shortcut; do
  out="signed/$(basename "$f")"
  rm -f "$out"
  if ! shortcuts sign --mode anyone --input "$f" --output "$out"; then
    echo "FAILED  $(basename "$f")"; status=1; continue
  fi
  # Signed shortcuts are Apple Encrypted Archives ("AEA1" header). `shortcuts sign` can exit 0 without
  # producing one, so check rather than trust the exit code.
  if [ -s "$out" ] && [ "$(head -c 4 "$out")" = "AEA1" ]; then
    echo "signed  $(basename "$f")"
  else
    echo "WARNING $(basename "$f"): output is not a signed archive (header: $(head -c 4 "$out" 2>/dev/null | xxd -p))"
    status=1
  fi
done
[ $status -eq 0 ] && echo "Done. Open shortcuts/signed/ in Finder and AirDrop the files to your iPhone or iPad."
exit $status
