# adars

Ada's best ideas, as a Rust library: **ranged, modular, decimal and distinct
types, arrays indexed by any discrete type, subtype predicates,
representation clauses, contracts you can prove with Kani, protected
objects and rendezvous.** No dependencies (`serde` support is an optional
feature), `#![forbid(unsafe_code)]`, and `no_std` except for tasking.

**[Website](https://xmonader.github.io/adars/)** ·
**[Guide](https://xmonader.github.io/adars/guide/)** ·
**[API reference](https://docs.rs/adars)**

```toml
[dependencies]
adars = "0.1"
```

| Ada                                   | adars                                  |
|---------------------------------------|----------------------------------------|
| `type Percent is range 0 .. 100;`     | `type Percent = RangedU8<0, 100>;`     |
| `type Meters is new Decimal ...;`     | `distinct! { type Meters is new ..; }` |
| `T'First`, `'Succ`, `'Pos`, `'Range`  | the `Discrete` trait                   |
| `array (Day) of Hours`                | `DArray<Day, Hours, 7>`                |
| `array (Row, Col) of Cell`            | `DArray<(Row, Col), Cell, N>`          |
| `with Dynamic_Predicate => ...`       | `subtype! { ... where \|v\| ... }`     |
| `protected` with `entry ... when ...` | `Protected<T>`                         |
| task entries, `accept`, `select`      | `Hub`, `Entry`, `Select`               |
| `delay until Next`                    | `Periodic`, `delay_until`              |
| `type Hour is mod 24;`                | `type Hour = ModU8<24>;`               |
| `type Money is delta 0.01 digits 12;` | `type Money = Decimal<12, 2>;`         |
| `for R use record ... at 0 range ..`  | `#[layout(u16)]` + `#[bits(lo..=hi)]`  |
| `for Color use (Red => 1, ...)`       | `#[derive(BitField)]`, `Red = 1`       |
| `X'Valid`                             | `from_bits` checks every field         |
| `with Pre`, `Post`, `X'Old`           | `#[pre(..)]`, `#[post(..)]`, `old(..)` |
| `with Type_Invariant`                 | `#[invariant(..)]` on an `impl` block  |

## Ranged integers

As in Ada, arithmetic happens in the base type and the range is checked when
a value goes back into the constrained type.

```rust
use adars::RangedU8;

type Percent = RangedU8<0, 100>;

let p = Percent::new(40).unwrap();
let q = Percent::lit::<70>();          // checked at compile time
let sum: u8 = p + q;                   // base-type arithmetic: 110
assert!(Percent::new(sum).is_err());   // the check happens here
assert_eq!(Percent::clamp(sum), Percent::LAST);
assert!(p.checked_add(200).is_err());  // computed in i128, never overflows

let wide: RangedU8<0, 255> = p.widen();          // infallible, compile-time checked
let narrow = wide.convert::<0, 50>().unwrap();   // checked at run time
assert_eq!(narrow, 40);
```

## Distinct types

A type alias (Ada's `subtype`) is interchangeable with its base. A distinct
type (Ada's `type T is new B`) has the same representation and operations,
but mixing it with the base or with another distinct type does not compile.

```rust
use adars::{distinct, Decimal};

distinct! {
    pub type Meters is new Decimal<9, 3>;
    pub type Feet is new Decimal<9, 3>;
}

let a = Meters(Decimal::lit("1.500"));   // conversion is explicit, as in Ada
let b = Meters(Decimal::lit("2.250"));
assert_eq!((a + b).to_string(), "3.750"); // Meters + Meters = Meters
// a + Feet(Decimal::lit("1"))          // compile error
```

For a distinct ranged type, arithmetic follows Ada: it is computed in the
base type, then the result is range-checked, panicking at the caller's line
like `Constraint_Error`:

```rust
use adars::{distinct, RangedI8};

distinct! { pub type Floor is new RangedI8<-2, 10>; }

let top = Floor(RangedI8::lit::<9>()) + Floor(RangedI8::lit::<1>());
assert_eq!(top.get(), 10);
assert!(std::panic::catch_unwind(|| top + Floor(RangedI8::lit::<1>())).is_err());
```

## Modular types

Ada's modular types take any modulus, not only powers of two. Arithmetic
stays inside the type and wraps around.

```rust
use adars::ModU8;

type Hour = ModU8<24>;
let late = Hour::lit::<22>();
assert_eq!(late + Hour::lit::<5>(), 3);
assert_eq!(-Hour::lit::<1>(), 23);
assert_eq!(!Hour::ZERO, 23);                    // Ada's `not`: M - 1 - x
assert!(Hour::new(24).is_err());                // conversion doesn't wrap...
assert_eq!(Hour::modulo(-1), 23);               // ...T'Mod does

type F7 = ModU8<7>;
assert_eq!(F7::lit::<3>() * F7::lit::<3>().inverse().unwrap(), 1);
```

## Decimal fixed point

Exact decimal arithmetic for money and measurements, stored as a scaled
`i64`. Multiplying or dividing two decimals produces a type you choose,
truncated (Ada's default) or rounded (`T'Round`) only when you ask.

```rust
use adars::Decimal;

type Money = Decimal<12, 2>;   // delta 0.01 digits 12
type Rate = Decimal<6, 4>;

const VAT: Rate = Rate::lit("0.2100");    // bad literals fail to compile
let price = Money::lit("19.99");
assert_eq!(Money::lit("0.10") + Money::lit("0.20"), Money::lit("0.30"));

let tax: Money = price.mul(VAT).unwrap();        // 4.1979 truncated
assert_eq!(tax.to_string(), "4.19");
let tax: Money = price.mul_round(VAT).unwrap();  // rounded
assert_eq!(tax.to_string(), "4.20");
assert!("1.234".parse::<Money>().is_err());      // never rounds silently
```

`WideDecimal<DIGITS, SCALE>` is the same type with up to 38 digits in an
`i128`, for amounts counted in tiny units (18 or 24 decimals); its products
and quotients are computed in 256 bits.

```rust
use adars::WideDecimal;

type Near = WideDecimal<36, 24>;                 // 24 decimals ("yocto")
let amount: Near = "1.5".parse().unwrap();
assert_eq!(amount.raw(), 1_500_000_000_000_000_000_000_000);
```

## Discrete types and enum-indexed arrays

```rust
use adars::{DArray, Discrete};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Day { Mon, Tue, Wed, Thu, Fri, Sat, Sun }

assert_eq!(Day::first(), Day::Mon);
assert_eq!(Day::Sun.succ(), None);
assert_eq!(Day::Mon.to(Day::Fri).count(), 5);

let mut hours: DArray<Day, u32, 7> = DArray::filled(0);
for d in Day::Mon.to(Day::Fri) {
    hours[d] = 8;                       // no bounds check can fail
}
assert_eq!(hours.slice(Day::Sat.to(Day::Sun)), &[0, 0]);
assert_eq!(hours.iter().map(|(_, h)| h).sum::<u32>(), 40);
```

A pair of discrete types is itself discrete, so a pair indexes a 2-D array:

```rust
use adars::{DArray, RangedU8};

type Row = RangedU8<1, 3>;
type Col = RangedU8<1, 3>;
let mut board: DArray<(Row, Col), char, 9> = DArray::filled('.');
board[(Row::lit::<2>(), Col::lit::<2>())] = 'X';
```

## Subtypes with predicates

```rust
use adars::subtype;

subtype! {
    #[derive(Debug, Clone)]
    pub subtype NonEmpty is String where |s| !s.is_empty();
}

assert!(NonEmpty::new(String::new()).is_err());
let name = NonEmpty::new("Ada".to_string()).unwrap();
assert_eq!(name.len(), 3);   // derefs to the base type
```

## Protected objects

The tasking types (`Protected`, `Hub`/`Entry`/`Select`, `Periodic`) are for
OS threads, like Ada tasks: their waits block the thread, so keep them out
of async tasks.

Entries wait on a barrier. The barrier is checked again after every change,
so callers never write `notify` or a wait loop.

```rust
use std::{collections::VecDeque, sync::Arc, thread};
use adars::Protected;

const CAP: usize = 4;
let buf = Arc::new(Protected::new(VecDeque::new()));

let producer = {
    let buf = buf.clone();
    thread::spawn(move || {
        for i in 0..100 {
            buf.entry(|q| q.len() < CAP, |q| q.push_back(i));   // entry Put when not full
        }
    })
};
let total: i32 = (0..100)
    .map(|_| buf.entry(|q| !q.is_empty(), |q| q.pop_front().unwrap()))  // entry Get when not empty
    .sum();
producer.join().unwrap();
assert_eq!(total, (0..100).sum());
```

## Task entries and rendezvous

A server thread owns a `Hub` and declares entries on it. A caller blocks
until the server accepts its call and replies. `Select` waits on several
entries at once, with guards and `else`/`delay` branches, and lends the
task's local state to every accept body.

```rust
use std::{collections::VecDeque, thread};
use adars::{CallError, Hub, Select};

let hub = Hub::new();
let put = hub.entry::<i32, ()>();
let get = hub.entry::<(), i32>();
let (p, g) = (put.clone(), get.clone());

let server = thread::spawn(move || {
    let _task = hub;                       // dropping it terminates the task
    let mut buf = VecDeque::new();
    for _ in 0..6 {
        Select::with(&mut buf)
            .when(|b| b.len() < 2, &put, |b, x| b.push_back(x))       // when not full
            .when(|b| !b.is_empty(), &get, |b, ()| b.pop_front().unwrap())
            .run();
    }
});
let producer = thread::spawn(move || (1..=3).for_each(|i| p.call(i).unwrap()));
let got: Vec<i32> = (0..3).map(|_| g.call(()).unwrap()).collect();
producer.join().unwrap();
server.join().unwrap();
assert_eq!(got, [1, 2, 3]);
assert_eq!(g.call(()), Err(CallError::Terminated(())));  // Tasking_Error
```

Timed (`call_timeout`) and conditional (`try_call`) calls hand the input
back if the call never happens. A panic in an accept body reaches the
caller too. `Periodic` gives drift-free loops: releases fall at
`start + k × period` however long each iteration takes.

## Representation clauses

Declare the bit layout next to an ordinary struct. Decoding checks every
field, like Ada's `'Valid`: an enum code with no variant, or a value outside
a range, is an error instead of a silently wrong value. Overlapping or
too-narrow fields fail to compile.

```rust
use adars::{layout, BitField, RangedU8};

#[derive(Clone, Copy, Debug, PartialEq, BitField)]
enum Mode { Idle = 0, Run = 1, Sleep = 4 }

#[layout(u8)]
#[derive(Debug, PartialEq)]
struct Status {
    #[bits(0..=2)] mode: Mode,
    #[bits(3)]     ready: bool,
    #[bits(4..=7)] prio: RangedU8<1, 9>,
}

let s = Status { mode: Mode::Run, ready: true, prio: RangedU8::lit::<3>() };
assert_eq!(s.to_bits(), 0b0011_1001);
assert_eq!(Status::from_bits(0b0011_1001).unwrap(), s);
assert!(Status::from_bits(0b0011_1010).is_err());   // mode 2 is not a Mode
```

## Contracts

`#[pre]` is checked on entry. `#[post]` is checked on every exit, including
early `return` and `?`. In a postcondition, `result` is the return value and
`old(expr)` is `expr` cloned on entry. `#[invariant]` on an inherent `impl`
block is checked when every `pub` method borrowing `self` returns, and on
the result of every `pub` function returning `Self`, `Option<Self>` or
`Result<Self, E>`. As in Ada, private helpers may break it in between.
Methods whose result may borrow `self` mutably, and `const` or `async`
methods, are not checked; `#[skip_invariant]` opts out any other. A
`&mut self` method returning your own type that borrows `self` without
spelling a lifetime (`-> Guard`) fails to compile with E0501: mark it
`#[skip_invariant]`. Every `pub` item counts as public, `pub(crate)`
included.
On an `async fn`, `#[pre]` is checked when the future is first polled, not
at the call, and `#[post]` when the body finishes.

```rust
use adars::{invariant, post, pre};

pub struct Account { balance: u64, limit: u64 }

#[invariant(self.balance <= self.limit)]
impl Account {
    pub fn new(limit: u64) -> Self {
        Account { balance: 0, limit }
    }

    #[pre(self.balance + amount <= self.limit, "over the limit")]
    #[post(self.balance == old(self.balance) + amount)]
    pub fn deposit(&mut self, amount: u64) {
        self.balance += amount;
    }

    #[pre(amount <= self.balance)]
    #[post(result == old(self.balance) - amount)]
    pub fn withdraw(&mut self, amount: u64) -> u64 {
        self.balance -= amount;
        self.balance
    }
}

let mut a = Account::new(100);
a.deposit(60);
assert_eq!(a.withdraw(10), 50);
assert!(std::panic::catch_unwind(move || a.deposit(1000)).is_err());
```

A failed contract panics with the function name and the condition's text:

```text
precondition failed in `deposit`: self.balance + amount <= self.limit (over the limit)
```

Enable the `assertion-policy-ignore` feature (Ada's `pragma Assertion_Policy
(Ignore)`) to compile every contract to nothing. Cargo unifies features, so
any crate in the build that enables it turns contracts off for all.

### Loop invariants and variants

Ada's `pragma Loop_Invariant` and `pragma Loop_Variant`. Inside a loop body,
`loop_invariant!(cond)` (or `loop_invariant!(cond, "message")`) is checked
each time it is reached. `loop_variant!(decreases m)` or `(increases m)`
checks that the measure `m` moved strictly since the previous time it was
reached in that loop, so the loop makes progress and terminates. Because
that needs memory of the previous iteration, put `#[loops]` on the function:
it gives each loop a hidden local for the previous measure. A measure is any
`PartialOrd + Clone` value. Without the attribute `loop_variant!` is a
compile error. Loops may nest and use `break`, `continue` and labels; the
attribute also finds loops nested in blocks and in expressions such as
`let x = loop { .. }`. `for` and `while let` work too.

```rust
use adars::loops;

/// `loop_variant!` and `loop_invariant!` are rewritten by `#[loops]`,
/// so they need no import.
#[loops]
fn binary_search(v: &[i32], key: i32) -> Option<usize> {
    let (mut lo, mut hi) = (0, v.len());
    while lo < hi {
        adars::loop_invariant!(lo <= hi && hi <= v.len());
        adars::loop_variant!(decreases hi - lo);
        let mid = lo + (hi - lo) / 2;
        if v[mid] == key {
            return Some(mid);
        } else if v[mid] < key {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    None
}

assert_eq!(binary_search(&[1, 3, 5, 7], 5), Some(2));
assert_eq!(binary_search(&[1, 3, 5, 7], 4), None);
```

A failure panics like the other contracts:

```text
loop invariant failed in `binary_search`: lo <= hi && hi <= v.len()
loop variant failed in `binary_search`: hi - lo did not strictly decrease
```

`assertion-policy-ignore` compiles both to nothing. A `loop_variant!` is
checked where it stands, so put it first in the body, as above, for a
measure of the whole iteration. With `kani-loops` (see below) an invariant
that starts a `while` or `loop` body is also given to Kani as a loop
contract.

### Ghost state and `prove!`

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

### Proving contracts with Kani

With the `kani` feature, the same contracts are also emitted as
[Kani](https://github.com/model-checking/kani) function contracts, as SPARK
proves Ada's. `#[pre]` becomes `kani::requires`, `#[post]` (with `old` and
`result`) a `kani::ensures`, and an invariant is assumed on entry to a
method and proved on exit. A harness then proves a function for every
input instead of the inputs a test happens to pick:

```rust,ignore
#[kani::proof_for_contract(Account::deposit)]
fn deposit_meets_its_contract() {
    let mut a = Account { balance: kani::any(), limit: kani::any() };
    a.deposit(kani::any());
}
```

Forward the feature from your crate, then run Kani with it:

```toml
[features]
kani = ["adars/kani"]
```

```text
cargo kani --features kani -Z function-contracts
```

Notes:

- A method that changes `self` needs `#[cfg_attr(kani, kani::modifies(self))]`,
  placed *after* the adars contract attributes (Kani's macro fails with
  "Expected to find recursion_check closure" otherwise).
- All postconditions of a function are joined into one `ensures`, which
  Kani needs when any of them uses `old`.
- Kani postconditions are not emitted for `async` or `const` functions or for
  results that borrow mutably or are `impl Trait`.
- Kani hands the result over by reference. When a postcondition only reads
  through it (`result.x`, `result[i]`) the reference is used; otherwise the
  result is cloned, so its type must be `Clone` under Kani.
- With the `kani-loops` feature (which includes `kani`) the `loop_invariant!`
  statements that start the body of a `while` or `loop` in a `#[loops]`
  function also become `kani::loop_invariant` contracts, so Kani proves the
  loop for any number of iterations instead of an unrolled bound. Run with
  `cargo kani --features kani-loops -Z function-contracts -Z loop-contracts`
  and add `#![cfg_attr(kani, feature(stmt_expr_attributes, proc_macro_hygiene))]`
  to the crate. Kani checks the invariant at the loop head, so it must also
  hold when the loop ends. `for` and `while let` loops are not lifted (the
  pattern's variables are not in scope at the head). Kani 0.68's
  `loop_decreases` accepts increasing measures and rejects valid ones, so
  `loop_variant!` is never emitted to it. In a loop that got a loop contract
  Kani starts each iteration from arbitrary state, so the variant is not
  checked there; in every other loop Kani unrolls it and checks the variant
  like any assertion.
- Crates using the feature should declare `cfg(kani)` in
  `[lints.rust] unexpected_cfgs`, as this crate does.

### `#[never_panics]` and `#[total]`: no hand-written harness

After Rattle's attributes of the same names, and SPARK's proof of the
absence of run-time errors: `#[never_panics]` promises that a function
cannot panic, and `#[total]` that it cannot panic and also terminates.
Without the `kani` feature they cost nothing and change nothing (the
function is emitted as written, as is also the case under
`assertion-policy-ignore`), so they are a documented promise. With the
feature, Kani checks the promise: no overflow, division by zero,
out-of-bounds index, `unwrap` on `None` or failed `assert!`, for every
input that satisfies the preconditions.

```rust,ignore
#[adars::never_panics]
fn clamp_to(x: i32, lo: i32, hi: i32) -> i32 {
    if x < lo { lo } else if x > hi { hi } else { x }
}

#[adars::total(unwind = 9)]
#[adars::pre(n < 100)]
fn digit_sum(mut n: u8) -> u32 {
    let mut s = 0;
    while n > 0 { s += (n % 10) as u32; n /= 10; }
    s
}
```

```text
cargo kani --features kani -Z function-contracts --harness __adars_never_panics_clamp_to
```

Under `cfg(kani)` each attribute adds, next to the function, a helper with
the function's own parameter list that assumes the `#[pre]` conditions (and
invariant) and makes the call, and a `#[kani::proof]` harness that builds
every argument with `kani::any()` and calls the helper. Harness names are
predictable: `__adars_never_panics_<fn>` and `__adars_total_<fn>`; Kani
reports them with their module (and type, for methods) as a prefix, and
`--harness` matches by substring.

- The attributes work in either order with `#[pre]`, `#[post]` and
  `#[invariant]` (on the impl block). A violated `#[post]` is a panic, so it
  fails the proof too. Unlike `proof_for_contract`, no `kani::modifies` is
  needed.
- By-value arguments need `T: kani::Arbitrary`; `&T` and `&mut T` are built
  from a local `T`; `self`, `&self` and `&mut self` from
  `Self: kani::Arbitrary` (for example `#[derive(kani::Arbitrary)]`). The
  harness of a method is an associated function in the same `impl`.
- A function in an `impl` block that has no receiver needs
  `#[never_panics(assoc)]`, so the harness calls it as `Self::f`.
- A generic, `async` or `unsafe` function, an `impl Trait`, `dyn`, slice or
  `str` argument, or a destructuring parameter is a compile error under
  `cargo kani`: the harness cannot invent such a value or call such a
  function. Ordinary builds, `--features kani` included, are not affected.
  A method of a generic `impl` block is not detected (the attribute cannot
  see the block's parameters) and fails under Kani with
  "`Type<T>: kani::Arbitrary` is not satisfied". In all these cases write
  `#[never_panics(manual)]` to keep the promise and write the harness
  yourself.
- `#[total]` is `#[never_panics]` plus termination. Kani is a bounded model
  checker: with its unwinding assertions (on by default) a proof that
  completes shows that every loop and recursion finishes within the
  unwind bound. `#[total(unwind = N)]` becomes `#[kani::unwind(N)]`. This is
  termination within the bound explored, not a general termination proof;
  a loop that can run longer than `N` fails the proof with an "unwinding
  assertion", whether or not it would terminate eventually. Without
  `unwind`, Kani does not stop on an unbounded loop.
- `#[total]` includes `#[never_panics]`: with both on a function only the
  `total` harness is generated.

`src/proofs.rs` holds this crate's own harnesses: the arithmetic of ranged,
modular and decimal types, the discrete and layout encodings, and contract
proofs.

## Roadmap

- Creusot annotations, for deductive proofs of loops and recursion.
- Bounded strings and containers (`Ada.Containers.Bounded_*`).
