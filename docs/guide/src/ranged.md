# Ranged integers

A ranged integer is an integer that carries its legal range in its type.
`RangedU8<1, 12>` is a `u8` that is always between 1 and 12. You cannot
build one outside that range, and the range is part of what the function
signatures say.

This chapter covers the ten types `RangedI8`, `RangedI16`, `RangedI32`,
`RangedI64`, `RangedIsize`, `RangedU8`, `RangedU16`, `RangedU32`,
`RangedU64` and `RangedUsize`. They all work the same way. The examples use
`RangedU8`, `RangedI32` and `RangedUsize`.

## The problem: a number that means something narrower

Most integers in a program have a legal range that is smaller than their
type. A percentage is 0 to 100, a month is 1 to 12, a TCP port is 1 to
65535, a chess square is 0 to 7. Rust gives you `u8`, which allows 0 to 255,
and nothing in the type says which of those values make sense.

Here is a discount calculation that compiles, runs and is wrong:

```rust
fn discounted(price_cents: i64, percent: u8) -> i64 {
    price_cents - price_cents * percent as i64 / 100
}

// The caller adds two discounts: a 60% sale and a 50% coupon.
let sale: u8 = 60;
let coupon: u8 = 50;
let total_percent = sale + coupon; // 110, fits in a u8

// We pay the customer 10 cents for taking the item.
assert_eq!(discounted(100, total_percent), -10);
```

Nothing failed. The value 110 is a perfectly good `u8`, and the function
trusted its caller. The bug shows up later as a negative invoice, far from
the addition that caused it.

The usual fixes each fall short:

- **An `assert!` at the top of the function** catches this one function. The
  next function that takes a percentage needs its own assert, and the
  signature still says `u8`, so a reader cannot tell what is legal.
- **A hand-written newtype** (`struct Percent(u8)` with a checking
  constructor) works, but you write it again for every range, along with its
  errors, parsing, formatting and comparisons.
- **An enum** works for 12 months. It does not work for 65535 ports.

## The Ada idea

Ada lets you declare `type Percent is range 0 .. 100;`. This is a new
integer type, not a `u8`. Every value of it is between 0 and 100, and the
language checks that. A value that would leave the range raises
`Constraint_Error`, Ada's exception for a failed range check.

Ada's rule for arithmetic is the part to remember. Arithmetic happens in the
underlying type, and the range is checked when the result is stored back
into the constrained type. The addition `90 + 20` is allowed to produce 110
as an intermediate result. Storing 110 in a `Percent` is the error.

`adars` copies both ideas. The range is two const generic parameters, and
the check happens at the boundary where a plain integer becomes a ranged
one.

## Declaring a type

Declare a type with a type alias. The two parameters are the inclusive
minimum and maximum:

```rust
use adars::{RangedI32, RangedU8};

type Percent = RangedU8<0, 100>;
type Month = RangedU8<1, 12>;
type Celsius = RangedI32<-273, 10_000>;

assert_eq!(Percent::FIRST.get(), 0);
assert_eq!(Percent::LAST.get(), 100);
assert_eq!(Celsius::FIRST.get(), -273);
```

The alias is the whole declaration. `Percent` and `Month` are different
types because their parameters differ. If you want two types with the same
range that cannot be mixed up, use a [distinct type](distinct.md).

Each type is `#[repr(transparent)]` over its base integer, so
`RangedU8<1, 12>` is one byte and `RangedU16<0, 999>` is two. There is no
allocation and no stored range: the bounds exist only in the type.

```rust
use adars::{RangedU16, RangedU8};

assert_eq!(size_of::<RangedU8<1, 12>>(), 1);
assert_eq!(size_of::<RangedU16<0, 999>>(), 2);
assert_eq!(size_of::<Option<RangedU8<1, 12>>>(), 2); // no niche optimisation
```

An empty range, where `MIN > MAX`, is a compile error wherever the type is
used. See [what is checked when](#what-is-checked-when).

## Making values

There are four ways to get a ranged value from an integer. They differ in
when the check happens and what it does on failure.

### `new`: check at run time

`new` returns a `Result`. It is a `const fn`, so it works in constants and
statics too.

```rust
use adars::{RangeError, RangedU8};

type Percent = RangedU8<0, 100>;

let ok = Percent::new(40).unwrap();
assert_eq!(ok.get(), 40);

let err = Percent::new(101).unwrap_err();
assert_eq!(err, RangeError { value: 101, min: 0, max: 100 });
assert_eq!(err.to_string(), "value 101 not in range 0 ..= 100");
```

`TryFrom<u8>` does the same thing, so `?` and `.try_into()` work:

```rust
use adars::{RangeError, RangedU8};

type Percent = RangedU8<0, 100>;

fn parse_percent(raw: u8) -> Result<Percent, RangeError> {
    let p: Percent = raw.try_into()?;
    Ok(p)
}

assert!(parse_percent(100).is_ok());
assert!(parse_percent(101).is_err());
assert_eq!(Percent::try_from(7).unwrap(), 7);
```

### `lit`: check at compile time

For a value you write in the source, `lit` moves the check to the compiler.
The value is a const generic argument, so there is nothing to unwrap:

```rust
use adars::RangedU8;

type Month = RangedU8<1, 12>;

const JANUARY: Month = Month::lit::<1>();
let dec = Month::lit::<12>();
assert_eq!(dec.get() - JANUARY.get(), 11);
```

An out-of-range literal does not compile:

```rust,compile_fail
use adars::RangedU8;

type Month = RangedU8<1, 12>;
let thirteen = Month::lit::<13>();
```

```text
error[E0080]: evaluation panicked: literal out of range
```

`lit` only takes a constant. For a value that is known only at run time, use
`new`.

### `clamp`: saturate into the range

`clamp` never fails. A value below the minimum becomes the minimum, and a
value above the maximum becomes the maximum:

```rust
use adars::RangedI32;

type Temp = RangedI32<-40, 60>;

assert_eq!(Temp::clamp(25), 25);
assert_eq!(Temp::clamp(200), Temp::LAST);
assert_eq!(Temp::clamp(i32::MIN), Temp::FIRST);
```

Use it where saturation is the right answer, such as a slider position or a
sensor reading that is allowed to peg at its limits. Do not use it to hide
bad input, because it throws away the information that the input was bad.

### `FromStr`: parse and check

Ranged types implement `FromStr`, so `"42".parse::<Percent>()` works. It
parses the base integer first, then checks the range. The error is a
`ParseRangedError`, covered [below](#errors).

```rust
use adars::{ParseRangedError, RangedI32};

type Temp = RangedI32<-40, 60>;

assert_eq!("55".parse::<Temp>().unwrap(), 55);
assert!(matches!("99".parse::<Temp>(), Err(ParseRangedError::Range(_))));
assert!(matches!("warm".parse::<Temp>(), Err(ParseRangedError::Int(_))));
```

### The constants and predicates

`FIRST` and `LAST` are the bounds as ranged values (Ada's `T'First` and
`T'Last`). `contains` asks whether a base value is in range without making
a value (Ada's `X in T`). Both are `const`:

```rust
use adars::RangedU8;

type Month = RangedU8<1, 12>;

assert_eq!(Month::FIRST, 1);
assert_eq!(Month::LAST, 12);
assert!(Month::contains(7));
assert!(!Month::contains(0));
```

### There is no `Default`

Ranged types do not implement `Default`. Zero may be outside the range
(`Month` has no zero), and Ada does not invent an initial value for a
scalar either. Pick a value on purpose with `FIRST`, `LAST` or `lit`:

```rust,compile_fail
use adars::RangedU8;

type Month = RangedU8<1, 12>;
let m = Month::default();
```

```text
error[E0599]: no associated function or constant named `default` found for struct `RangedU8<MIN, MAX>`
```

The consequence is that a struct holding a ranged field cannot
`#[derive(Default)]`. Write the `Default` impl by hand and choose the value.

## Getting the value out

`get` returns the base integer. `From<RangedU8<..>> for u8` is implemented,
so `.into()` works as well:

```rust
use adars::RangedU8;

type Percent = RangedU8<0, 100>;

let p = Percent::lit::<42>();
let a: u8 = p.get();
let b: u8 = p.into();
assert_eq!(a, b);
```

The conversion out is infallible, because every ranged value is a valid
base value. The conversion in always goes through a check.

## The arithmetic model

This is the part that differs most from what you might expect. For `+`, `-`,
`*`, `/` and `%`, the result of an operator on ranged values is the plain
base type. It is not a ranged type, and nothing is checked at that point.

```rust
use adars::RangedU8;

type Percent = RangedU8<0, 100>;

let a = Percent::lit::<90>();
let b = Percent::lit::<20>();

let sum: u8 = a + b;           // a plain u8
assert_eq!(sum, 110);
assert!(Percent::new(sum).is_err()); // the check happens here, on the way back in
```

So the range check sits exactly where a number becomes a `Percent` again,
which is where Ada puts it. Arithmetic in between can use the whole width of
the base type.

The operators take these operand shapes, where `T` is the base integer:

| Expression | Result |
|------------|--------|
| `ranged op ranged` (any two ranges of the same base) | `T` |
| `ranged op T` | `T` |
| `T op ranged` (same range as the right operand) | `T` |

Because the left and right ranges are independent, operands with different
ranges mix freely. That is deliberate: `Percent * RangedU8<0, 10>` is
meaningful, and the result belongs to neither type.

```rust
use adars::RangedU8;

let pct = RangedU8::<0, 100>::lit::<90>();
let digit = RangedU8::<0, 10>::lit::<2>();

assert_eq!(pct * digit, 180u8);
assert_eq!(pct / digit, 45u8);
assert_eq!(pct % RangedU8::<0, 100>::lit::<7>(), 6u8);
assert_eq!(pct + 5, 95u8);
assert_eq!(5 + pct, 95u8);
```

Since the result is a bare `u8`, assigning it to a `Percent` is a type
error. This is the guard rail that stops you from skipping the check:

```rust,compile_fail
use adars::RangedU8;

type Percent = RangedU8<0, 100>;

let a = Percent::lit::<50>();
let b = Percent::lit::<60>();
let total: Percent = a + b;
```

```text
error[E0308]: mismatched types
  expected struct `RangedU8<0, 100>`, found `u8`
```

Because the operators work on the base type, ordinary base-type rules
apply. A `u8` addition that exceeds 255 panics in a debug build and wraps in
a release build unless overflow checks are on, and `a / zero` panics with
"attempt to divide by zero". If you need arithmetic that cannot overflow the
base, use the checked methods below.

### Checked operations

`checked_add`, `checked_sub` and `checked_mul` take a base integer and return
`Result<Self, RangeError>`. They compute in `i128`, so they cannot overflow
the base type, and the error reports the exact true result.

```rust
use adars::RangedU64;

type Temp = adars::RangedI32<-40, 60>;

let t = Temp::lit::<50>();
assert_eq!(t.checked_add(10).unwrap(), 60);
assert!(t.checked_add(11).is_err());
assert_eq!(t.checked_sub(90).unwrap(), Temp::FIRST);

// Even at the edge of u64, the arithmetic is exact.
let big = RangedU64::<0, { u64::MAX }>::LAST;
let err = big.checked_add(1).unwrap_err();
assert_eq!(err.value, u64::MAX as i128 + 1);
```

A 64-bit product can exceed `i128`. In that case `checked_mul` saturates the
reported `value` at `i128::MAX` or `i128::MIN`, and the result is still an
error, because nothing outside the range is returned.

`checked_div`, `checked_rem` and `checked_neg` complete the set. Division
truncates toward zero and remainder takes the sign of `self`, as for plain
integers; dividing by zero panics, as it does for integers.

```rust
type Pct = adars::RangedU8<10, 100>;

let p = Pct::lit::<90>();
assert_eq!(p.checked_div(3).unwrap(), 30);
assert_eq!(p.checked_div(10).unwrap_err().value, 9); // below 10
assert_eq!(p.checked_rem(7).unwrap_err().value, 6);

type Offset = adars::RangedI8<-10, 5>;
assert_eq!(Offset::lit::<-5>().checked_neg().unwrap(), 5);
assert!(Offset::lit::<-10>().checked_neg().is_err()); // 10 > 5
```

### Closed arithmetic on distinct ranged types

The base-type rule is for bare ranged types. If you wrap a ranged type in
[`distinct!`](distinct.md), `+`, `-`, `*` and unary `-` stay in the type and
check the range, panicking at the caller's line if the result leaves it:

```rust,should_panic
use adars::{distinct, RangedI8};

distinct! { pub type Floor is new RangedI8<-2, 10>; }

let top = Floor(RangedI8::lit::<10>());
let _ = top + Floor(RangedI8::lit::<1>());
```

```text
range check failed: value 11 not in range -2 ..= 10
```

The ranged types implement the `ClosedAdd`, `ClosedMul` and `ClosedNeg`
traits that make this work. You will not normally call them directly. See
[Distinct types](distinct.md) for the full story.

## Conversions between ranges

Two methods move a value between ranges of the same base type. Ada calls
this a subtype conversion.

`widen` goes to a range that contains the source range. It cannot fail, and
the compiler checks the containment:

```rust
use adars::RangedU8;

let p = RangedU8::<0, 100>::lit::<42>();
let wide: RangedU8<0, 255> = p.widen();
assert_eq!(wide, 42);
```

Widening to a range that does not contain the source does not compile:

```rust,compile_fail
use adars::RangedU8;

let p = RangedU8::<0, 100>::lit::<5>();
let narrow: RangedU8<0, 10> = p.widen();
```

```text
error[E0080]: evaluation panicked: widen: target range must contain the source range
```

`convert` goes to any range and checks the value at run time:

```rust
use adars::RangedU8;

let p = RangedU8::<0, 100>::lit::<42>();
assert_eq!(p.convert::<0, 50>().unwrap(), 42);
assert!(p.convert::<0, 10>().is_err());
```

Conversion between different base types (`RangedU8` to `RangedU16`, say) has
no dedicated method. Go through the base integer: `RangedU16::<0, 100>::new(p.get().into())`.

## Comparing and ordering

Two ranged values of the same type compare as the integers they hold, and
the type is `Ord` and `Hash`, so it works as a `BTreeMap` key or in a
`HashSet`. You can also compare directly against a base integer with
`==`, `<`, `>` and the rest, with the ranged value on the left:

```rust
use adars::RangedU8;

type Percent = RangedU8<0, 100>;

let p = Percent::lit::<50>();
assert!(p == 50);
assert!(p > 10 && p < 51);
assert!(Percent::lit::<10>() < p);
```

Two ranged values with different ranges are different types and cannot be
compared with each other. Convert one with `widen` or `convert`, or compare
their `get()` values.

```rust,compile_fail
use adars::RangedU8;

let a = RangedU8::<0, 100>::lit::<5>();
let b = RangedU8::<0, 50>::lit::<5>();
let same = a == b;
```

```text
error[E0277]: can't compare `RangedU8<0, 100>` with `RangedU8<0, 50>`
```

The comparison against a base integer is one way round. `50 == p` does not
compile; write `p == 50`.

## Formatting and debugging

`Display` prints the base integer and passes formatting flags through, so
width, fill and sign work as for integers. `Debug` includes the type
parameters:

```rust
use adars::RangedI32;

type Temp = RangedI32<-40, 60>;

let t = Temp::lit::<-7>();
assert_eq!(t.to_string(), "-7");
assert_eq!(format!("{t:>4}"), "  -7");
assert_eq!(format!("{t:?}"), "RangedI32<-40, 60>(-7)");
```

Only `Display` is implemented among the formatting traits. `{:x}` and
`{:b}` do not work on a ranged value. Call `.get()` first.

## Ranged types are discrete

Every ranged type implements [`Discrete`](discrete.md), so it has `COUNT`,
`first`, `last`, `succ`, `pred`, `range` and `to`, and it can index a
`DArray`. `succ` and `pred` return `None` at the ends of the range instead
of wrapping or panicking.

```rust
use adars::{DArray, Discrete, RangedU8};

type Month = RangedU8<1, 12>;

assert_eq!(Month::COUNT, 12);
assert_eq!(Month::first(), 1);
assert_eq!(Month::last().succ(), None);
assert_eq!(Month::lit::<3>().pred(), Some(Month::lit::<2>()));
assert_eq!(Month::range().count(), 12);

let mut spend: DArray<Month, u32, 12> = DArray::filled(0);
for m in Month::lit::<1>().to(Month::lit::<3>()) {
    spend[m] += 100;
}
assert_eq!(spend[Month::lit::<2>()], 100);
assert_eq!(spend[Month::lit::<4>()], 0);
```

`Discrete::COUNT` is a `usize`. A range with more values than that, such as
`RangedI64<{ i64::MIN }, { i64::MAX }>` on a 32-bit target, fails to compile
when `COUNT` is used.

## Ranged types are bit fields

All the signed and unsigned ranged types except `RangedIsize` and
`RangedUsize` implement `BitField`, which is what `#[layout]` uses to pack
fields into a register or a wire format. The field takes as few bits as the
range needs, and decoding a bit pattern outside the range fails instead of
producing an invalid value:

```rust
use adars::{BitField, RangedI8, RangedU8};

type Month = RangedU8<1, 12>;
type Temp = RangedI8<-40, 60>;

assert_eq!(Month::BITS, 4);
assert_eq!(Month::from_raw(0), None);   // 0 is not a month
assert_eq!(Month::from_raw(13), None);
assert_eq!(Month::from_raw(5), Some(Month::lit::<5>()));

assert_eq!(Temp::BITS, 7);              // two's complement, 7 bits cover -64 ..= 63
assert_eq!(Temp::lit::<-1>().to_raw(), 0b111_1111);
assert_eq!(Temp::from_raw(0b111_1111), Some(Temp::lit::<-1>()));
```

See [Memory layout](layout.md) for how to build a whole register from
fields like these.

## What is checked when

| Situation | When | How it fails |
|-----------|------|--------------|
| `Month::lit::<13>()` | compile time | build error E0080, "literal out of range" |
| `RangedU8::<10, 5>` used anywhere | compile time | build error E0080, "empty range: MIN must be <= MAX" |
| `widen` to a range that does not contain the source | compile time | build error E0080 |
| `Month::new(13)`, `try_from`, `convert`, `checked_*` | run time | `Err(RangeError)` |
| `"13".parse::<Month>()` | run time | `Err(ParseRangedError)` |
| `+ - * / %` operators on bare ranged values | never for the range | the result is a base integer; base-type overflow rules apply |
| `+ - * -` on a [distinct](distinct.md) ranged type | run time | panic `range check failed: value V not in range MIN ..= MAX` |
| `clamp` | never | saturates |

The empty-range check fires when you name any constant or function of the
type, including `new`, `lit`, `FIRST`, `LAST` and `clamp`:

```rust,compile_fail
use adars::RangedU8;

let x = RangedU8::<10, 5>::new(7);
```

```text
error[E0080]: evaluation panicked: empty range: MIN must be <= MAX
```

Merely writing the type in a signature is not enough to trigger it, because
Rust evaluates the check when it generates code for a use.

## Representation and cost

- `#[repr(transparent)]` over the base integer. The size and alignment are
  the base type's.
- No allocation, no dependencies, no `unsafe`, and `no_std`.
- The bounds are const generics, so `new` is a compare against two
  constants, and the optimizer removes it when the value is known.
- `get`, `clamp`, `contains`, `widen`, `convert` and `new` are `const fn`.
  `checked_add`, `checked_sub` and `checked_mul` are not `const`.
- There is no niche: `Option<RangedU8<1, 12>>` is two bytes, not one.
- `Copy`, `Clone`, `PartialEq`, `Eq`, `PartialOrd`, `Ord` and `Hash` are
  derived, so a ranged value is as cheap to pass around as its base.

## Patterns

### Validate at the boundary, trust inside

Parse untrusted text into ranged types once, at the edge of the program.
After that, functions take `Port` or `Percent` and never re-check.

```rust
use adars::{ParseRangedError, RangedU16, RangedU8};

type Port = RangedU16<1, 65535>;
type Workers = RangedU8<1, 64>;

#[derive(Debug)]
struct Config {
    port: Port,
    workers: Workers,
}

fn parse_config(port: &str, workers: &str) -> Result<Config, ParseRangedError> {
    Ok(Config {
        port: port.parse()?,
        workers: workers.parse()?,
    })
}

// Every function past this point can rely on the ranges.
fn thread_stack_kib(cfg: &Config) -> u32 {
    // Safe to divide: Workers cannot be zero.
    1024 / cfg.workers.get() as u32
}

let cfg = parse_config("8080", "4").unwrap();
assert_eq!(thread_stack_kib(&cfg), 256);

let err = parse_config("0", "4").unwrap_err();
assert_eq!(err.to_string(), "value 0 not in range 1 ..= 65535");
assert!(parse_config("8080", "0").is_err());
assert!(parse_config("99999", "4").is_err());
```

Note the last case: `"99999"` does not fit a `u16`, so the error is the
base parse error (`ParseRangedError::Int`), not a range error.

### Protocol fields

A field that occupies a few bits of a byte has a legal range that is not a
power of two. `from_raw` rejects the unused codes, and the type then carries
the guarantee through the rest of the decoder:

```rust
use adars::{BitField, RangedU8};

type Month = RangedU8<1, 12>;
type Day = RangedU8<1, 31>;

/// Decode a packed date: month in bits 5..=8, day in bits 0..=4 of a u16.
fn decode(raw: u16) -> Option<(Month, Day)> {
    let day = Day::from_raw((raw & 0x1F) as u64)?;
    let month = Month::from_raw(((raw >> 5) & 0xF) as u64)?;
    Some((month, day))
}

let (m, d) = decode((3 << 5) | 17).unwrap();
assert_eq!((m.get(), d.get()), (3, 17));
assert_eq!(decode(0), None);              // month 0 and day 0
assert_eq!(decode((14 << 5) | 1), None);  // month 14
```

When a whole register has several such fields, use `#[layout]` instead of
shifting by hand. See [Memory layout](layout.md).

### Indices that cannot be out of bounds

`RangedUsize<0, 7>` is a position on an 8-wide board. A function that takes
it has a precondition that the type states and that callers must have
discharged to construct the value:

```rust
use adars::RangedUsize;

type Col = RangedUsize<0, 7>;

fn column_total(board: &[[u32; 8]; 8], col: Col) -> u32 {
    board.iter().map(|row| row[col.get()]).sum()
}

let mut board = [[0u32; 8]; 8];
board[2][5] = 7;
board[6][5] = 3;
assert_eq!(column_total(&board, Col::lit::<5>()), 10);
assert!(Col::new(8).is_err());
```

For an array whose length matches the range exactly, a `DArray` removes the
`.get()` and gives you the index type back when you iterate. See
[Discrete types](discrete.md).

### Sensor readings that may saturate

A sensor that pegs at its limits is a legitimate use of `clamp`. Keep the
raw reading and the clamped value separate, so a saturated reading is
visible:

```rust
use adars::RangedI32;

type Celsius = RangedI32<-40, 125>;

struct Reading {
    value: Celsius,
    saturated: bool,
}

fn read(raw: i32) -> Reading {
    Reading {
        value: Celsius::clamp(raw),
        saturated: !Celsius::contains(raw),
    }
}

let hot = read(300);
assert_eq!(hot.value, Celsius::LAST);
assert!(hot.saturated);
assert!(!read(20).saturated);
```

## Errors

`RangeError` is a plain struct with three public fields, all `i128`, so one
type describes every base width:

| Field | Meaning |
|-------|---------|
| `value` | the offending value |
| `min` | lower bound of the range |
| `max` | upper bound of the range |

Its `Display` text is `value {value} not in range {min} ..= {max}`. It is
`Clone`, `Copy`, `Eq`, `Hash` and implements `core::error::Error`, so it
works with `?` into `Box<dyn Error>`.

`ParseRangedError` has two variants and is `#[non_exhaustive]`, so a `match`
needs a wildcard arm:

| Variant | Meaning | Display |
|---------|---------|---------|
| `Int(ParseIntError)` | the text is not an integer of the base type | the `ParseIntError` text, such as `invalid digit found in string` |
| `Range(RangeError)` | the integer parsed but is outside the range | as `RangeError` |

```rust
use adars::{ParseRangedError, RangedU8};

type Percent = RangedU8<0, 100>;

match "250".parse::<Percent>() {
    Err(ParseRangedError::Int(e)) => {
        // 250 fits a u8, so this is not the arm taken...
        unreachable!("{e}");
    }
    Err(ParseRangedError::Range(e)) => {
        assert_eq!((e.value, e.min, e.max), (250, 0, 100));
    }
    Err(_) => unreachable!(),
    Ok(_) => unreachable!(),
}

// Values outside the base type are range errors too, with the exact value.
let e = "300".parse::<Percent>().unwrap_err();
assert!(matches!(e, ParseRangedError::Range(_)));
assert_eq!(e.to_string(), "value 300 not in range 0 ..= 100");

let e = "-1".parse::<Percent>().unwrap_err();
assert_eq!(e.to_string(), "value -1 not in range 0 ..= 100");

// Text that is not an integer at all is an `Int` error.
let e = "lots".parse::<Percent>().unwrap_err();
assert!(matches!(e, ParseRangedError::Int(_)));
```

Both errors implement `source()`, so error reporters can walk to the
underlying `ParseIntError` or `RangeError`.

## Pitfalls and limits

- **Bare arithmetic is unchecked.** `a + b` gives a base integer. If you
  forget to convert it back, nothing complains until you do. Prefer
  `checked_add` when the result goes back into a ranged value, and use a
  [distinct](distinct.md) ranged type when you want every operator to check.
- **The comparison with a base integer is one-sided.** `p == 50` compiles,
  `50 == p` does not, and that is deliberate: an impl of
  `PartialEq<RangedI32<..>> for i32` would make every `i32 == x` whose right
  side is inferred (`n == iter.sum()`) ambiguous in every crate that depends
  on adars. Write `50 == p.get()`.
- **No `Default`, no `Add<Output = Self>`.** These would hide the check.
  Summing ranged values gives the base type (`let total: u8 = xs.iter().sum()`),
  like any ranged arithmetic; fold with `checked_add` to stay in range.
- **No cross-base conversion method.** Go through `get()`.
- **`RangedIsize` and `RangedUsize` are not `BitField`.** Their width is
  platform dependent, so they cannot describe a fixed layout. They are
  `Discrete`.
- **No niche for `Option`.** An `Option` of a ranged type is larger than the
  ranged type.
- **The type system does not track the range through arithmetic.** There is
  no way to say that `a + b` is in `0 ..= 200`. You get the range back by
  converting.
- **Large `u64` and `i64` ranges.** `checked_mul` computes in `i128` and
  saturates there. The result is still correct, but the reported
  `RangeError::value` is not the exact product in that corner.

## Compared with other crates

| Crate | Approach | Difference from `adars` |
|-------|----------|--------------------------|
| [`deranged`](https://crates.io/crates/deranged) | Ranged integers with const-generic bounds; used by the `time` crate | Closest in shape. Its operators return ranged values and check or saturate, where `adars` follows Ada and returns the base type |
| [`bounded-integer`](https://crates.io/crates/bounded-integer) | Macro-generated bounded types and bounded enums | Each bound is a new generated type rather than a const generic, so ranges are named by macro invocation |
| [`ranged_integers`](https://crates.io/crates/ranged_integers) | Ranges in the type, with arithmetic that computes the result range | Tracks ranges through arithmetic; needs more of the type system's const machinery |
| [`nutype`](https://crates.io/crates/nutype) | A derive macro for validated newtypes | General validation (strings, floats, custom predicates) over a struct you define, not a numeric range type |

Details such as exact operator behaviour and feature flags differ between
versions, so check each crate's documentation. What sets `adars` apart is
the set of Ada features around the type: the same ranged value is `Discrete`
(it indexes arrays and iterates), is a `BitField` for packed layouts, can be
wrapped in a [distinct](distinct.md) type, and can be given a
[subtype predicate](subtypes.md).

## Cheat sheet

| Task | Code |
|------|------|
| Declare | `type Month = RangedU8<1, 12>;` |
| Checked at compile time | `Month::lit::<5>()` |
| Checked at run time | `Month::new(n)`, `Month::try_from(n)`, `n.try_into()` |
| Saturate | `Month::clamp(n)` |
| Parse | `"5".parse::<Month>()` |
| Test membership | `Month::contains(n)` |
| Bounds | `Month::FIRST`, `Month::LAST` |
| Value out | `m.get()`, `u8::from(m)`, `m.into()` |
| Arithmetic | `m + n`, `m - n`, `m * n`, `m / n`, `m % n`: returns the base type |
| Checked arithmetic | `m.checked_add(n)`, `checked_sub`, `checked_mul`: `Result<Self, RangeError>` |
| Wider range, infallible | `m.widen::<A, B>()` |
| Other range, checked | `m.convert::<A, B>()` |
| Compare with base | `m == 5`, `m < 5` |
| Number of values | `Month::COUNT` (via `Discrete`) |
| Iterate | `Month::range()`, `a.to(b)` |
| Next, previous | `m.succ()`, `m.pred()`: `Option<Self>` |
| Bits | `Month::BITS`, `to_raw`, `from_raw` (via `BitField`) |
| Format | `{}` prints the integer, `{:?}` prints `RangedU8<1, 12>(5)` |
| Check on every operator | wrap in [`distinct!`](distinct.md) |
