#!/usr/bin/env bash
# Builds the browser version into web/pkg. To play it:
#   web/build.sh && python3 -m http.server --directory web 8000
# then open http://localhost:8000
set -euo pipefail
cd "$(dirname "$0")/.."

# The tool and the library must be the exact same version.
library=$(cargo tree --target wasm32-unknown-unknown --prefix none | awk '$1 == "wasm-bindgen" { print substr($2, 2); exit }')
tool=$(wasm-bindgen --version 2>/dev/null | awk '{ print $2 }' || true)
if [[ "$library" != "$tool" ]]; then
  echo "wasm-bindgen is ${tool:-not installed}, but this project needs $library. Install it with:" >&2
  echo "  cargo install wasm-bindgen-cli --version $library" >&2
  exit 1
fi

cargo build --profile web --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --remove-name-section --out-name orbital_frag --out-dir web/pkg \
  target/wasm32-unknown-unknown/web/orbital-frag.wasm
echo "Built web/pkg: $(du -h web/pkg/*.wasm | cut -f1), $(gzip -c web/pkg/*.wasm | wc -c | numfmt --to=iec) to download with compression"
