# Getting started

Add the crate from crates.io:

```toml
[dependencies]
adars = "0.1"
```

A first program:

```rust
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
| `kani` | no | Also emits contracts as Kani function contracts. See [Proving contracts with Kani](kani.md). |
| `serde` | no | `Serialize` and `Deserialize`, with every value checked on the way in. Adds `serde` as the one dependency. See [Serde](serde.md). |

For a `no_std` build:

```toml
adars = { version = "0.1", default-features = false, features = ["derive"] }
```

## A tour in one program

`examples/elevator.rs` in the repository uses nearly every feature
together: ranged floors, a modular trip counter, decimal energy, an
invariant and contracts on the car, a packed status register and a
protected request queue.

```sh
cargo run --example elevator
```
