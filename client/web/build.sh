#!/usr/bin/env bash
# Builds the browser version into client/web/pkg. To play it:
#   client/web/build.sh && python3 -m http.server --directory client/web 8000
# then open http://localhost:8000
set -euo pipefail
cd "$(dirname "$0")/../.."

# The tool and the library must be the exact same version.
library=$(cargo tree -p orbifrag --target wasm32-unknown-unknown --prefix none | awk '$1 == "wasm-bindgen" { print substr($2, 2); exit }')
tool=$(wasm-bindgen --version 2>/dev/null | awk '{ print $2 }' || true)
if [[ "$library" != "$tool" ]]; then
  echo "wasm-bindgen is ${tool:-not installed}, but this project needs $library. Install it with:" >&2
  echo "  cargo install wasm-bindgen-cli --version $library" >&2
  exit 1
fi

# Bevy has code that runs once at the start (constructors). The linker thinks that browsers only
# ever make one call into a program, so it would run all of that again for each of the thousands
# of calls per second. Exporting the function for it turns that off, which nearly doubles the
# frame rate on slow computers.
cargo rustc --profile web --target wasm32-unknown-unknown -p orbifrag -- -C link-arg=--export=__wasm_call_ctors
# No wasm-opt: measured on 20 December 2026 with Binaryen 134, -Oz makes the file a quarter smaller
# (55 to 42 MB) but the brotli download 6% bigger (7.9 to 8.4 MB), and -Os the same. It removes
# the repetition that brotli would have found.
wasm-bindgen --target web --no-typescript --remove-name-section --out-name orbifrag --out-dir client/web/pkg \
  target/wasm32-unknown-unknown/web/orbifrag.wasm
# For the loading bar: the server sends the file compressed, and says only how long that is.
stat -c %s client/web/pkg/orbifrag_bg.wasm > client/web/pkg/size.txt
echo "Built client/web/pkg: $(du -h client/web/pkg/*.wasm | cut -f1), $(gzip -c client/web/pkg/*.wasm | wc -c | numfmt --to=iec) to download with compression"
