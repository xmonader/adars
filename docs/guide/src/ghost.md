# Ghost state and `prove!`

`prove!(cond)` is Ada's `pragma Assert`: a check in the middle of a body.
It panics like a contract (``assertion failed in `module`: cond (message)``),
compiles to nothing (the condition is type-checked, not run) under
`assertion-policy-ignore`, and under `cfg(kani)` becomes `kani::assert`, so
Kani proves it for every input.

`Ghost<T>` is state that exists only for contracts and proofs, as Ada's
`Ghost` aspect. It holds a `T` while contracts are on and is zero-sized
under `assertion-policy-ignore`. Writes (`new`, `from_fn`, `set`, `update`)
exist in both modes and do nothing when ignored; reads (`get`,
`into_inner`) exist only when contracts are on, which is Ada's rule that
ghost entities appear only in ghost code. Read ghosts in `#[pre]`,
`#[post]`, `#[invariant]`, `prove!` and `ghost! { .. }` (statements run only
when contracts are on, and discarded unchecked otherwise). Prefer
`Ghost::from_fn(|| ..)` to `Ghost::new(..)`: the closure is not called when
ignored. Real code that reads a ghost stops compiling under the ignore
policy; since Cargo unifies features, one dependency enabling it affects the
whole build, so keep reads inside contracts.

```rust
use adars::{Ghost, ghost, invariant, post, prove};

pub struct Counter { n: u32, history: Ghost<Vec<u32>> }

#[invariant(self.history.get().len() as u32 == self.n)]
impl Counter {
    pub fn new() -> Self {
        Counter { n: 0, history: Ghost::from_fn(Vec::new) }
    }

    #[post(self.history.get().len() == old(self.history.get().len()) + 1)]
    pub fn bump(&mut self) {
        self.n += 1;
        let n = self.n;
        self.history.update(|h| h.push(n));
        ghost! { prove!(self.history.get().last() == Some(&n)); }
    }
}

let mut c = Counter::new();
c.bump();
```

`Ghost<T>` implements `Clone`, `Copy`, `Debug`, `Default`, `PartialEq`, `Eq`, `Hash` (when
`T` does; all ghosts compare equal when ignored) and `kani::Arbitrary`.
`prove!` and `ghost!` are declarative macros, so they test `cfg(kani)` in
your crate (correct, it is a global cfg), while the ignore policy is chosen
inside adars.

