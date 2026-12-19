# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project
uses [Semantic Versioning](https://semver.org/).

## [0.1.3] - 2026-12-19

### Added

- Loop invariants and variants (Ada's `pragma Loop_Invariant` and
  `pragma Loop_Variant`): `loop_invariant!(cond)` checks a condition each
  time a loop body reaches it; `#[loops]` on a function enables
  `loop_variant!(decreases m)` / `(increases m)`, which checks that the
  measure moves strictly between iterations. Both compile to nothing under
  `assertion-policy-ignore`.
- `kani-loops` feature: leading `loop_invariant!`s of `while`/`loop` loops
  also become Kani loop contracts (`-Z loop-contracts`).
- `prove!` (Ada's `pragma Assert`): an in-body assertion checked like the
  contracts, compiled out by `assertion-policy-ignore` and proved by Kani.
- `Ghost<T>` and `ghost!`: state for contracts and proofs only, zero-sized
  under `assertion-policy-ignore`; reads exist only when contracts are on.
- `#[never_panics]` and `#[total]` (after Rattle): promise that a function
  cannot panic, or cannot panic and terminates. No cost and no change without
  the `kani` feature; with it, a `#[kani::proof]` harness
  (`__adars_never_panics_<fn>`, `__adars_total_<fn>`) is generated that
  builds every argument with `kani::any()`, assumes the `#[pre]` conditions
  and calls the function. `#[total(unwind = N)]` maps to `#[kani::unwind(N)]`
  (termination within the unwind bound). `assoc` and `manual` options. A
  function the harness cannot call (generic, `async`, `unsafe`, unsized
  arguments) is an error only under `cargo kani`.

### Changed

- CI runs `scripts/check.sh`, so it checks exactly what the local gate
  checks (it had skipped the serde tests).
- The website covers loop contracts, `prove!`, `Ghost` and
  `#[never_panics]` / `#[total]`.

## [0.1.2] - 2026-12-13

### Added

- `serde` feature (off by default): `Serialize` and `Deserialize` for the
  ranged, modular, decimal and distinct types and `DArray`. Values are
  checked while deserializing, so out-of-range data is an error, never
  clamped, wrapped or rounded. Decimals are exact strings in human-readable
  formats (and also read integers and JSON numbers), raw scaled integers in
  binary ones. Works without `std`. Subtypes use serde's
  `try_from`/`into`; see the new guide chapter.
- `adars::serde_number` (and `serde_number::option`): put
  `#[serde(with = "adars::serde_number")]` on a decimal field to write it as
  a JSON number. Exact or an error: a value no `f64` carries exactly is
  refused, never approximated.
- `WideDecimal<DIGITS, SCALE>`: `Decimal` with up to 38 digits in an
  `i128`, for amounts in tiny units (18 or 24 decimals). Products and
  quotients are computed in 256 bits. Converts from `Decimal` with `From`
  and back with `TryFrom`.
- `#[post]` works on `async fn`: the postconditions are checked when the
  body finishes, awaits included; `return` and `?` keep working. It used to
  be a compile error.

### Fixed

- The website's decimal example caption showed `parse::()`: `<Money>` was
  not escaped.

### Documentation

- The website has a serde section and shows `WideDecimal`.
- The guide and README say plainly that the tasking types block the thread
  and belong on OS threads, not inside async tasks.

## [0.1.1] - 2026-12-10

### Added

- Ranged types: `checked_div`, `checked_rem`, `checked_neg`, and `Sum`
  into the base type.
- Modular types: `Sum`, `Product`, and `PartialOrd` with the storage type.
- `RangedIsize` and `RangedUsize` implement `BitField`.
- `#[derive(BitField)]` accepts negative discriminants, stored in two's
  complement in as few bits as the codes need (they used to become 64-bit
  codes).

### Changed

- Parsing integer text outside a ranged or modular type's range now gives
  `ParseRangedError::Range` with the value, even when the value does not
  fit the base type (`"300"` for a `RangedU8`); it used to be `Int`.
- `Decimal::parse` accepts zeros past `SCALE` (`"1.500"` is `1.50`); only a
  nonzero digit there is `TooPrecise`.
- `#[post]` on a function with a parameter named `result` is a compile
  error; the postcondition could not tell the parameter from the return
  value.

### Fixed

- Contract panic messages print conditions as written: `!(a && self.b)`,
  `s.parse::<i64>()`, `xs[0..1]`, closures.
- With `assertion-policy-ignore`, a parameter used only in a contract no
  longer warns as unused.
- Multiplying two distinct decimals points at `Decimal::mul` where the
  compiler reports a missing `ClosedMul`.
- Docs: Kani needs the feature forwarded from your crate
  (`kani = ["adars/kani"]`, then `cargo kani --features kani`).

## [0.1.0] - 2026-12-10

First release.

### Added

- Ranged integers `RangedI8` .. `RangedUsize`: arithmetic in the base type,
  checked on conversion, compile-time literals, closed arithmetic traits.
- Modular types `ModU8` .. `ModU64` with any modulus.
- Decimal fixed point `Decimal<DIGITS, SCALE>` with exact parsing and
  explicit rounding.
- Distinct types (`distinct!`, `Distinct<B, Tag>`): Ada's `type T is new B`.
- `Discrete` trait and derive, `DArray` indexed by any discrete type,
  `subtype!` predicates.
- Representation clauses: `#[layout(uN)]`, `BitField`, `'Valid` checks.
- Contracts: `#[pre]`, `#[post]` with `old` and `result`, `#[invariant]`,
  `#[skip_invariant]`; the `assertion-policy-ignore` feature; the `kani`
  feature emitting Kani function contracts.
- Tasking (`std`): `Protected` objects with barriers; rendezvous with
  `Hub`, `Entry`, `Select` (guards, else, delay); `Periodic` and
  `delay_until`.
- Kani proof harnesses for the arithmetic, encodings and contracts.

### Quality

- `scripts/check.sh` gate: rustfmt, clippy (`-D warnings`, with
  `must_use` and `# Errors` / `# Panics` doc lints), tests with contracts on
  and compiled out, `no_std` builds, docs, MSRV 1.86; `--miri` and `--kani`.
- Randomized property and stress tests (seed with `ADARS_PROP_SEED`), a
  regression test for every bug found in two independent reviews, and
  compile-time checks of the public types' auto traits.
