# Proving contracts with Kani

A run-time contract tells you that the calls you made kept their promises.
A proof tells you that *no* call can break them. This chapter takes you
from nothing to a working proof of the contracts from the
[previous chapter](contracts.md), using a tool called Kani. You do not
need to know anything about formal verification first.

Every command and every output in this chapter was produced by running it
with Kani 0.68 on the code shown.

## What a model checker does

Testing runs your function on some inputs and looks at the answers.
Whatever you did not try, you do not know about.

A **model checker** works differently. It reads the program, treats the
inputs as *unknown* values, and asks a solver a yes-or-no question: is
there any input, among all that are allowed, for which an assertion fails?
If the solver says no, the property holds for every input, and that is a
proof. If it says yes, it hands back a concrete input that breaks it, a
**counterexample**.

[Kani](https://github.com/model-checking/kani) is a model checker for Rust
built on a solver named CBMC. For an `i8` there are 256 possible values
and for two `u32` arguments about 18 quintillion pairs, which no test
could cover, but the solver reasons about all of them at once without
listing them.

Two properties of this approach shape the rest of the chapter:

- **It is bounded.** Kani unrolls loops a fixed number of times. A proof
  is complete only if the loop cannot run longer than the bound you give.
  Functions with no loops, or small loops, are the best fit.
- **It proves what you state, and nothing else.** A proof of "the result
  is between `a` and `b`" says nothing about speed, or about the code
  you did not write a harness for.

## What you need

Install Kani once:

```sh
cargo install --locked kani-verifier
cargo kani setup
```

`cargo kani setup` downloads the rest of what Kani needs.
Check that it worked:

```sh
cargo kani --version
```

```text
Kani Rust Verifier 0.68.0 (cargo plugin)
```

Contract proofs use Kani features that are still marked unstable, so you
pass `-Z function-contracts` on every run. Some features need more flags,
and they are named where they appear.

## Setting up your crate

Add `adars`, and a feature of your own that turns on its `kani` feature:

```toml
[dependencies]
adars = "0.1"

[features]
kani = ["adars/kani"]

[lints.rust]
unexpected_cfgs = { level = "warn", check-cfg = ["cfg(kani)"] }
```

Three things are going on here:

- The `adars/kani` feature makes `#[pre]`, `#[post]` and `#[invariant]`
  emit Kani function contracts *in addition to* the run-time checks. It is
  off by default, so ordinary builds are exactly what the previous chapter
  described. It needs the `derive` feature, which is on by default.
- Kani sets the `cfg(kani)` flag while it runs. Your code and the
  generated code refer to it, and the `unexpected_cfgs` lint tells the
  compiler that the name is expected, so there is no warning.
- Put proofs under `#[cfg(kani)]`, so that normal builds never see them.

Forward the feature rather than passing `--features adars/kani` to
`cargo kani`: with Kani 0.68 in a single-package crate that spelling does
not turn the feature on, and the harnesses fail with
`Failed to check contract: ... has no contract`.

## A first proof, and a bug the tests miss

Here is a function that returns the middle of two numbers, with a
contract. This is the textbook way to get it wrong:

```rust
use adars::{post, pre};

#[pre(a <= b)]
#[post(a <= result && result <= b)]
pub fn midpoint(a: u32, b: u32) -> u32 {
    (a + b) / 2
}

assert_eq!(midpoint(2, 10), 6);
assert_eq!(midpoint(0, 0), 0);
assert_eq!(midpoint(7, 7), 7);
```

It passes these tests. It passes any test you are likely to write. Now
write a **proof harness**: a function that says which function to prove,
and gives it unknown inputs.

```rust,ignore
#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof_for_contract(midpoint)]
    fn midpoint_meets_its_contract() {
        midpoint(kani::any(), kani::any());
    }
}
```

Reading it:

- `#[kani::proof_for_contract(midpoint)]` marks the function as a harness
  that checks the contract of `midpoint`. Kani proves that *if the
  preconditions hold on entry, the postconditions hold on exit*, and also
  that nothing inside panics (no overflow, no division by zero, no bad
  index).
- `kani::any()` is a value that can be anything of its type. Here it
  stands for every possible `u32`. The harness calls `midpoint` once;
  you do not have to write a loop over inputs, because the inputs are
  all of them at once.
- You do *not* repeat the precondition in the harness. Kani takes it from
  the `#[pre]` and only considers inputs that satisfy it.

Run it:

```sh
cargo kani --features kani -Z function-contracts
```

The output is long, because Kani reports every internal check. The
interesting part is the check that failed and the summary:

```text
Check 5: midpoint::{closure#3}::{closure#1}::{closure#0}.assertion.1
	 - Status: FAILURE
	 - Description: "attempt to add with overflow"
	 - Location: src/lib.rs:6:5 in function midpoint::{closure#3}::{closure#1}::{closure#0}

SUMMARY:
 ** 1 of 130 failed (2 unreachable)
Failed Checks: attempt to add with overflow
 File: "src/lib.rs", line 6, in midpoint::{closure#3}::{closure#1}::{closure#0}

VERIFICATION:- FAILED
```

The proof failed, and says where: line 6, `a + b`, can overflow. The odd
function name is Kani's view of the closure that adars generates around
the body (see [what code is generated](contracts.md#what-code-is-generated)).
Only the file and line matter.

### Reading the counterexample

"It can overflow" is true but not satisfying. Which input? Ask Kani to
print one as a test you can run:

```sh
cargo kani --features kani -Z function-contracts \
    -Z concrete-playback --concrete-playback=print
```

```text
Concrete playback unit test for `midpoint_meets_its_contract`:
/// Check for `assertion`: "attempt to add with overflow"
#[test]
fn kani_concrete_playback_midpoint_meets_its_contract_12231096663610069259() {
    let concrete_vals: Vec<Vec<u8>> = vec![
        // 4294967295
        vec![255, 255, 255, 255],
        // 4294967295
        vec![255, 255, 255, 255],
    ];
    kani::concrete_playback_run(concrete_vals, midpoint_meets_its_contract);
}
```

The comments are the values of the two `kani::any()` calls in the order
they were made: `a = 4294967295` and `b = 4294967295`, which is
`u32::MAX` twice. The precondition `a <= b` holds, and `a + b` does not
fit in a `u32`. In a debug build, a real call dies:

```rust,should_panic
# fn midpoint(a: u32, b: u32) -> u32 {
#     (a + b) / 2
# }
midpoint(u32::MAX, u32::MAX);
```

```text
attempt to add with overflow
```

You can also paste the generated test into your test suite, to keep the
counterexample as a regression test. Kani can do it for you with
`--concrete-playback=inplace`.

Now fix the function, so that the sum is never formed:

```rust
use adars::{post, pre};

#[pre(a <= b)]
#[post(a <= result && result <= b)]
pub fn midpoint(a: u32, b: u32) -> u32 {
    a + (b - a) / 2
}

assert_eq!(midpoint(2, 10), 6);
assert_eq!(midpoint(u32::MAX, u32::MAX), u32::MAX);
```

Run Kani again:

```text
Checking harness proofs::midpoint_meets_its_contract...
VERIFICATION:- SUCCESSFUL
```

`b - a` cannot underflow because the precondition says `a <= b`, and
`a + (b - a) / 2` cannot overflow because it is at most `b`. Kani checked
all 2^64 pairs, in a fraction of a second.

## How your attributes become Kani contracts

You wrote no Kani-specific code in `midpoint`. With the `kani` feature
the adars attributes also emit these, hidden behind `cfg(kani)`:

| You wrote | Kani sees |
|-----------|-----------|
| `#[pre(c)]` | `kani::requires(c)`: assume `c` on entry |
| `#[post(c1)]`, `#[post(c2)]` | one `kani::ensures` of `c1 && c2`: prove it on exit |
| `old(e)` in a postcondition | the value of `e` on entry, as Kani's own `old` |
| `result` | the returned value |
| `#[invariant(c)]` on the impl | `requires(c)` and `ensures(c)` on each `pub` method it checks at run time |

Some details you will meet:

- **All postconditions are joined into one `ensures`.** Kani 0.68 rejects
  several `ensures` on a function when one of them uses `old`, so adars
  emits one. A failing postcondition is therefore reported as one check:
  Kani's message for it is `This is a placeholder message; Kani doesn't
  support message formatted at runtime`. It means "an `ensures` failed",
  and the line number points to the function.
- **Kani hands the result over by reference.** When your postconditions
  only look inside it (`result.x`, `result[i]`), adars uses the reference.
  When one uses `result` as a whole, the result is cloned, so its type
  must implement `Clone` under Kani.
- **Postconditions are not emitted for `async fn`, `const fn`, results
  that borrow mutably (`&mut T`), or `impl Trait` results.** Preconditions
  still are.
- **The run-time and the proof contracts come from the same text.** You
  cannot have the run-time check say one thing and the proof another.

## Invariants and `kani::modifies`

Invariants turn into a requires and an ensures. This is the same bargain
as Ada's: *assume* the type invariant when a method starts, *prove* it
when the method ends. Here is the account from the previous chapter, as a
complete file. Everything outside `mod proofs` is ordinary Rust and runs
as a normal test too:

```rust
use adars::{invariant, post, pre};

pub struct Account {
    balance: u32,
    limit: u32,
}

#[invariant(self.balance <= self.limit)]
impl Account {
    #[pre(limit > 0)]
    pub fn open(limit: u32) -> Self {
        Account { balance: 0, limit }
    }

    #[pre(amount <= self.limit - self.balance)]
    #[post(self.balance == old(self.balance) + amount)]
    #[cfg_attr(kani, kani::modifies(self))]
    pub fn deposit(&mut self, amount: u32) {
        self.balance += amount;
    }

    #[pre(amount <= self.balance)]
    #[post(result == self.balance)]
    #[cfg_attr(kani, kani::modifies(self))]
    pub fn withdraw(&mut self, amount: u32) -> u32 {
        self.balance -= amount;
        self.balance
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof_for_contract(Account::open)]
    fn open_establishes_the_invariant() {
        let _ = Account::open(kani::any());
    }

    #[kani::proof_for_contract(Account::deposit)]
    fn deposit_meets_its_contract() {
        let mut account = Account { balance: kani::any(), limit: kani::any() };
        account.deposit(kani::any());
    }

    #[kani::proof_for_contract(Account::withdraw)]
    fn withdraw_meets_its_contract() {
        let mut account = Account { balance: kani::any(), limit: kani::any() };
        account.withdraw(kani::any());
    }
}

let mut a = Account::open(100);
a.deposit(60);
assert_eq!(a.withdraw(10), 50);
```

Each harness maps to what the invariant says:

- `open` is a constructor. There is no `self` to assume anything about, so
  the proof is only that the *result* meets the invariant.
- In `deposit`, Kani **assumes** `balance <= limit` on entry (together
  with the precondition), and **proves** it on exit. The harness
  builds an `Account` out of two unknown numbers; Kani throws away
  the ones that break the invariant, because a real `Account` could never
  start in such a state.

### `kani::modifies(self)`

A function contract has a third part that Ada programmers know as a
*frame condition*: which memory the function is allowed to change. Kani
needs it written down for any function that writes through a reference.
`#[cfg_attr(kani, kani::modifies(self))]` says "this method may change
`*self`, and nothing else".

It must come **after** the adars attributes. Reversed, Kani's macro runs
first and the build fails:

```rust,ignore
    #[cfg_attr(kani, kani::modifies(self))]   // too early
    #[pre(amount <= self.balance)]
    #[post(result == self.balance)]
    pub fn withdraw(&mut self, amount: u32) -> u32 { /* ... */ }
```

```text
error: custom attribute panicked
   |
23 |     #[pre(amount <= self.balance)]
   |     ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
   = help: message: Internal Failure: Expected to find `recursion_check` closure, but found none
```

If you leave `modifies` out, the proof compiles and then fails the first
time the body writes:

```text
Checking harness withdraw_nomod...
VERIFICATION RESULT:
 ** 1 of 241 failed (2 unreachable)
Failed Checks: Check that *var_7 is assignable
 File: "src/lib.rs", line 18, in Account::withdraw::{closure#3}::{closure#1}::{closure#0}::{closure#0}
VERIFICATION:- FAILED
```

"is assignable" means: the function wrote to memory its contract did not
declare. Add the `kani::modifies(self)` line.

Under `cfg_attr(kani, ...)` it does nothing in ordinary builds, so the
same source works for both.

### A proof that fails: the weak precondition

Here is the realistic failure. Suppose `deposit` had been written with a
precondition that sounds right:

```rust,ignore
    #[pre(amount <= self.limit)]                    // too weak
    #[post(self.balance == old(self.balance) + amount)]
    #[cfg_attr(kani, kani::modifies(self))]
    pub fn deposit(&mut self, amount: u32) {
        self.balance += amount;
    }
```

The run-time tests pass for ordinary amounts. Kani reports two failures
for `deposit_meets_its_contract`:

```text
VERIFICATION RESULT:
 ** 2 of 244 failed (2 unreachable)
Failed Checks: attempt to add with overflow
 File: "src/lib.rs", line 47, in Account::deposit::{closure#3}::{closure#1}::{closure#0}::{closure#0}
Failed Checks: This is a placeholder message; Kani doesn't support message formatted at runtime
 File: "src/lib.rs", line 36, in Account::deposit::{closure#3}::{closure#1}::{closure#0}
VERIFICATION:- FAILED
```

The first failure is the addition overflowing. The second is the
`ensures`, which here includes the invariant. The playback values, in the
order the harness draws them (`balance`, `limit`, `amount`), are:

```text
Check for `assertion`: "attempt to add with overflow"
    4294967295   (balance)
    4294967295   (limit)
    4294967295   (amount)

Check for `assertion`: "This is a placeholder message; ..."
    1            (balance)
    4294967294   (limit)
    4294967294   (amount)
```

The second one is the instructive one. `balance` is 1, and `limit` is
4294967294, so the invariant holds. `amount` equals `limit`, so the weak
precondition holds. After the deposit, `balance` is 4294967295, which is
larger than `limit`. The method broke the invariant. A test with small
numbers would never have found it, and the run-time invariant check would
have caught it only on the day a balance got that close to its limit.

The fix is the precondition in the complete file above: the room left
under the limit is `self.limit - self.balance`. Subtraction cannot
underflow, because Kani assumes the invariant `balance <= limit` on entry.

```text
Checking harness proofs::deposit_meets_its_contract...
VERIFICATION:- SUCCESSFUL
```

## Using the contract of a function you call

Proofs compose. When `f` calls `g`, the proof of `f` does not have to look
inside `g` again if `g` already has a contract, and `g`'s contract has
been proved by its own harness. Kani replaces the call with the contract:
assume `g`'s precondition holds (and prove that it does), and then assume
that its postcondition holds for the result. This is Kani's
`stub_verified`.

Here is a function built on `midpoint`:

```rust
use adars::{post, pre};

#[pre(a <= b)]
#[post(a <= result && result <= b)]
pub fn midpoint(a: u32, b: u32) -> u32 {
    a + (b - a) / 2
}

#[pre(a <= b && b <= c)]
#[post(a <= result && result <= c)]
pub fn mid_of_range(a: u32, b: u32, c: u32) -> u32 {
    let lo = midpoint(a, b);
    let hi = midpoint(b, c);
    midpoint(lo, hi)
}

assert_eq!(mid_of_range(0, 8, 16), 8);
```

```rust,ignore
#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof_for_contract(mid_of_range)]
    #[kani::stub_verified(midpoint)]
    fn mid_of_range_meets_its_contract() {
        mid_of_range(kani::any(), kani::any(), kani::any());
    }
}
```

`stub_verified` needs another unstable flag, `-Z stubbing`:

```sh
cargo kani --features kani -Z function-contracts -Z stubbing
```

```text
Checking harness proofs::mid_of_range_meets_its_contract...
  - Verified stub: kani_demo::midpoint
VERIFICATION:- SUCCESSFUL
```

"Verified stub" is Kani saying that `midpoint` has its own proof
harness (it does: `midpoint_meets_its_contract`) and that it used the
contract in place of the body. If the callee had no contract, the build
stops with `Target function in stub_verified, midpoint, has no contract`.

Why bother? The proof of `mid_of_range` now stays small however large
`midpoint` is. A function that is expensive to check, such as one with a
loop, is checked once, and its callers only use what it promises. The
price is that the proof of the caller is only as good as the callee's
proof. Run both harnesses.

Without `stub_verified`, Kani follows the call into the body, which works
for small functions and is the right default until a proof gets slow.

## Loops and `#[kani::unwind]`

Kani turns a loop into a bounded number of copies of the body. You tell
it how many with `#[kani::unwind(N)]` on the harness. The bound has to be
one more than the largest number of times the loop *body* can run, which
is `N` iterations needing `unwind(N + 1)`: Kani counts the final test of
the loop condition too.

```rust
use adars::{post, pre};

#[pre(n <= 100)]
#[post(result == n * (n + 1) / 2)]
pub fn sum_to(n: u32) -> u32 {
    let mut total = 0;
    let mut i = 1;
    while i <= n {
        total += i;
        i += 1;
    }
    total
}

assert_eq!(sum_to(10), 55);
```

The precondition caps `n` at 100, so the loop runs at most 100 times:

```rust,ignore
    #[kani::proof_for_contract(sum_to)]
    #[kani::unwind(101)]
    fn sum_to_meets_its_contract() {
        sum_to(kani::any());
    }
```

```text
Checking harness proofs::sum_to_meets_its_contract...
VERIFICATION:- SUCCESSFUL
```

With a bound that is too small, Kani does not guess. It tells you that
the proof is incomplete, rather than saying it succeeded:

```text
Checking harness sum_small_unwind...      (with #[kani::unwind(10)])
VERIFICATION RESULT:
 ** 1 of 123 failed (122 undetermined)
Failed Checks: unwinding assertion loop 0
 File: "src/lib.rs", line 38, in sum_to::{closure#3}::{closure#1}::{closure#0}
VERIFICATION:- FAILED
[Kani] info: Verification output shows one or more unwinding failures.
[Kani] tip: Consider increasing the unwinding value or disabling `--unwinding-assertions`.
```

`unwinding assertion loop 0` is not a bug in your code. It is Kani saying
"there are inputs for which the loop runs longer than I looked". Raise the
bound, or add a precondition that limits the loop.

When the code *is* wrong, a big enough bound shows it. Change the loop
condition to `i < n` and:

```text
Checking harness sum_bug_h...      (with #[kani::unwind(101)])
VERIFICATION RESULT:
 ** 1 of 123 failed (5 unreachable)
Failed Checks: This is a placeholder message; Kani doesn't support message formatted at runtime
 File: "src/lib.rs", line 45, in sum_bug::{closure#3}::{closure#1}
VERIFICATION:- FAILED
```

The "placeholder message" is the postcondition: `result == n * (n + 1) / 2`
does not hold for the loop that stops one early.

A larger unwind costs time and memory roughly in proportion. Prefer a
precondition that keeps the bound small. Recent Kani versions also have an
experimental *loop contracts* feature that proves a loop for any number of
iterations from a loop invariant; it is outside this chapter, and its
status is in Kani's own documentation.

## Loop contracts

`unwind` proves a loop only up to a bound. With the `kani-loops` feature,
a `loop_invariant!` that starts the body of a `while` or `loop` in a
`#[loops]` function is also handed to Kani as a loop contract, and Kani
proves the loop for every number of iterations:

```rust,ignore
#[adars::loops]
fn count_to(n: u32) -> u32 {
    let mut i = 0;
    while i < n {
        adars::loop_invariant!(i <= n);
        i += 1;
    }
    i
}

#[kani::proof]
fn count_to_is_n() {
    assert!(count_to(kani::any()) == n);
}
```

```text
cargo kani --features kani-loops -Z function-contracts -Z loop-contracts
```

The crate needs `#![cfg_attr(kani, feature(stmt_expr_attributes, proc_macro_hygiene))]`.
Kani checks the invariant at the loop head, so it must hold when the loop
exits too. `for` and `while let` loops are not lifted. Do not rely on Kani for
termination: in 0.68 `loop_decreases` accepts a measure that grows and
rejects some valid ones (tested), so `loop_variant!` is never handed to it.
In a loop that got a loop contract Kani starts each iteration from arbitrary
state, so the variant is not checked there; in every other loop (`for`,
`while let`, or no leading invariant) Kani unrolls it and checks the variant
like any assertion.

## `#[never_panics]` and `#[total]`: no hand-written harness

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

Every example here was run with Kani 0.68: `clamp_to`, `digit_sum` and a method on a type with an invariant verify, while a function that divides by an unchecked `b`, indexes an array with an unchecked `i`, or loops past its `unwind` bound makes `cargo kani` report `VERIFICATION:- FAILED`.

## Daily workflow

A few habits that save time:

- **Run one harness.** `cargo kani --features kani -Z function-contracts
  --harness midpoint_meets_its_contract` runs only that harness. The
  name is matched as a substring, so `--harness sum_to` finds
  `proofs::sum_to_meets_its_contract`.
- **Use `--output-format terse`** to cut the output to the verdict, the
  failed checks and the file and line, as in the outputs above.
- **Keep one harness per function**, named for what it proves, and keep it
  trivial: build inputs with `kani::any()`, call, and let the contract do
  the asserting.
- **Shape inputs with `kani::assume`.** To restrict a symbolic input
  beyond the precondition, write `kani::assume(x < 1000)` before the
  call. Every `assume` is a promise you are making about the inputs: a wrong
  one restricts the proof silently.
- **Beware of vacuous proofs.** If the preconditions (plus your assumptions)
  admit no input at all, nothing can fail, and the proof "succeeds". When a
  proof passes suspiciously easily, check that the precondition can be
  satisfied, for example with a test that calls the function.
- **Run it in CI.** This crate's own gate does, with
  `scripts/check.sh --kani`.

## What you can and cannot prove

Kani can prove a lot on Rust code without any annotation beyond the
contract: no overflow, no out-of-bounds index, no division by zero, no
`unwrap` on `None`, and your pre- and postconditions, for every input.

Be clear about what it does not give you:

- **Only fixed-size inputs.** Integers, small arrays, structs of them, and
  collections bounded by an unwind. A `Vec` of arbitrary length needs a
  length bound and an unwind to match.
- **Loops are bounded** (see above), and recursion needs a bound too.
- **Concurrency.** Proving that threads cooperate is outside what these
  contracts do. `Protected`, `Hub` and `Select` are tested, not proved; see
  Kani's documentation for what it supports.
- **Time and performance** are outside what a contract says.
- **A proof is of the contract you wrote.** If the postcondition is too
  weak (`result >= 0` for a `u32`), the proof is true and worthless.
  Write postconditions that pin down the answer.
- **Each harness is separate.** Proving `withdraw` does not prove
  `deposit`. Proving `open` and every method together is what makes the
  invariant hold for a whole type: it holds on construction, and every
  `pub` method preserves it.

And the limits that come from how adars emits contracts (these are also in
the [limitations](limitations.md) chapter):

- A method that changes `self` needs `kani::modifies(self)`, written after
  the adars attributes.
- A postcondition whose `result` is not only projected (`result.x`,
  `result[i]`) needs a `Clone` result.
- There are no postconditions for `async` or `const` functions, `&mut`
  results, or `impl Trait` results.
- `#[pre]` and `#[post]` conditions are ordinary Rust expressions, because
  they must also run as plain checks. They cannot use Kani-only helpers.

## How this relates to SPARK

[SPARK](https://www.adacore.com/about-spark) is a subset of Ada designed
for proof, and the tool that proves it, GNATprove, is what this chapter's
workflow is modelled on. Ada's `Pre`, `Post` and `Type_Invariant`
aspects mean the same in SPARK as the attributes here; they are run-time
checks in a normal build and proof obligations in GNATprove.

The difference is in the engine. GNATprove translates the program into
logic and uses automatic provers; it proves properties for unbounded
inputs and loops when the programmer supplies loop invariants, and it
can show that a subprogram is free of run-time errors without a single
test. Kani is a bounded model checker: it unrolls loops and checks the
resulting finite program exhaustively. That makes it easier to use (no
loop invariants for loops of known bound) and more limited in reach.

The practical route for an `adars` user is the same as in SPARK: write the
contract once, run it as a check during development, prove it for the
functions where it matters, and keep the proofs in CI.

For this crate's own proofs, see `src/proofs.rs`. It proves the arithmetic of
the ranged, modular and decimal types and the bit-layout encodings the same
way, and holds contract proofs for a division function and the `Account`
used here.
