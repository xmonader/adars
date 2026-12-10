#!/usr/bin/env bash
# Build the documentation website into target/site:
#   /        the landing page (site/index.html)
#   /guide/  the user guide (mdBook) from docs/guide/src; its Rust examples
#            run as doctests (see the `guide` module in src/lib.rs)
#   /api/    the API reference (rustdoc)
#
# Needs mdbook on PATH. Run from anywhere.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR_DOCS:-$PWD/target}"
OUT="$PWD/target/site"
rm -rf "$OUT"
mkdir -p "$OUT"
cp site/index.html "$OUT/index.html"
mdbook build docs/guide --dest-dir "$OUT/guide"
cargo doc --no-deps -p adars -p adars_derive
cp -r "$CARGO_TARGET_DIR/doc" "$OUT/api"
cat > "$OUT/api/index.html" <<'HTML'
<!DOCTYPE html><meta charset="utf-8"><title>adars API</title>
<meta http-equiv="refresh" content="0; url=adars/index.html">
<a href="adars/index.html">adars API reference</a>
HTML
touch "$OUT/.nojekyll"
echo "site built in $OUT"
