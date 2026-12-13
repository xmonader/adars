# Alternatives and related crates

Almost every idea in adars exists somewhere in the Rust ecosystem as a
focused crate, often older and more widely used. What adars adds is the
combination: one consistent model, taken from Ada, in which ranges, units,
precision, layout and contracts work together (a ranged type is `Discrete`,
indexes a `DArray`, packs into a `#[layout]` record, and can be made
distinct), with zero dependencies and a path from run-time checks to
proofs.

This chapter is an honest map. If you need only one of these features, a
specialised crate may serve you better, and the notes below say when.
Download figures are from crates.io in December 2026, rounded.

## Range-constrained integers

| Crate | Approach | Compared with adars |
|-------|----------|---------------------|
| [`deranged`](https://crates.io/crates/deranged) | `RangedU8<MIN, MAX>` and friends with const generics. About 850 million downloads, because the `time` crate uses it. | The closest equivalent and far more battle-tested. Arithmetic stays in the ranged type with checked or saturating operations. adars instead computes in the base type and checks when a value goes back into a range, as Ada does, and its ranged types are also `Discrete` and `BitField`. |
| [`bounded-integer`](https://crates.io/crates/bounded-integer) | Ranged integers, also as generated enums so invalid values are unrepresentable. | Strong niche optimisation (`Option<T>` is free). No discrete-array or layout integration. |
| [`ranged_integers`](https://crates.io/crates/ranged_integers) | Bounds computed through arithmetic at compile time. | Bounds of a sum are derived from the operands' bounds; adars keeps bounds fixed per type and checks at conversion. |
| [`nutype`](https://crates.io/crates/nutype) | Newtypes with validation and sanitisation rules (`greater = 0`, `less = 100`, regex). | More general validation, run-time only. adars ranges are type parameters, so literals are checked while compiling. |

## Distinct types and units

| Crate | Approach | Compared with adars |
|-------|----------|---------------------|
| Hand-written newtypes | `struct Meters(f64);` plus the trait impls you need. | The standard answer. `distinct!` writes the newtype, the conversions and the arithmetic in one line, and keeps operators closed over the type. |
| [`derive_more`](https://crates.io/crates/derive_more) | Derives `Add`, `From`, `Display` and more for newtypes. | Good for hand-written newtypes; you still choose and derive each trait. |
| [`uom`](https://crates.io/crates/uom), [`dimensioned`](https://crates.io/crates/dimensioned) | Dimensional analysis: metres divided by seconds is a velocity. | Much richer for physics. adars distinct types are Ada-style: same representation, no mixing, no unit algebra. Use `uom` when you need derived units. |

## Modular and decimal arithmetic

| Crate | Approach | Compared with adars |
|-------|----------|---------------------|
| `std::num::Wrapping` | Wrapping arithmetic modulo 2^bits. | Power-of-two moduli only. `ModU8<24>` wraps at any modulus and has `pow` and `inverse`. |
| [`num-modular`](https://crates.io/crates/num-modular) | Fast modular arithmetic on integers, including Montgomery forms. | Built for number theory and speed; adars makes the modulus part of the type. |
| [`rust_decimal`](https://crates.io/crates/rust_decimal) | 96-bit decimal with a run-time scale, for finance. | The usual choice for money with a wide range and many operations. adars `Decimal<DIGITS, SCALE>` fixes digits and scale in the type (Ada's `delta ... digits`), stores an `i64` (`WideDecimal`: an `i128`, up to 38 digits), never rounds silently, and makes the product's type explicit. |
| [`fixed`](https://crates.io/crates/fixed) | Binary fixed point (`I16F16`). | Binary fractions, ideal for DSP and embedded maths; cannot represent 0.1 exactly, so not for money. |
| [`bigdecimal`](https://crates.io/crates/bigdecimal) | Arbitrary precision, heap-allocated. | Unbounded size; adars decimals are fixed size and `no_std`. |

## Enums as indices, and validated values

| Crate | Approach | Compared with adars |
|-------|----------|---------------------|
| [`enum-map`](https://crates.io/crates/enum-map) | `EnumMap<K, V>` backed by an array. | Very close to `DArray<I, T, N>`. adars also indexes by tuples, `bool`, small integers, ranged and modular types, and checks `N` against the index type at compile time. |
| [`strum`](https://crates.io/crates/strum), [`enum-iterator`](https://crates.io/crates/enum-iterator) | Derive iteration, counts and string conversion for enums. | `Discrete` gives iteration, `succ`/`pred`, first/last and positions, Ada's attributes, for enums and every other discrete type. `strum` has far more string handling. |
| [`validator`](https://crates.io/crates/validator), [`nutype`](https://crates.io/crates/nutype) | Validation rules on structs or newtypes. | `subtype!` is a newtype whose constructor runs a predicate, Ada's `Dynamic_Predicate`. `validator` validates whole structs and has ready-made rules (email, URL). |

## Bit-level layout

| Crate | Approach | Compared with adars |
|-------|----------|---------------------|
| [`bitflags`](https://crates.io/crates/bitflags) | Sets of single-bit flags. | Different job: flags, not multi-bit fields. |
| [`modular-bitfield`](https://crates.io/crates/modular-bitfield), [`bitfield-struct`](https://crates.io/crates/bitfield-struct) | Packed bitfield structs with generated accessors. | Mature and widely used. adars `#[layout]` keeps an ordinary struct of typed fields (ranged, modular, enums) and checks every field on decode, Ada's `'Valid`, returning an error naming the bad field. |
| [`packed_struct`](https://crates.io/crates/packed_struct), [`deku`](https://crates.io/crates/deku) | Byte- and bit-level (de)serialisation of whole messages. | Better for multi-byte protocol messages and variable layouts. `#[layout]` targets one register-sized word. |

## Contracts and verification

| Tool | Approach | Compared with adars |
|------|----------|---------------------|
| `assert!`, `debug_assert!` | Checks you place by hand. | No `old` values, no checks on every exit path, no invariants applied to every public method. |
| [`contracts`](https://crates.io/crates/contracts) | `#[requires]`, `#[ensures]`, `#[invariant]` attributes, with an option to emit MIRAI annotations. | The closest equivalent. adars contracts follow Ada's rules (invariants checked on exit from public methods and on constructors' results, private helpers exempt), compile out by feature, and emit Kani contracts for proof. |
| [Kani](https://github.com/model-checking/kani) | Bit-precise model checker for Rust. | adars uses it: the `kani` feature turns its contracts into Kani function contracts. See [Proving contracts with Kani](kani.md). |
| [Prusti](https://github.com/viperproject/prusti-dev), [Creusot](https://github.com/creusot-rs/creusot), [Verus](https://github.com/verus-lang/verus), [Flux](https://github.com/flux-rs/flux) | Deductive verifiers and refinement types with their own specification languages. | Can prove properties of unbounded loops and recursion that bounded model checking cannot. They need their own toolchains and annotations; adars contracts are plain Rust that also runs without any verifier. Creusot output is on the adars roadmap. |

## Concurrency

| Crate | Approach | Compared with adars |
|-------|----------|---------------------|
| `std::sync` (`Mutex`, `Condvar`, `RwLock`, `Barrier`) | Primitives. | `Protected<T>` packages the mutex, the condition variable and the wait loop: an entry is a barrier plus a body, re-checked for you. |
| [`parking_lot`](https://crates.io/crates/parking_lot) | Faster, smaller locks. | A better primitive, still a primitive. |
| [`crossbeam-channel`](https://crates.io/crates/crossbeam-channel), `std::sync::mpsc` | Message passing, with `select!` in crossbeam. | Channels decouple sender and receiver. A rendezvous couples them: the caller waits until the server has run the body and returns the reply, with typed request and reply per entry, guards, and conditional or timed calls. |
| tokio and other async runtimes | `select!`, intervals, async locks. | For async code. adars tasking is for threads, needs no runtime, and has no dependencies. |

## Choosing

Pick adars when you want several of these guarantees in one codebase and
want them to compose, when you value zero dependencies and `no_std`, or
when you want contracts that can later be proved. Pick a specialised crate
when one feature dominates your problem: `rust_decimal` for general money
maths over wide ranges, `uom` for physical units, `bitfield-struct` or
`deku` for large protocol layouts, `deranged` when you need the most
widely deployed ranged integers. They also combine: nothing stops an
adars `Decimal` from sitting next to a `uom` quantity.
