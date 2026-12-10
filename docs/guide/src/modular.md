# Modular types

A modular type is an unsigned integer whose arithmetic wraps around a
modulus that you choose. `ModU8<24>` holds the hours 0 to 23, and
`22 + 5` is `3`, like a clock. The modulus does not have to be a power of
two, which is where Rust's standard `Wrapping` stops.

This chapter covers `ModU8`, `ModU16`, `ModU32` and `ModU64`. They differ
only in storage width: the modulus may be as large as `2^8`, `2^16`, `2^32`
and `2^64` respectively.

## The problem: clock arithmetic with the wrong tools

Wrapping arithmetic comes up in clocks, calendars, compass headings,
ring-buffer indexes, sequence numbers and modular cryptography. Plain Rust
gives you three ways to write it, and each has a trap.

Using `%` on a signed number does not give the mathematical modulus,
because Rust's `%` is a remainder and keeps the sign of the left operand:

```rust
// Five hours before 02:00 should be 21:00.
let hour: i32 = 2;
let back = (hour - 5) % 24;
assert_eq!(back, -3); // not 21

// Used as an index, -3 panics. Cast to usize, it becomes a huge number.
assert_eq!(back as usize, usize::MAX - 2);
```

Using `u8` with `%` fails the other way, because the sum is computed in the
narrow type before the `%` runs:

```rust
let hour: u8 = 22;
let step: u8 = 250;
// 22 + 250 = 272 does not fit a u8. In a release build it wraps at 256:
let wrapped = hour.wrapping_add(step) % 24;
assert_eq!(wrapped, 16); // the true answer is 272 % 24 = 8
```

Using `std::num::Wrapping` wraps correctly, but only at the width of the
integer, which is 256 for a `u8`, not 24:

```rust
use std::num::Wrapping;

let h = Wrapping(22u8) + Wrapping(5u8);
assert_eq!(h.0, 27); // there is no hour 27
```

A hand-written `Hour(u8)` newtype with `(a + b) % 24` fixes all three, once
you remember the casts, the negative case and the intermediate width, for
every modulus you need.

## The Ada idea

Ada has modular types: `type Hour is mod 24;`. Values are 0 to 23, and
`+`, `-` and `*` wrap around the modulus. Any modulus is allowed. Overflow
is not an error: wrapping is the defined meaning of the operators. Ada
also defines `not` on a modular type as `M - 1 - X`, a conversion
`T'Mod(X)` that reduces any integer into the type, and conversion without
`Mod`, which raises `Constraint_Error` if the value is not below the
modulus.

`adars` implements those rules on `ModU8<M>` and its siblings.

## Declaring a type

The parameter is the modulus. Use a type alias to name it:

```rust
use adars::{ModU8, ModU16};

type Hour = ModU8<24>;
type Minute = ModU8<60>;
type Heading = ModU16<360>;
type Byte = ModU8<256>;

assert_eq!(Hour::MODULUS, 24);
assert_eq!(Heading::MODULUS, 360);
assert_eq!(Byte::MODULUS, 256);
```

The modulus parameter is one size wider than the storage. `ModU8<M>` stores
a `u8`, but `M` is a `u16`, so `ModU8<256>` is valid and uses the whole
byte. In general the valid moduli are `1 ..= 2^bits`:

| Type | Storage | Modulus parameter | Valid `M` |
|------|---------|-------------------|-----------|
| `ModU8<M>` | `u8` | `u16` | `1 ..= 256` |
| `ModU16<M>` | `u16` | `u32` | `1 ..= 65536` |
| `ModU32<M>` | `u32` | `u64` | `1 ..= 4_294_967_296` |
| `ModU64<M>` | `u64` | `u128` | `1 ..= 18_446_744_073_709_551_616` |

`MODULUS` is a constant of the wide type. A modulus outside the valid range
is a compile error wherever the type is used. See [what is checked
when](#what-is-checked-when).

## Making values

### `new`: check, do not wrap

`new` takes the storage type and succeeds when the value is below the
modulus. Like Ada's plain conversion, it does not wrap: `Hour::new(24)` is an
error, not 0.

```rust
use adars::{ModU8, RangeError};

type Hour = ModU8<24>;

assert_eq!(Hour::new(23).unwrap(), 23);
assert_eq!(Hour::new(24), Err(RangeError { value: 24, min: 0, max: 23 }));
```

`TryFrom<u8>` is the same check, and `FromStr` parses the storage type and
then applies it:

```rust
use adars::{ModU8, ParseRangedError};

type Hour = ModU8<24>;

assert_eq!(Hour::try_from(7u8).unwrap(), 7);
assert_eq!("7".parse::<Hour>().unwrap(), 7);
assert!(matches!("24".parse::<Hour>(), Err(ParseRangedError::Range(_))));
assert!(matches!("x".parse::<Hour>(), Err(ParseRangedError::Int(_))));
```

### `modulo`: reduce any integer

`modulo` is Ada's `T'Mod`. It takes any `i128`, including negatives, and
returns the mathematical modulus, so the `(hour - 5) % 24` trap above goes
away:

```rust
use adars::ModU8;

type Hour = ModU8<24>;

assert_eq!(Hour::modulo(-1), 23);
assert_eq!(Hour::modulo(2 - 5), 21);
assert_eq!(Hour::modulo(1_000_000), (1_000_000 % 24) as u8);
```

`modulo` is a `const fn`. It is the right way to bring a counter or a
timestamp in from a wider integer type.

### `lit`: check at compile time

`lit` takes a constant and fails to compile when it is not below the
modulus:

```rust
use adars::ModU8;

type Hour = ModU8<24>;

const NOON: Hour = Hour::lit::<12>();
assert_eq!(NOON.get(), 12);
```

```rust,compile_fail
use adars::ModU8;

let h = ModU8::<24>::lit::<24>();
```

```text
error[E0080]: evaluation panicked: literal not below the modulus
```

### `ZERO`, `LAST` and `Default`

`ZERO` is 0 and `LAST` is `M - 1`. Unlike [ranged types](ranged.md),
modular types implement `Default`, because zero is always valid:

```rust
use adars::ModU8;

type Hour = ModU8<24>;

assert_eq!(Hour::default(), Hour::ZERO);
assert_eq!(Hour::LAST, 23);
```

### Getting the value out

`get` returns the storage integer, and `From<ModU8<M>> for u8` is
implemented:

```rust
use adars::ModU8;

let h = ModU8::<24>::lit::<7>();
let a: u8 = h.get();
let b: u8 = h.into();
assert_eq!(a, b);
```

## Arithmetic

`+`, `-` and `*` on two values of the same type return that type, reduced
modulo `M`. They never panic and never overflow, because they compute in
`u128` before reducing.

```rust
use adars::ModU8;

type Hour = ModU8<24>;

let late = Hour::lit::<22>();
assert_eq!(late + Hour::lit::<5>(), 3);       // wraps forward
assert_eq!(Hour::lit::<2>() - Hour::lit::<5>(), 21); // wraps backward
assert_eq!(Hour::lit::<7>() * Hour::lit::<7>(), 1);  // 49 mod 24
assert_eq!(-Hour::lit::<1>(), 23);            // 0 - 1
assert_eq!(-Hour::ZERO, 0);
```

The compound assignments `+=`, `-=` and `*=` exist too, and the result of
every operator is the modular type, so there is no step where the value is
unchecked:

```rust
use adars::ModU8;

type Hour = ModU8<24>;

let mut t = Hour::LAST;
t += Hour::lit::<1>();
assert_eq!(t, 0);
t -= Hour::lit::<1>();
assert_eq!(t, Hour::LAST);
t *= Hour::lit::<2>();
assert_eq!(t, 22); // 23 * 2 = 46 mod 24
```

There is no division, and no `%`. Division on a modulus is not generally
defined. For a prime modulus, multiply by the [inverse](#powers-and-inverses).

Both operands must have the same modulus. `ModU8<24>` and `ModU8<12>` are
different types:

```rust,compile_fail
use adars::ModU8;

let a = ModU8::<24>::lit::<5>();
let b = ModU8::<12>::lit::<5>();
let c = a + b;
```

```text
error[E0277]: cannot add `ModU8<12>` to `ModU8<24>`
```

### Mixing in a plain integer

The right operand may also be a storage integer. It is reduced modulo `M`
first, as `T'Mod` would, and then the operation runs. This works for `+`,
`-` and `*`, and for `+=` and `-=`:

```rust
use adars::ModU8;

type Hour = ModU8<24>;

let h = Hour::lit::<22>();
assert_eq!(h + 50, 0);   // 50 mod 24 = 2, then 22 + 2 = 24 = 0
assert_eq!(h - 23u8, 23);
assert_eq!(h * 2u8, 20); // 44 mod 24
```

Note what this does to a bad operand: `h + 50` is not an error and does not
mean 50 hours. It means 2. Only the storage type is accepted, so a `u16`
does not compile:

```rust,compile_fail
use adars::ModU8;

let h = ModU8::<24>::lit::<3>();
let g = h + 3u16;
```

```text
error[E0277]: cannot add `u16` to `ModU8<24>`
```

### `not` and bitwise operators

`!x` is Ada's `not` on a modular type: `M - 1 - x`. For a power-of-two
modulus this is the bitwise complement, and for other moduli it is the
reflection across the range:

```rust
use adars::ModU8;

assert_eq!(!ModU8::<24>::lit::<0>(), 23);
assert_eq!(!ModU8::<24>::lit::<5>(), 18);
assert_eq!(!ModU8::<256>::lit::<0b1010_0000>(), 0b0101_1111);
```

`&`, `|` and `^` operate on the bits of the stored values, then reduce
modulo `M`. For a power-of-two modulus this is the ordinary bitwise
operation. For others the reduction can change the answer:

```rust
use adars::ModU8;

type M10 = ModU8<10>;

let a = M10::lit::<9>(); // 0b1001
let b = M10::lit::<6>(); // 0b0110
assert_eq!(a & b, 0);
assert_eq!(a | b, 5);  // 0b1111 = 15, reduced mod 10
assert_eq!(a ^ b, 5);
```

There are no shift operators.

## Powers and inverses

`pow` raises a value to a `u32` exponent by square-and-multiply, reducing
at every step. It is a `const fn`, and it does not overflow, even for a
`ModU64` modulus near `2^64`:

```rust
use adars::{ModU8, ModU64};

type F7 = ModU8<7>;

assert_eq!(F7::lit::<3>().pow(6), 1); // Fermat's little theorem
assert_eq!(F7::lit::<3>().pow(0), 1);
assert_eq!(ModU8::<1>::ZERO.pow(0), 0); // everything is 0 mod 1

type P = ModU64<1_000_000_007>;
assert_eq!(P::lit::<2>().pow(10), 1024);
assert_eq!(P::lit::<2>().pow(1_000_000_006), 1);
```

`inverse` returns the multiplicative inverse, if there is one. It uses the
extended Euclidean algorithm, so it works for any modulus, not only primes.
The inverse exists exactly when the value is coprime with `M`:

```rust
use adars::ModU8;

type F7 = ModU8<7>;
for x in 1..7u8 {
    let x = F7::new(x).unwrap();
    assert_eq!(x * x.inverse().unwrap(), 1);
}
assert_eq!(F7::ZERO.inverse(), None);

type M12 = ModU8<12>;
assert_eq!(M12::lit::<4>().inverse(), None);     // gcd(4, 12) = 4
assert_eq!(M12::lit::<5>().inverse(), Some(M12::lit::<5>())); // 5 * 5 = 25 = 1
```

So "division" by `d` is `x * d.inverse()?`. For a prime modulus every
non-zero `d` has an inverse.

## Comparison and ordering

A modular type is `Eq`, `Ord` and `Hash`, and the order is the order of the
stored integers: `Hour::lit::<23>() > Hour::lit::<0>()`. That is the order
of the representation, not "which hour is later". On a clock, comparing is
not meaningful, so compute a difference with `-` instead (see the sequence
number pattern).

`==` against a storage integer works with the modular value on the left
(`h == 5`). There is no `<` against a bare integer.

```rust
use adars::ModU8;

let h = ModU8::<24>::lit::<5>();
assert!(h == 5);
assert!(ModU8::<24>::lit::<23>() > ModU8::<24>::ZERO);
```

## Formatting

`Display` prints the stored integer with the usual flags, and `Debug`
includes the type and the modulus:

```rust
use adars::ModU8;

let h = ModU8::<24>::lit::<7>();
assert_eq!(h.to_string(), "7");
assert_eq!(format!("{h:03}"), "007");
assert_eq!(format!("{h:?}"), "ModU8<24>(7)");
```

## Modular types are discrete and bit-packable

A modular type is [`Discrete`](discrete.md), with `COUNT` equal to the
modulus. It can index a `DArray` and iterate. `succ` does not wrap, unlike
`+ 1`:

```rust
use adars::{DArray, Discrete, ModU8};

type Hour = ModU8<24>;

assert_eq!(Hour::COUNT, 24);
assert_eq!(Hour::range().count(), 24);
assert_eq!(Hour::LAST.succ(), None);  // succ stops at the end
assert_eq!(Hour::LAST + 1, 0);        // arithmetic wraps

let mut visits: DArray<Hour, u32, 24> = DArray::default();
visits[Hour::lit::<9>()] += 1;
assert_eq!(visits.iter().map(|(_, n)| n).sum::<u32>(), 1);
```

It is also a [`BitField`](layout.md) of `bits_for(M - 1)` bits, and decoding
a pattern at or above the modulus fails:

```rust
use adars::{BitField, ModU8};

assert_eq!(ModU8::<24>::BITS, 5);
assert_eq!(ModU8::<24>::from_raw(23), Some(ModU8::<24>::LAST));
assert_eq!(ModU8::<24>::from_raw(24), None);
assert_eq!(ModU8::<256>::BITS, 8);
```

## What is checked when

| Situation | When | How it fails |
|-----------|------|--------------|
| `ModU8::<0>` or `ModU8::<1000>` used anywhere | compile time | build error E0080, "modulus must be in 1 ..= 2^bits" |
| `Hour::lit::<24>()` | compile time | build error E0080, "literal not below the modulus" |
| Two different moduli in one expression | compile time | trait-bound error |
| `Hour::new(24)`, `try_from`, `parse` | run time | `Err(RangeError)` or `Err(ParseRangedError)` |
| `+ - *`, unary `-`, `!`, `&`, `\|`, `^`, `pow` | never | wraps; cannot overflow or panic |
| `modulo(x)` | never | reduces any `i128` |

An invalid modulus fails to compile as soon as any item of the type is used,
including `Default`, `ZERO` and `lit`:

```rust,compile_fail
let _ = adars::ModU8::<0>::ZERO;
```

```text
error[E0080]: evaluation panicked: modulus must be in 1 ..= 2^bits
```

```rust,compile_fail
let h = adars::ModU8::<1000>::lit::<5>(); // 1000 does not fit a byte
```

## Representation and cost

- `#[repr(transparent)]` over the storage integer: `ModU8<24>` is one byte,
  `ModU64<M>` is eight.
- No allocation, no dependencies, no `unsafe`, `no_std`.
- Reduction is one `%` by a constant, which the compiler turns into
  multiplication and shifts. For power-of-two moduli it becomes a mask.
- The operators widen to `u128` before reducing. That makes `ModU64`
  multiplication a 128-bit multiply and a 128-bit remainder, so it is
  slower than a 32-bit modular multiply. Use the narrowest type that holds
  your modulus.
- `new`, `modulo`, `lit`, `pow`, `inverse` and `get` are `const fn`. The
  operators are not `const`.

## Patterns

### A clock

Hours, minutes and weekdays wrap naturally. `modulo` brings in an arbitrary
offset, including a negative one:

```rust
use adars::ModU8;

type Hour = ModU8<24>;

/// The hour `delta` hours after `from`, for any signed offset.
fn shift(from: Hour, delta: i32) -> Hour {
    from + Hour::modulo(delta as i128)
}

let h = Hour::lit::<2>();
assert_eq!(shift(h, 25), 3);
assert_eq!(shift(h, -5), 21);
assert_eq!(shift(h, -48), 2);
```

### A ring buffer without index arithmetic

When the modulus is the buffer length, the index can only be in bounds, and
`+ 1` wraps for you. A `DArray` indexed by the same type needs no cast:

```rust
use adars::{DArray, ModU8};

type Slot = ModU8<8>;

struct Ring {
    data: DArray<Slot, i32, 8>,
    head: Slot,
    len: usize,
}

impl Ring {
    fn new() -> Self {
        Ring { data: DArray::filled(0), head: Slot::ZERO, len: 0 }
    }

    /// Overwrites the oldest value when full.
    fn push(&mut self, v: i32) {
        self.data[self.head] = v;
        self.head += Slot::lit::<1>();
        self.len = (self.len + 1).min(8);
    }

    /// The `n`th most recent value, 0 being the newest.
    fn recent(&self, n: u8) -> Option<i32> {
        ((n as usize) < self.len).then(|| self.data[self.head - Slot::lit::<1>() - Slot::modulo(n as i128)])
    }
}

let mut ring = Ring::new();
for v in 1..=10 {
    ring.push(v);
}
assert_eq!(ring.recent(0), Some(10));
assert_eq!(ring.recent(7), Some(3)); // 1 and 2 were overwritten
assert_eq!(ring.recent(8), None);
```

### Sequence numbers that wrap

Network protocols number packets with a fixed-width counter that wraps. To
tell which of two numbers is newer, take the difference and look at which
half of the circle it falls in. The subtraction wraps, so there is no case
analysis at the wrap point:

```rust
use adars::ModU16;

type Seq = ModU16<65536>;

/// True if `a` was sent after `b`, assuming they are less than half the
/// range apart.
fn is_newer(a: Seq, b: Seq) -> bool {
    let d = (a - b).get();
    d != 0 && d < 0x8000
}

let before_wrap = Seq::LAST;
let after_wrap = before_wrap + Seq::lit::<2>();
assert_eq!(after_wrap, 1);
assert!(is_newer(after_wrap, before_wrap));
assert!(!is_newer(before_wrap, after_wrap));
assert!(!is_newer(before_wrap, before_wrap));
```

Comparing with `>` would say the opposite across the wrap, since the `Ord`
of a modular type is the order of the stored integers.

### Compass headings

Headings add and subtract naturally. The shortest turn between two
headings uses the difference and the same half-circle idea:

```rust
use adars::ModU16;

type Heading = ModU16<360>;

/// The signed shortest turn from `from` to `to`, in degrees.
fn turn(from: Heading, to: Heading) -> i32 {
    let d = (to - from).get() as i32;
    if d > 180 { d - 360 } else { d }
}

assert_eq!(turn(Heading::lit::<350>(), Heading::lit::<10>()), 20);
assert_eq!(turn(Heading::lit::<10>(), Heading::lit::<350>()), -20);
assert_eq!(Heading::lit::<350>() + Heading::lit::<20>(), 10);
```

### Modular arithmetic over a prime

Competitive-programming and cryptography code lives in `Z/pZ`. A `ModU64`
over a prime gives you the operators and `inverse`, and `pow` takes care of
big exponents without overflow. Here is a binomial coefficient:

```rust
use adars::ModU64;

type Z = ModU64<1_000_000_007>;

fn factorial(n: u32) -> Z {
    (1..=n).fold(Z::lit::<1>(), |acc, k| acc * Z::modulo(k as i128))
}

/// n choose k, modulo the prime.
fn choose(n: u32, k: u32) -> Z {
    factorial(n) * (factorial(k) * factorial(n - k)).inverse().unwrap()
}

assert_eq!(choose(10, 3), 120);
assert_eq!(choose(1000, 500).get(), 159_835_829);
```

The inverse exists because 1_000_000_007 is prime and no factorial in range
is divisible by it.

## Pitfalls and limits

- **Wrapping is silent.** That is the definition of a modular type, but it
  means a counter that should have been an error becomes a wrong value. Use a
  [ranged](ranged.md) type when overflow is a bug.
- **`h + 50` means `h + (50 mod 24)`.** A plain integer operand is reduced,
  never rejected. `new` is the only operation that refuses a value.
- **`Ord` is the order of the integers.** `23 > 0` on an hour is true and
  rarely what you mean. Subtract instead.
- **Only the storage type mixes in.** `h + 3u16` does not compile. Use
  `modulo` to convert a wider integer.
- **Same modulus only.** `ModU8<24>` and `ModU8<12>` do not combine. There
  is no widening or narrowing conversion between moduli.
- **No division, no `%`.** Divide with `inverse`. `Sum` and `Product` wrap
  like `+` and `*`: `hours.iter().sum::<Hour>()`.
- **`pow` takes a `u32` exponent.** For larger exponents reduce the exponent
  first, using the group order for a prime modulus.
- **`inverse` is `None` for non-units.** `0` and any value sharing a factor
  with `M` has no inverse. For `ModU8<1>` the only value is 0, and it is
  its own inverse.
- **The modulus parameter is the wide type.** `ModU8::<256>` is valid, but
  `MODULUS` is a `u16`, so write `Hour::MODULUS as usize` when you need a
  length.
- **`Discrete::COUNT` is a `usize`.** A `ModU64` modulus larger than
  `usize::MAX` fails to compile when `COUNT` is used.
- **The operators are not `const`.** `pow`, `modulo`, `new` and `lit` are.

## Compared with other crates

| Crate | Approach | Difference from `adars` |
|-------|----------|--------------------------|
| `std::num::Wrapping` | Wraps at the width of the integer | Power-of-two moduli only. `Wrapping<u8>` wraps at 256, never at 24 |
| [`num-modular`](https://crates.io/crates/num-modular) | Modular arithmetic utilities and reducers over integer types, including modular inverse and exponentiation | A toolbox of reduction strategies, and the modulus is typically a runtime value you carry along. `adars` fixes the modulus in the type, so values of different moduli cannot mix and the operators are the ordinary ones |
| Hand-written `(a + b) % m` | Works if you remember the width and the signs | Every use repeats the care that the type does once |

Check each crate's documentation for the exact API and for runtime
modulus support. In `adars` the modulus is a compile-time constant. If
your modulus is known only at run time (an RSA modulus read from a key,
say), you need a library with runtime moduli.

## Cheat sheet

| Task | Code |
|------|------|
| Declare | `type Hour = ModU8<24>;` |
| Checked at compile time | `Hour::lit::<12>()` |
| Check, do not wrap | `Hour::new(n)`, `Hour::try_from(n)`, `"7".parse::<Hour>()` |
| Reduce (Ada `T'Mod`) | `Hour::modulo(x)` for any `i128` |
| Zero, last, modulus | `Hour::ZERO`, `Hour::LAST`, `Hour::MODULUS` |
| Default | zero |
| Value out | `h.get()`, `u8::from(h)`, `h.into()` |
| Add, subtract, multiply | `a + b`, `a - b`, `a * b`, and `+=`, `-=`, `*=` |
| With a storage integer | `a + 5u8`, `a - 5u8`, `a * 5u8` (reduced first) |
| Negate | `-a` |
| Ada `not` | `!a` is `M - 1 - a` |
| Bitwise | `a & b`, `a \| b`, `a ^ b`, reduced mod `M` |
| Power | `a.pow(e)` with a `u32` exponent |
| Inverse | `a.inverse()`: `Option<Self>` |
| Compare | `==`, `<`, `Ord`, `Hash`, `h == 5` |
| Number of values | `Hour::COUNT` (via `Discrete`) |
| Index an array | `DArray<Hour, T, 24>` |
| Bits | `Hour::BITS`, `to_raw`, `from_raw` (via `BitField`) |
| Format | `{}` prints the integer, `{:?}` prints `ModU8<24>(7)` |
