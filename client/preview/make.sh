#!/bin/sh
# Draws web/preview.png, the picture for link previews, from preview.html and the logo.
# Needs Google Chrome and ImageMagick. Run it again when the logo changes.
set -e
cd "$(dirname "$0")/.."
port=8791
python3 -m http.server $port --bind 127.0.0.1 >/dev/null 2>&1 &
server=$!
trap 'kill $server' EXIT
sleep 1
out=$(mktemp -d)
google-chrome --headless=new --disable-gpu --hide-scrollbars --window-size=1200,630 \
  --screenshot="$out/preview.png" "http://127.0.0.1:$port/preview/preview.html" 2>/dev/null
convert "$out/preview.png" -strip -define png:compression-level=9 web/preview.png
rm -r "$out"
ls -l web/preview.png
