# Introduction

Rust stops memory errors. It does not stop a month of 13, metres added to
feet, a balance above its limit, money that drifts by a cent, or a hardware
register decoded into a mode that does not exist. Those bugs compile, run,
and surface far from where they began.

Ada is the language of avionics, railway signalling and space software, and
it was designed around exactly these bugs. Its answer is to let you write
down what a value *means*: its range, its unit, its precision, its layout in
memory, what a function promises. Then the compiler, a run-time check or a
proof holds the code to it.

`adars` brings those ideas to Rust as an ordinary library:

| You write | You get |
|-----------|---------|
| `type Month = RangedU8<1, 12>;` | `Month::lit::<13>()` is a compile error; `Month::new(13)` is an `Err` |
| `distinct! { pub type Meters is new Decimal<9, 3>; }` | `meters + feet` is a compile error |
| `type Money = Decimal<12, 2>;` | exact cents, no float drift, rounding only when you ask |
| `type Hour = ModU8<24>;` | `23 + 2 == 1`, like a clock |
| `DArray<Day, Hours, 7>` | an array you index with an enum, no casts |
| `#[pre(..)]`, `#[post(..)]`, `#[invariant(..)]` | a panic naming the broken promise, or a Kani proof that it always holds |
| `#[layout(u16)]` | packed bit fields, with every decoded field checked |
| `Protected<T>`, `Hub`, `Select` | waiting on a condition without hand-written condvar loops |

## How sure can you be?

Each feature sits on one of three rungs:

1. **Types, checked while compiling.** Ranges on literals, units, array
   index types, field widths. The bug cannot be written.
2. **Contracts, checked while running.** Preconditions, postconditions with
   `old(..)` and `result`, type invariants. A broken promise panics at once
   with the function's name and the condition's text, instead of corrupting
   state silently. Contracts can be compiled out for release builds.
3. **Proofs, for every input.** With the `kani` feature the same contracts
   become [Kani](https://github.com/model-checking/kani) function contracts,
   and a model checker proves they hold for all inputs, not just the ones a
   test happened to try.

## The crate

- Zero dependencies, including the proc-macro crate.
- `#![forbid(unsafe_code)]`.
- `no_std` for everything except tasking (`Protected`, `Hub`, `Select`,
  `Periodic`).
- Rust 1.86 or later. MIT OR Apache-2.0.
