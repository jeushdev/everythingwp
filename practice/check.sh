#!/usr/bin/env bash
# Every comparison with something outside our own code, in one go. Run practice.sh setup first.
#
#   practice/check.sh 8082
#
# 1. matrix.py    each planted fault is found, and nothing else
# 2. browser.mjs  the page checks agree with real Chrome, on awkward pages and on WordPress
# 3. truth.py     the inside checks agree with what WordPress really runs with
# 4. login.py     a WordPress login reads the right facts and leaves no password behind
set -euo pipefail
PORT="${1:?port}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

python3 "$HERE/matrix.py" "$PORT"
node "$HERE/browser.mjs"
for fault in "" big_images phone_images lazy_main_image head_scripts no_compression no_browser_cache; do
  [ -z "$fault" ] || "$HERE/practice.sh" on "$fault" "$PORT" 2>/dev/null
  echo "WordPress ${fault:-healthy}:"
  node "$HERE/browser.mjs" "http://127.0.0.1:$PORT/"
  [ -z "$fault" ] || "$HERE/practice.sh" off "$fault" "$PORT" 2>/dev/null
done
python3 "$HERE/truth.py" "$PORT"
if command -v gnome-keyring-daemon >/dev/null; then
  # A password store of its own, so that saving a password is tried too.
  XDG_DATA_HOME="$(mktemp -d)" dbus-run-session -- sh -c \
    'echo practice | gnome-keyring-daemon --unlock >/dev/null; python3 "$1" "$2" --save' sh "$HERE/login.py" "$PORT"
else
  python3 "$HERE/login.py" "$PORT"
fi
