#!/usr/bin/env bash
# The full quality gate for adars. CI should run exactly this.
#
#   scripts/check.sh          fmt, clippy, tests (all feature sets), docs, MSRV
#   scripts/check.sh --miri   also run the concurrency and core tests under Miri
#   scripts/check.sh --kani   also run the Kani proof harnesses
set -euo pipefail
cd "$(dirname "$0")/.."

# Never inherit a shared target directory from the environment.
export CARGO_TARGET_DIR="$PWD/target"
MSRV=1.86

step() { printf '\n==> %s\n' "$*"; }

step "rustfmt"
cargo fmt --all --check

step "clippy (deny warnings)"
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --features assertion-policy-ignore -- -D warnings
cargo clippy --workspace --all-targets --features serde -- -D warnings
# `kani-loops` turns on `kani`: the expansions Kani sees must compile in a
# normal build too.
cargo clippy --workspace --all-targets --features kani-loops -- -D warnings

step "tests: default features"
cargo test --workspace

step "tests: contracts compiled out"
cargo test --features assertion-policy-ignore --test contracts_ignored --test ghost_ignored
cargo test --features assertion-policy-ignore --test totality

step "tests: Kani expansions in an ordinary build"
cargo test --features kani-loops --test totality --test loops --test contracts

step "tests: serde (with its guide chapter)"
cargo test --features serde --test serde
cargo test --features serde --doc

step "build: no_std, with and without macros and serde"
cargo build --no-default-features
cargo build --no-default-features --features derive
cargo build --no-default-features --features serde

step "docs (deny warnings)"
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --features serde

if rustup toolchain list | grep -q "^$MSRV"; then
    step "tests on MSRV $MSRV"
    CARGO_TARGET_DIR="$PWD/target/msrv" cargo "+$MSRV" test --workspace
else
    echo "warning: toolchain $MSRV not installed, MSRV not checked" >&2
fi

for arg in "$@"; do
    case "$arg" in
        --miri)
            step "Miri"
            CARGO_TARGET_DIR="$PWD/target/miri" cargo +nightly miri test \
                --test tasking --test stress --test subtype_protected --test regressions --test decimal --test modular \
                --test ranged --test discrete --test layout --test distinct
            ;;
        --kani)
            step "Kani"
            CARGO_TARGET_DIR="$PWD/target/kani" cargo kani --features kani -Z function-contracts
            CARGO_TARGET_DIR="$PWD/target/kani" cargo kani --features kani-loops \
                -Z function-contracts -Z loop-contracts --harness proofs::loop_invariant
            ;;
        *) echo "unknown option $arg" >&2; exit 2 ;;
    esac
done

step "all checks passed"
