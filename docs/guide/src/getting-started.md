# Getting started

Add the crate from GitHub:

```toml
[dependencies]
adars = { git = "https://github.com/xmonader/adars" }
```

A first program:

```rust,noplayground
use adars::RangedU8;

type Month = RangedU8<1, 12>;

fn main() {
    let june = Month::lit::<6>();          // checked while compiling
    println!("{june}");
    println!("{:?}", Month::new(13));      // Err(RangeError { value: 13, min: 1, max: 12 })
}
```

## Features

| Feature | Default | What it does |
|---------|---------|--------------|
| `std` | yes | Tasking: `Protected`, `Hub`, `Entry`, `Select`, `Periodic`. Everything else is `no_std`. |
| `derive` | yes | `#[derive(Discrete)]`, `#[derive(BitField)]`, `#[layout]`, `distinct!`, and the contract attributes. |
| `assertion-policy-ignore` | no | Compiles every contract to nothing, like Ada's `pragma Assertion_Policy (Ignore)`. Cargo unifies features: one crate enabling it turns contracts off for the whole build. |
| `kani` | no | Also emits contracts as Kani function contracts. See [Contracts and proofs](features/contracts.md#proving-contracts-with-kani). |

For a `no_std` build:

```toml
adars = { git = "https://github.com/xmonader/adars", default-features = false, features = ["derive"] }
```

## A tour in one program

`examples/elevator.rs` in the repository uses nearly every feature
together: ranged floors, a modular trip counter, decimal energy, an
invariant and contracts on the car, a packed status register and a
protected request queue.

```sh
cargo run --example elevator
```
