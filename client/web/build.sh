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

cargo build --profile web --target wasm32-unknown-unknown -p orbifrag
wasm-bindgen --target web --no-typescript --remove-name-section --out-name orbifrag --out-dir client/web/pkg \
  target/wasm32-unknown-unknown/web/orbifrag.wasm
echo "Built client/web/pkg: $(du -h client/web/pkg/*.wasm | cut -f1), $(gzip -c client/web/pkg/*.wasm | wc -c | numfmt --to=iec) to download with compression"
