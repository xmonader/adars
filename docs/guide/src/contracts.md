# Contracts: preconditions, postconditions and invariants

A contract is a promise about a function, written as code, and checked by
the machine. `adars` gives you three attributes for it: `#[pre]`,
`#[post]` and `#[invariant]`. This chapter teaches them from scratch. The
next chapter, [Proving contracts with Kani](kani.md), shows how the same
text can be proved for every input instead of checked on the inputs you
happen to run.

## The problem: promises that rot

Every function has promises. "`b` must not be zero." "The result is never
larger than the input." "The balance never exceeds the limit." Most code
keeps these promises in the programmer's head, in a doc comment, or in a
scatter of `assert!` calls.

Comments rot. Nobody runs them. Six months later the comment says
"returns a sorted list" and the function does not.

Scattered asserts are better, but they have their own problems:

- They sit in the middle of the body, so a reader cannot tell the
  function's promises from its implementation.
- A function with three early returns needs the same final assert three
  times, and someone forgets one.
- A property about a whole type ("the balance never exceeds the limit")
  has to be asserted in every method. The day someone adds a new method,
  the property is silently unchecked.

A contract fixes all three. It is declared next to the signature, it is
checked on every way out of the function, and a type-wide rule is written
once and applies to every method, including the ones written next year.

## The Ada idea

Ada is a language built for software that must not fail: flight control,
railway signalling, medical devices. Since Ada 2012 its contracts are part
of the language, as *aspects* written beside a declaration:

```text
function Withdraw (Account : in out Account_Type; Amount : Natural)
   return Natural
with
   Pre  => Amount <= Account.Balance,
   Post => Withdraw'Result = Account.Balance'Old - Amount;
```

Four ideas matter:

- **`Pre`** is the precondition. It is the caller's obligation. If it is
  false when the function is called, the caller has a bug.
- **`Post`** is the postcondition. It is the function's obligation. If it
  is false when the function returns, the function has a bug.
- **`'Old` and `'Result`** let a postcondition talk about values at two
  moments: `X'Old` is the value of `X` on entry, and `F'Result` is the
  return value.
- **`Type_Invariant`** is a condition that must hold for every value of a
  type whenever code outside the type can see it. Inside the type's own
  operations it may be broken for a while, as long as it is restored
  before the operation returns.

Ada's tooling can check these at run time or prove them before the
program runs (SPARK does the second, see [Kani](kani.md)). `adars` brings
the same four ideas to Rust:

| Ada | adars |
|-----|-------|
| `Pre => C` | `#[pre(C)]` |
| `Post => C` | `#[post(C)]` |
| `X'Old` | `old(X)` |
| `F'Result` | `result` |
| `Type_Invariant => C` | `#[invariant(C)]` on an `impl` block |
| `pragma Assertion_Policy (Ignore)` | the `assertion-policy-ignore` feature |

## The basics

Add `#[pre]` for what the caller must guarantee, and `#[post]` for what
the function guarantees back. In a postcondition `result` is the value
being returned.

```rust
use adars::{post, pre};

#[pre(b != 0)]
#[post(result * b <= a)]
#[post(a - result * b < b)]
fn div(a: u32, b: u32) -> u32 {
    a / b
}

assert_eq!(div(17, 5), 3);
```

The two postconditions say what integer division means: the quotient times
`b` does not overshoot `a`, and the remainder is smaller than `b`. They
are a specification of `div` that does not say *how* it works. If someone
replaces `a / b` with a faster routine and gets it wrong, the first call
that exposes it panics.

A broken precondition panics, naming the function and the condition's
text:

```rust,should_panic
use adars::{post, pre};

#[pre(b != 0)]
#[post(result * b <= a)]
fn div(a: u32, b: u32) -> u32 {
    a / b
}

div(1, 0);
```

```text
precondition failed in `div`: b != 0
```

A contract failure is a bug in the program, not an input error to handle,
so it panics rather than returning an error. See
[Contract or Result?](#contract-or-result-at-an-api-boundary) below for
when to use which.

## A full tour

### Several conditions, and messages

Stack as many `#[pre]` and `#[post]` attributes as you like. Preconditions
are checked in the order written, then the body runs, then postconditions
are checked in the order written. The first failure panics.

Add a message as a second argument. It is a string literal, and it is
appended to the panic in parentheses:

```rust
use adars::{post, pre};

# fn panic_msg(f: impl FnOnce()) -> String {
#     let err = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_err();
#     err.downcast_ref::<String>().cloned().unwrap_or_default()
# }
#[pre(b != 0, "division by zero")]
#[post(result * b <= a, "quotient too large")]
fn div(a: u32, b: u32) -> u32 {
    a / b
}

let msg = panic_msg(|| {
    div(1, 0);
});
assert_eq!(msg, "precondition failed in `div`: b != 0 (division by zero)");
```

```text
precondition failed in `div`: b != 0 (division by zero)
```

A raw string works too, which is handy when the message contains quotes,
backslashes or braces. The message is passed through exactly as written:

```rust
use adars::pre;

# fn panic_msg(f: impl FnOnce()) -> String {
#     let err = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_err();
#     err.downcast_ref::<String>().cloned().unwrap_or_default()
# }
#[pre(n > 0, r"n must be {positive}, got \n")]
fn positive(n: i32) -> i32 {
    n
}

let msg = panic_msg(|| {
    positive(0);
});
assert_eq!(msg, r"precondition failed in `positive`: n > 0 (n must be {positive}, got \n)");
```

The message must be a literal. It is not a format string, so it cannot
mention the actual values. When you need the values, put them in the
condition's inputs and read the panic together with the call site, or
check by hand and use `panic!` with a formatted message.

The text of the condition in the panic is the source text of the
condition, printed back from its tokens. Spacing may differ slightly from
what you typed: `result.is_ok() == (s.len() > 0)` is printed as
`result.is_ok() ==(s.len() > 0)`.

### `result`: the return value

`result` is the value the function returns, whichever way it leaves. A
postcondition runs on early `return` as well as on falling off the end:

```rust
use adars::post;

#[post(result >= 10, "always at least ten")]
fn buggy(x: u32) -> u32 {
    if x > 5 {
        return x * 2; // an early return is still checked
    }
    x // 3 is not at least ten
}

assert_eq!(buggy(6), 12);
assert!(std::panic::catch_unwind(|| buggy(3)).is_err());
```

```text
postcondition failed in `buggy`: result >= 10 (always at least ten)
```

If the function returns `()`, `result` is `()` and there is little to say
about it. Postconditions of such functions talk about arguments and
`self` instead.

`result` is an ordinary variable inside the condition. You can call
methods on it, index it, pattern match on it:

```rust
use adars::post;

#[post(result.windows(2).all(|w| w[0] <= w[1]))]
#[post(result.len() == v.len())]
fn sorted(v: &[u32]) -> Vec<u32> {
    let mut out = v.to_vec();
    out.sort();
    out
}

assert_eq!(sorted(&[3, 1, 2]), [1, 2, 3]);
```

When the function returns a `Result`, use `matches!` or `map_or`:

```rust
use adars::post;

#[post(result.as_ref().map_or(true, |n| *n % 2 == 0))]
fn parse_double(s: &str) -> Result<u32, std::num::ParseIntError> {
    let n: u32 = s.parse()?;
    Ok(n * 2)
}

assert_eq!(parse_double("21"), Ok(42));
assert!(parse_double("x").is_err());
```

Here the `?` can leave the function with an `Err`, and the postcondition
still runs on it. That is why the condition says "if it is `Ok`, then it
holds". A postcondition is checked on *every* exit, errors included, so
write it to be true for the error case too.

### `old(..)`: the value on entry

A postcondition often compares the state after the call with the state
before. `old(expr)` is the value `expr` had when the function was
entered:

```rust
use adars::{post, pre};

pub struct Counter {
    n: u32,
}

impl Counter {
    #[pre(self.n < u32::MAX)]
    #[post(self.n == old(self.n) + 1)]
    #[post(result == self.n)]
    pub fn tick(&mut self) -> u32 {
        self.n += 1;
        self.n
    }
}

let mut c = Counter { n: 41 };
assert_eq!(c.tick(), 42);
```

`old` takes any expression, not just a field. It can be a method call,
an arithmetic expression, an index, and it can appear several times:

```rust
use adars::{post, pre};

#[pre(i < v.len() && j < v.len())]
#[post(v[i] == old(v[j]) && v[j] == old(v[i]))]
#[post(v.len() == old(v.len()))]
fn swap(v: &mut [u32], i: usize, j: usize) {
    let t = v[i];
    v[i] = v[j];
    v[j] = t;
}

let mut v = [1, 2, 3];
swap(&mut v, 0, 2);
assert_eq!(v, [3, 2, 1]);
```

How it works: before the body runs, each `old(expr)` is evaluated and
**cloned** into a hidden variable. That has three consequences.

First, the type of `expr` must be `Clone`. If it is not, the build fails
at the contract:

```rust,compile_fail
use adars::post;

struct Token(u32);

#[post(old(t).0 == result)]
fn id(t: Token) -> u32 {
    t.0
}
```

```text
error[E0277]: the trait bound `Token: Clone` is not satisfied
 --> src/lib.rs:5:1
  |
5 | #[post(old(t).0 == result)]
  | ^^^^^^^^^^^^^^^^^^^^^^^^^^^ the trait `Clone` is not implemented for `Token`
  |
help: consider annotating `Token` with `#[derive(Clone)]`
```

Second, cloning costs time. `old(self.items.clone())` copies a whole
vector on every call. Capture the small fact you need instead:
`old(self.items.len())`, or `old(self.items.first().copied())`.

Third, `old` is evaluated *after* the preconditions, so a precondition can
protect an `old` expression. In `swap` above, `old(v[j])` would panic with
an index error if `j` were out of range, but the `#[pre]` fails first and
reports the real problem.

`old(..)` is only recognised as a call written `old(...)`. A method named
`old`, as in `x.old(1)`, or a path such as `module::old(1)`, is left
alone.

### Early return and `?`

The body of the function is run inside a closure that is called once, so
`return` and `?` inside the body leave the closure with a value, and the
postconditions then run on that value. You write the body as always:

```rust
use adars::{post, pre};

#[derive(Debug, PartialEq)]
pub enum Error {
    Empty,
    NotNumber,
}

#[pre(s.len() < 100)]
#[post(result.is_ok() == s.parse::<i64>().is_ok())]
fn first_number(s: &str) -> Result<i64, Error> {
    if s.is_empty() {
        return Err(Error::Empty);
    }
    let n = s.parse::<i64>().map_err(|_| Error::NotNumber)?;
    Ok(n)
}

assert_eq!(first_number("7"), Ok(7));
assert_eq!(first_number(""), Err(Error::Empty));
assert_eq!(first_number("x"), Err(Error::NotNumber));
```

One consequence of the closure: a postcondition cannot use an argument
that the body moves away. The closure takes ownership, so the argument is
gone when the postcondition runs. Use `old(..)` to capture what you need
before the body starts:

```rust,compile_fail
use adars::post;

#[post(result == v.len())]
fn consume(v: Vec<i32>) -> usize {
    let n = v.len();
    drop(v);
    n
}
```

```text
error[E0382]: borrow of moved value: `v`
 --> src/lib.rs:4:18
  |
2 | #[post(result == v.len())]
  | -----------------^--------
  | |                |
  | |                value borrowed here after move
  | value moved into closure here
```

The fix is `#[post(result == old(v.len()))]`.

### Methods and free functions

Contracts work on free functions, inherent methods, trait impl methods and
associated functions. The attributes see `self` and the parameters by
their names.

```rust
use adars::{post, pre};

pub struct Bounded {
    value: i32,
    max: i32,
}

impl Bounded {
    #[pre(max >= 0)]
    #[post(result.value == 0 && result.max == max)]
    pub fn new(max: i32) -> Self {
        Bounded { value: 0, max }
    }

    #[pre(self.value + by <= self.max, "would pass the maximum")]
    #[post(self.value == old(self.value) + by)]
    pub fn add(&mut self, by: i32) {
        self.value += by;
    }
}

let mut b = Bounded::new(10);
b.add(4);
assert_eq!(b.value, 4);
```

On a trait impl, the contract goes on the implementing method:

```rust
use adars::{post, pre};

trait Shape {
    fn scale(&mut self, k: u32);
}

struct Square(u32);

impl Shape for Square {
    #[pre(k > 0)]
    #[post(self.0 == old(self.0) * k)]
    fn scale(&mut self, k: u32) {
        self.0 *= k;
    }
}

let mut s = Square(3);
s.scale(2);
assert_eq!(s.0, 6);
```

A contract needs a body to wrap. A trait method declaration with no body,
and any other function with no body, is rejected with
"contracts can only be attached to functions with a body". A contract on
a trait's default method is allowed, because it has a body.

### Generics and `where` clauses

Generic parameters, bounds and `where` clauses are passed through
untouched. The condition can use whatever the bounds allow:

```rust
use adars::{post, pre};

#[pre(!items.is_empty())]
#[post(items.contains(result))]
fn largest<T: PartialOrd + PartialEq>(items: &[T]) -> &T {
    let mut best = &items[0];
    for x in items {
        if x > best {
            best = x;
        }
    }
    best
}

#[pre(n > 0)]
#[post(result.len() == n)]
fn repeat<T>(x: T, n: usize) -> Vec<T>
where
    T: Clone,
{
    vec![x; n]
}

assert_eq!(*largest(&[1, 5, 3]), 5);
assert_eq!(repeat('a', 3), ['a', 'a', 'a']);
```

`result` may be a reference, as in `largest`. If the return type is
`impl Trait`, `result` has that opaque type, and the condition can only
use what the trait gives it.

### Async functions

`#[pre]` works on an `async fn`. Because an async function does not run
until the future is polled, the precondition is checked on the first poll,
not at the call:

```rust
use adars::pre;
use std::future::Future;
use std::task::{Context, Poll, Waker};

# fn block_on<F: Future>(f: F) -> F::Output {
#     let mut f = std::pin::pin!(f);
#     let mut cx = Context::from_waker(Waker::noop());
#     loop {
#         if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
#             return v;
#         }
#     }
# }
#[pre(n > 0)]
async fn fetch(n: u32) -> u32 {
    n * 2
}

let fut = fetch(0); // no panic yet
assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| block_on(fut))).is_err());
assert_eq!(block_on(fetch(4)), 8);
```

`#[post]` works on an `async fn` too. The body runs to completion, awaits
included, and then the postconditions are checked on `result`. `old(..)`
is captured on the first poll, together with the preconditions:

```rust
use adars::post;
use std::future::Future;
use std::task::{Context, Poll, Waker};

# fn block_on<F: Future>(f: F) -> F::Output {
#     let mut f = std::pin::pin!(f);
#     let mut cx = Context::from_waker(Waker::noop());
#     loop {
#         if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
#             return v;
#         }
#     }
# }
async fn lookup(id: u32) -> Result<u32, String> {
    if id == 0 { Err("no such id".into()) } else { Ok(id * 10) }
}

#[post(result.as_ref().is_ok_and(|v| *v >= 10) || result.is_err())]
async fn price(id: u32) -> Result<u32, String> {
    let base = lookup(id).await?; // `?` and `return` work as usual
    Ok(base)
}

assert_eq!(block_on(price(3)), Ok(30));
assert!(block_on(price(0)).is_err());
```

`#[post]` is not supported on a `const fn` and is a compile error:

```rust,compile_fail
use adars::post;

#[post(result > 0)]
const fn a() -> u32 {
    1
}
```

```text
error: #[post] is not supported on const fn `a`
```

`#[pre]` is allowed on a `const fn`.

### Attribute spelling

You can import the attributes (`use adars::{pre, post, invariant};`) or
write them with a path: `#[adars::pre(..)]` and `#[::adars::post(..)]`.
Sibling attributes written with either form are recognised together.

## Type invariants

A type invariant is a rule about a type's data that must always hold
between operations. Put `#[invariant(condition)]` on an inherent `impl`
block. The condition is written over `self`:

```rust
use adars::{invariant, post, pre};

pub struct Account {
    balance: u64,
    limit: u64,
}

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

    pub fn balance(&self) -> u64 {
        self.balance
    }
}

let mut a = Account::new(100);
a.deposit(60);
assert_eq!(a.withdraw(10), 50);
assert_eq!(a.balance(), 50);
```

You wrote the invariant once. Now every `pub` method is checked on the
way out, with no extra code in the methods themselves. If a new method
breaks the rule, the first test that calls it fails.

A violation names the type, the method, and the condition:

```rust
use adars::invariant;

pub struct Account {
    balance: u64,
    limit: u64,
}

#[invariant(self.balance <= self.limit)]
impl Account {
    pub fn new(limit: u64) -> Self {
        Account { balance: 0, limit }
    }

    /// A buggy method: forgets the limit.
    pub fn bonus(&mut self) {
        self.balance = self.limit + 1;
    }
}

let msg = std::panic::catch_unwind(|| Account::new(5).bonus())
    .unwrap_err()
    .downcast_ref::<String>()
    .cloned()
    .unwrap();
assert_eq!(
    msg,
    "type invariant of `Account` violated on exit from `bonus`: self.balance <= self.limit"
);
```

```text
type invariant of `Account` violated on exit from `bonus`: self.balance <= self.limit
```

### Where the invariant is checked

The rule follows Ada: an invariant has to hold whenever code outside the
type can observe a value, and may be broken in between. `adars` checks it
at these points:

- **On exit from every `pub` method that borrows `self`**, with `&self` or
  `&mut self`. This includes methods that return early or with `?`.
- **On the result of every `pub` function that returns `Self`, `Option<Self>`
  or `Result<Self, E>`**: constructors, builders, and methods that take
  `self` by value and return a new value. The type may be written as
  `Self` or by name, and `Option` and `Result` may be path-qualified. A
  `None` or an `Err` is not checked: there is no value to check.

It does **not** check:

- Private methods (no `pub`). They are the type's own helpers, and may
  break the invariant on the way to restoring it.
- Anything on entry. The invariant is a promise the type makes about its
  own methods; it is not a precondition on the caller.
- `pub` methods that take `self` by value and return something else, since
  `self` is gone by then.
- `const fn` and `async fn` methods.
- Methods whose result may hold a mutable borrow of `self`, as explained
  below.

`pub(crate)` and `pub(super)` count as `pub`. Only the lack of `pub`
turns the check off.

### Private helpers may break the invariant

Splitting a change into steps is normal. A helper that does one step is
free to leave the type in an in-between state, so long as the public
method that calls it restores the invariant:

```rust
use adars::invariant;

pub struct Stack {
    items: Vec<i32>,
    cap: usize,
}

#[invariant(self.items.len() <= self.cap)]
impl Stack {
    pub fn new(cap: usize) -> Self {
        Stack { items: Vec::new(), cap }
    }

    /// Private: not checked, so it may overfill.
    fn force_push(&mut self, x: i32) {
        self.items.push(x);
    }

    /// Grows the stack's capacity, then adds an item. The invariant is
    /// broken between the two steps and restored by the end.
    pub fn push_growing(&mut self, x: i32) {
        self.force_push(x); // len is now cap + 1 when full
        self.cap = self.cap.max(self.items.len());
    }

    /// Leaves the stack broken: caught on exit.
    pub fn overfill(&mut self) {
        self.force_push(0);
        self.force_push(0);
    }
}

let mut s = Stack::new(1);
s.push_growing(1);
s.push_growing(2); // between the two steps len > cap, but nobody saw it
assert_eq!(s.items.len(), 2);
assert!(std::panic::catch_unwind(move || s.overfill()).is_err());
```

Because only `pub` entries are checked, put the dangerous mutation in
private functions, and keep the public surface small.

### Constructors

A constructor has no `self` to check on exit, so the *result* is checked
instead. `Self`, `Option<Self>` and `Result<Self, E>` are all understood.
This is what stops a constructor from building a value that breaks its own
type's rule:

```rust
use adars::invariant;

#[derive(Debug)]
pub struct Range {
    lo: i32,
    hi: i32,
}

#[invariant(self.lo <= self.hi)]
impl Range {
    pub fn new(lo: i32, hi: i32) -> Self {
        Range { lo, hi }
    }

    /// Option: None is fine, Some is checked.
    pub fn checked(lo: i32, hi: i32) -> Option<Self> {
        Some(Range { lo, hi })
    }

    /// Result: Err is fine, Ok is checked.
    pub fn parse(s: &str) -> Result<Range, String> {
        let (a, b) = s.split_once("..").ok_or("expected lo..hi")?;
        let lo = a.parse().map_err(|_| "bad lo".to_string())?;
        let hi = b.parse().map_err(|_| "bad hi".to_string())?;
        Ok(Range { lo, hi })
    }
}

assert!(Range::new(1, 5).lo == 1);
assert!(Range::checked(1, 5).is_some());
assert!(Range::parse("x").is_err()); // Err: not checked
assert!(std::panic::catch_unwind(|| Range::new(5, 1)).is_err());
assert!(std::panic::catch_unwind(|| Range::parse("5..1")).is_err());
```

Note that the last line panics, not returns `Err`: `parse` has a bug (it
should reject `5..1`), and the invariant found it. That is the point.

### `#[skip_invariant]` and methods that lend out `self`

A method can return something that still borrows `self` mutably, such as
`&mut T` or `IterMut`. The invariant check needs `self` after the body,
while the result still holds the borrow, and the borrow checker forbids
that. `adars` recognises the common shapes and skips them on its own:
any return type containing `&` or a lifetime, `impl Trait`, and a list of
standard library types that hold a mutable borrow (`IterMut`, `Drain`,
`Entry`, `RefMut`, `MutexGuard`, and others).

For your own types that borrow without saying so, such as
`fn guard(&mut self) -> Guard`, the check cannot be skipped
automatically, and the build fails:

```rust,compile_fail
use adars::invariant;

pub struct Guard<'a>(&'a mut u32);
pub struct S {
    v: u32,
}

#[invariant(self.v < 10)]
impl S {
    pub fn guard(&mut self) -> Guard {
        Guard(&mut self.v)
    }
}
```

```text
error[E0501]: cannot borrow `*self` as immutable because previous closure requires unique access
   --> src/lib.rs:4:1
    |
  4 | #[invariant(self.v < 10)]
    | ^^^^^^^^^^^^^^^^^^^^^^^^^
    | |
    | second borrow occurs here
    | closure construction occurs here
    | returning this value requires that `self.v` is borrowed for `'1`
```

Mark the method `#[skip_invariant]` to opt out of the check:

```rust
use adars::{invariant, skip_invariant};

pub struct Guard<'a>(&'a mut u32);
pub struct S {
    v: u32,
}

#[invariant(self.v < 10)]
impl S {
    #[skip_invariant]
    pub fn guard(&mut self) -> Guard {
        Guard(&mut self.v)
    }
}

let mut s = S { v: 1 };
*s.guard().0 = 99; // the invariant is not checked here
```

You can use `#[skip_invariant]` on any `pub` method, whenever you want to
opt out, for example for a method that deliberately builds an
in-between state for its caller. It is only meaningful inside an
`#[invariant]` impl block; elsewhere it does nothing.

### What an invariant cannot cover

- **It guards the public interface, not the fields.** Inside the module
  that defines the type, code can write `Account { balance: 9, limit: 1 }`
  without any check. The next `pub` method that exits will catch it, but
  not before. Keep fields private and construct through checked
  constructors.
- **It is on an inherent impl.** An `#[invariant]` on `impl Trait for T`
  is a compile error ("goes on an inherent impl block, not a trait impl").
- **Split impl blocks need one each.** If a type has two inherent `impl`
  blocks, each `#[invariant]` covers its own block. Put the attribute
  with the same condition on both blocks you want checked.
- **It runs on every `&self` method too.** A read-only method cannot break
  the rule unless it uses interior mutability, but the check still runs.
  If the invariant is expensive, this matters (see [Cost](#cost-and-turning-contracts-off)).

### How invariants and method contracts combine

You can put `#[pre]` and `#[post]` on methods inside an `#[invariant]`
block. The order is: preconditions, the `old(..)` captures, the body, the
invariant check, then the postconditions. A method that breaks both its
postcondition and the invariant reports the invariant first:

```rust
use adars::{invariant, post};

pub struct C {
    v: u32,
}

#[invariant(self.v < 10)]
impl C {
    #[post(self.v == old(self.v) + 1)]
    pub fn bump(&mut self) {
        self.v += 100; // breaks both the invariant and the post
    }
}

let msg = std::panic::catch_unwind(|| C { v: 0 }.bump())
    .unwrap_err()
    .downcast_ref::<String>()
    .cloned()
    .unwrap();
assert_eq!(msg, "type invariant of `C` violated on exit from `bump`: self.v < 10");
```

## Loop invariants and variants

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

Forgetting `#[loops]` is caught at compile time ("`loop_variant!`
remembers the previous iteration's value, so the enclosing function needs
the `#[adars::loops]` attribute"):

```rust,compile_fail
fn countdown(mut n: u32) {
    while n > 0 {
        adars::loop_variant!(decreases n);
        n -= 1;
    }
}
```

`assertion-policy-ignore` compiles both to nothing. A `loop_variant!` is
checked where it stands, so put it first in the body, as above, for a
measure of the whole iteration. With `kani-loops` (see below) an invariant
that starts a `while` or `loop` body is also given to Kani as a loop
contract.

## What code is generated

There is no magic: the attributes rewrite your function into ordinary
Rust. Knowing the shape helps you read compiler errors and reason about
cost. For this function:

```rust,ignore
#[pre(b != 0, "division by zero")]
#[post(result * b <= a)]
fn div(a: u32, b: u32) -> u32 {
    a / b
}
```

the macro produces the equivalent of the following, which compiles and
behaves the same:

```rust
fn div(a: u32, b: u32) -> u32 {
    // 1. preconditions, in order
    if !(b != 0) {
        panic!("{}", "precondition failed in `div`: b != 0 (division by zero)");
    }
    // 2. `old(..)` captures would go here, each cloned
    // 3. the body, in a closure called once, so `return` and `?` work
    let ret = (|| -> u32 { a / b })();
    // 4. postconditions, in order, with `result` renamed to `ret`
    if !(ret * b <= a) {
        panic!("{}", "postcondition failed in `div`: result * b <= a");
    }
    ret
}

assert_eq!(div(7, 2), 3);
```

In the real expansion the closure is called through
`::adars::__private::call_once`, which takes an `FnOnce` so that the body
can move values out (including `&mut` arguments).

With `old`, the captures sit between the preconditions and the body. This
is the expansion of `deposit` in the account above, written by hand:

```rust
pub struct Account {
    balance: u64,
    limit: u64,
}

impl Account {
    pub fn deposit(&mut self, amount: u64) {
        // precondition
        if !(self.balance + amount <= self.limit) {
            panic!(
                "{}",
                "precondition failed in `deposit`: self.balance + amount <= self.limit (over the limit)"
            );
        }
        // old(self.balance), cloned
        let old_0 = Clone::clone(&(self.balance));
        // body
        let ret = (|| {
            self.balance += amount;
        })();
        // postcondition: `old(self.balance)` became `old_0`
        if !(self.balance == old_0 + amount) {
            panic!(
                "{}",
                "postcondition failed in `deposit`: self.balance == old(self.balance) + amount"
            );
        }
        ret
    }
    # fn check(&self) -> bool { self.balance <= self.limit }
}

let mut a = Account { balance: 1, limit: 10 };
a.deposit(2);
assert_eq!(a.balance, 3);
```

For `#[invariant(cond)]` on an `impl` block, the macro adds one hidden
method to the block, `fn __adars_invariant_<hash>(&self) -> bool { cond }`,
and wraps each qualifying `pub` method with the same closure shape. The
check is a postcondition, `self.__adars_invariant_<hash>()`, with the
message "type invariant of `T` violated on exit from `m`: cond". For a
constructor the check is called on the result instead
(`__adars_ret.__adars_invariant_<hash>()`, or the `Some`/`Ok` payload).
The hash makes two impl blocks of one type define two different methods.

Two details are worth knowing:

- The user's tokens are spliced into the output as they are, not printed
  and parsed again. Hygiene and `$crate` inside a `macro_rules!` that
  generates contract functions behave as in any other code.
- Attributes next to each other are expanded together, in one pass, so
  the order of `#[pre]` and `#[post]` among themselves is the order you
  wrote them, and `#[pre]` always runs before `old` is captured.

## Cost and turning contracts off

A contract is ordinary code, and it runs every time. Plan for that:

- A cheap condition (`b != 0`, `self.balance <= self.limit`) costs a
  compare and a branch.
- A condition that scans a collection (`v.windows(2).all(..)`,
  `is_sorted()`) costs `O(n)` per call. A binary search with an `O(n)`
  sortedness precondition is slower than a linear search.
- Each `old(..)` clones its argument.
- An invariant runs after every `pub` method that borrows `self`, even
  read-only ones.

That cost is the price of catching bugs while testing. For production you
can compile every contract away, as Ada's `pragma Assertion_Policy
(Ignore)` does. Enable the `assertion-policy-ignore` feature:

```toml
[dependencies]
adars = { version = "0.1", features = ["assertion-policy-ignore"] }
```

With it, `#[pre]` and `#[post]` expand to the function exactly as you
wrote it, `#[invariant]` generates no check method, and `old` is never
evaluated. A broken contract is then not noticed at all: a function that
should have panicked returns its wrong answer.

A common setup is a feature of your own that forwards to it, so release
builds opt in:

```toml
[features]
no-contracts = ["adars/assertion-policy-ignore"]
```

```sh
cargo build --release --features no-contracts
```

Two cautions.

**Cargo unifies features.** If any crate in your dependency tree enables
`assertion-policy-ignore` on `adars`, contracts are off for *every* crate
that uses `adars` in that build, yours included. Your tests can then pass
with contracts silently off. Run your tests without the feature, and when
a test about a contract surprises you, check `cargo tree -e features -i adars`.

**Variables used only in contracts become unused.** With the contracts gone,
an argument that only a contract mentioned triggers an `unused_variables`
warning. Prefix it with an underscore, or put `#[allow(unused_variables)]`
on the function, if the warning is noise in your release build.

Because a contract can be removed, its condition must have **no side
effects**. If `#[pre(next_id() > 0)]` increments a counter, the program
behaves differently with contracts off. Conditions should only read.

## Patterns

### A bank account

The account above is the shape most invariants take: a rule linking two
fields (`balance <= limit`), constructors that establish it, and methods
whose preconditions say what the caller must make true:

```rust
use adars::{invariant, post, pre};

pub struct Account {
    balance: u64,
    limit: u64,
}

#[invariant(self.balance <= self.limit)]
impl Account {
    #[pre(limit > 0)]
    pub fn open(limit: u64) -> Self {
        Account { balance: 0, limit }
    }

    #[pre(self.balance + amount <= self.limit, "over the limit")]
    #[post(self.balance == old(self.balance) + amount)]
    pub fn deposit(&mut self, amount: u64) {
        self.balance += amount;
    }

    #[pre(amount <= self.balance, "insufficient funds")]
    #[post(self.balance == old(self.balance) - amount)]
    pub fn withdraw(&mut self, amount: u64) {
        self.balance -= amount;
    }

    /// Moves money between two accounts. Both invariants are checked, because
    /// both are `&mut self` methods.
    #[pre(self.balance >= amount && to.balance + amount <= to.limit)]
    #[post(self.balance + to.balance == old(self.balance) + old(to.balance))]
    pub fn transfer(&mut self, to: &mut Account, amount: u64) {
        self.withdraw(amount);
        to.deposit(amount);
    }
}

let mut a = Account::open(100);
let mut b = Account::open(50);
a.deposit(80);
a.transfer(&mut b, 30);
assert_eq!((a.balance, b.balance), (50, 30));
```

The postcondition of `transfer` is the property that matters to a bank:
money is conserved. It says nothing about how.

Note that the invariant is checked only for `self`. `to` is another
`Account`, and `to.deposit` checks it on exit, because that is a `pub`
method on `to`.

### A bounded stack or queue

A fixed-capacity container is the classic invariant: the length never
exceeds the capacity.

```rust
use adars::{invariant, post, pre};

pub struct Stack {
    items: Vec<i32>,
    cap: usize,
}

#[invariant(self.items.len() <= self.cap)]
impl Stack {
    #[pre(cap > 0)]
    pub fn new(cap: usize) -> Self {
        Stack { items: Vec::new(), cap }
    }

    #[pre(!self.is_full(), "push on a full stack")]
    #[post(self.items.len() == old(self.items.len()) + 1)]
    #[post(self.top() == Some(&x))]
    pub fn push(&mut self, x: i32) {
        self.items.push(x);
    }

    #[pre(!self.items.is_empty())]
    #[post(self.items.len() == old(self.items.len()) - 1)]
    pub fn pop(&mut self) -> i32 {
        self.items.pop().unwrap()
    }

    pub fn top(&self) -> Option<&i32> {
        self.items.last()
    }

    pub fn is_full(&self) -> bool {
        self.items.len() >= self.cap
    }
}

let mut s = Stack::new(2);
s.push(1);
s.push(2);
assert!(s.is_full());
assert_eq!(s.pop(), 2);
assert!(std::panic::catch_unwind(move || {
    s.push(3);
    s.push(4);
})
.is_err());
```

```text
precondition failed in `push`: !self.is_full() (push on a full stack)
```

Postconditions may call the type's own query methods (`self.top()`). Those
queries are themselves `pub` methods, so keep them cheap and free of
contracts that call back into the one you are checking.

### A state machine

A precondition on the current state, and a postcondition on the next,
documents the legal transitions of a state machine:

```rust
use adars::{post, pre};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Closed,
    Open,
    Locked,
}

pub struct Door {
    state: State,
}

impl Door {
    pub fn new() -> Self {
        Door { state: State::Closed }
    }

    #[pre(self.state == State::Closed)]
    #[post(self.state == State::Open)]
    pub fn open(&mut self) {
        self.state = State::Open;
    }

    #[pre(self.state == State::Open)]
    #[post(self.state == State::Closed)]
    pub fn close(&mut self) {
        self.state = State::Closed;
    }

    #[pre(self.state == State::Closed, "close the door before locking")]
    #[post(self.state == State::Locked)]
    pub fn lock(&mut self) {
        self.state = State::Locked;
    }
}

let mut d = Door::new();
d.open();
d.close();
d.lock();
assert_eq!(d.state, State::Locked);
assert!(std::panic::catch_unwind(move || d.open()).is_err()); // locked doors do not open
```

Every call is a transition the table allows, and the panic names the
transition that was tried in the wrong state. Compare this with the
type-state pattern (one Rust type per state), which makes illegal calls a
compile error. Type-state is stronger where it fits, and contracts are
simpler when the states are many or are decided at run time.

### Contract or `Result` at an API boundary

The question comes up at the edge of your system: should bad input be a
failed precondition or an `Err`? Use this rule:

- If the caller can *know* the argument is bad without asking the outside
  world, and passing it is a **programming error**, use a contract.
- If the value comes from **outside the program** (a user, a file, a
  network peer) and being bad is a normal event, return a `Result`.

The two layers fit together: validate the input and return a `Result`
once, at the boundary, and let everything inside rely on the contract:

```rust
use adars::pre;

#[derive(Debug, PartialEq)]
pub enum PortError {
    NotANumber,
    Zero,
}

/// Boundary: untrusted text. Bad input is expected, so it is an `Err`.
pub fn parse_port(s: &str) -> Result<u16, PortError> {
    let n: u16 = s.trim().parse().map_err(|_| PortError::NotANumber)?;
    if n == 0 {
        return Err(PortError::Zero);
    }
    Ok(n)
}

/// Inside: a zero port here is a bug in the caller, not a user mistake.
#[pre(port != 0, "port 0 is not connectable")]
pub fn connect(host: &str, port: u16) -> String {
    format!("{host}:{port}")
}

assert_eq!(parse_port("8080").map(|p| connect("localhost", p)), Ok("localhost:8080".to_string()));
assert_eq!(parse_port("0"), Err(PortError::Zero));
assert!(std::panic::catch_unwind(|| connect("localhost", 0)).is_err());
```

If `connect` returned a `Result` for port 0 too, every caller would write
a `match` for a case that, by construction, they have already ruled out.
If `parse_port` used a contract, a user typing a bad port would crash
the program.

Contracts do not replace Rust's types. When a value must be in a range,
prefer a [ranged type](ranged.md), which moves the check to the
boundary where the value is made and out of every function that takes
it.

## Pitfalls and limits

- **Contracts panic.** A broken contract is a bug, so it panics, with
  the normal unwinding behaviour. Do not catch the panic to drive control
  flow. Under `panic = "abort"` it ends the process.
- **Conditions must be pure.** They may be compiled out, and they may run
  more than once.
- **`result` and `old` are reserved in a `#[post]`.** An argument named
  `result` would be renamed along with the return value. Do not use these
  names for parameters of a function with a postcondition. A field access
  `.result` or a path `x::result` is left alone.
- **Postconditions cannot use moved arguments.** See the closure note above.
- **`old` needs `Clone`** and clones on every call.
- **Invariants run on `&self` methods.** Keep them cheap.
- **No contracts on bodiless functions** (trait method declarations,
  `extern` blocks).
- **`#[post]` is not supported on `async fn` or `const fn`.**
- **`#[invariant]` needs an inherent impl block.** It does not work on
  trait impls.
- **`pub(crate)` counts as `pub`** for the invariant check.
- **Panics, not proofs.** A run-time contract tells you about the inputs
  you ran. It is a very good test oracle, but it cannot show that no input
  fails. For that, use [Kani](kani.md).

## How this compares

These are brief orientations, not rankings. Each tool makes a different
trade.

- **`debug_assert!`** is in the standard library and is the right tool for
  a one-off check in the middle of a function. It has no notion of
  entry, exit, `old`, or a type-wide rule, so you write each check at each
  exit by hand. Contracts exist so the promise lives at the signature
  and covers all exits.
- **The `contracts` crate** offers `requires`, `ensures` and `invariant`
  attributes with run-time checks that can be selected for debug builds
  or tests, and it can attach contracts to traits. It is a run-time
  checking library. `adars` differs by following Ada's rules for type
  invariants (checked on exit from public methods, helpers exempt), and by
  being able to emit Kani function contracts from the same text.
- **Kani** is a model checker that can prove properties of Rust code for
  all inputs within bounds. `adars` with the `kani` feature feeds it your
  contracts. See [the next chapter](kani.md).
- **Prusti** and **Creusot** are deductive verifiers: they translate Rust
  into a logic and discharge the proof with solvers (Prusti through Viper,
  Creusot through Why3). They have richer specification languages, with
  quantifiers and ghost state, and they scale to unbounded loops and
  data structures, at the cost of writing more annotations and learning a
  specification language.
- **Verus** verifies Rust code with an SMT solver using its own syntax for
  specifications and proofs, with ghost code and proof functions inside
  the Rust source. It targets proofs about low-level systems code.
- **Flux** adds refinement types to Rust: a type such as an integer with
  a condition on its value, checked statically, which is similar to what
  [ranged types](ranged.md) do at run time.
- **MIRAI** is a static analyser for Rust's MIR that checks annotated
  assertions and preconditions.

`adars` aims at the middle: a plain library, zero dependencies, run-time
checks you can use today, and a path to proof for the properties a model
checker can handle. If you need a proof for an unbounded loop or a
recursive data structure, one of the deductive tools is the better fit.
The [Alternatives](alternatives.md) chapter sets out the wider picture.

## Cheat sheet

| You write | Meaning | Panic text |
|-----------|---------|------------|
| `#[pre(c)]` | `c` must hold on entry | ``precondition failed in `f`: c`` |
| `#[pre(c, "msg")]` | the same, with a message | ``precondition failed in `f`: c (msg)`` |
| `#[post(c)]` | `c` must hold on every exit | ``postcondition failed in `f`: c`` |
| `result` | the return value, inside `#[post]` | |
| `old(e)` | `e` as it was on entry, cloned, inside `#[post]` | |
| `#[invariant(c)]` | on an inherent `impl`: `c` over `self` holds on exit | ``type invariant of `T` violated on exit from `m`: c`` |
| `#[skip_invariant]` | opt a `pub` method out of the check | |
| `loop_invariant!(c)` | inside a loop: `c` holds each time it is reached | ``loop invariant failed in `f`: c`` |
| `#[loops]` + `loop_variant!(decreases m)` | `m` strictly decreases (or `increases`) between visits | ``loop variant failed in `f`: m did not strictly decrease`` |
| `assertion-policy-ignore` | feature: every contract compiles to nothing | |

Order on one function: all `#[pre]`, then `old` captures, then the body,
then the invariant check, then all `#[post]`.

Invariant checks: exit from `pub` methods that borrow `self`; the result
of `pub` functions returning `Self`, `Option<Self>`, `Result<Self, E>`.
Not checked: private functions, `const` and `async` methods, results that
borrow `self` mutably, `pub` methods that consume `self` and return
something else.
