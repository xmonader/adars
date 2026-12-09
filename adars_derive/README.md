# adars_derive

Procedural macros for [`adars`](https://crates.io/crates/adars). Use them
through `adars` (feature `derive`, on by default), not directly:

- `#[pre]`, `#[post]`, `#[invariant]`, `#[skip_invariant]`: Ada's `Pre`,
  `Post` and `Type_Invariant` aspects, optionally emitted as Kani function
  contracts (feature `kani`).
- `#[derive(Discrete)]` and `#[derive(BitField)]` for fieldless enums.
- `#[layout(uN)]`: representation clauses for bit-packed records.
- `distinct!`: Ada's `type T is new B`.

The crate has no dependencies: it parses with `proc_macro` alone.

Licensed under either of MIT or Apache-2.0, at your option.
