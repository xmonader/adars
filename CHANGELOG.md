# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project
uses [Semantic Versioning](https://semver.org/).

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
