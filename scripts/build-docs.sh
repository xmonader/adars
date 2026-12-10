#!/usr/bin/env bash
# Build the documentation website into target/site:
#   /        the landing page (site/index.html)
#   /guide/  the user guide (mdBook): hand-written chapters in docs/guide/src
#            plus one chapter per feature section of README.md, cut out here
#            so the guide shows the same doctested examples as the README
#   /api/    the API reference (rustdoc)
#
# Needs mdbook on PATH. Run from anywhere.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR_DOCS:-$PWD/target}"
OUT="$PWD/target/site"
GEN="docs/guide/src/features"

# README "## Heading" -> guide chapter file.
python3 - "$GEN" <<'PY'
import os, re, sys
gen = sys.argv[1]
os.makedirs(gen, exist_ok=True)
chapters = {
    "Ranged integers": "ranged.md",
    "Distinct types": "distinct.md",
    "Modular types": "modular.md",
    "Decimal fixed point": "decimal.md",
    "Discrete types and enum-indexed arrays": "discrete.md",
    "Subtypes with predicates": "subtypes.md",
    "Representation clauses": "layout.md",
    "Contracts": "contracts.md",
    "Protected objects": "protected.md",
    "Task entries and rendezvous": "rendezvous.md",
}
text = open("README.md").read()
parts = re.split(r"^## (.+)$", text, flags=re.M)
found = set()
for title, body in zip(parts[1::2], parts[2::2]):
    title = title.strip()
    if title not in chapters:
        continue
    found.add(title)
    # mdBook would try to run these with the playground; they need the
    # crate, so mark them non-runnable. `ignore` blocks stay as they are.
    body = re.sub(r"^```rust\s*$", "```rust,noplayground", body, flags=re.M)
    note = "<!-- Generated from README.md by scripts/build-docs.sh: edit the README. -->\n"
    with open(os.path.join(gen, chapters[title]), "w") as f:
        f.write(note + f"# {title}\n" + body.rstrip() + "\n")
missing = set(chapters) - found
if missing:
    sys.exit(f"README.md lost sections the guide needs: {sorted(missing)}")
PY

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
