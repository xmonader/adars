# Decimal fixed point

`Decimal<DIGITS, SCALE>` is an exact decimal number with a fixed number of
digits after the point. `Decimal<12, 2>` holds amounts like `19.99`, up to
twelve digits in total, two of them after the point. `0.1 + 0.2` is exactly
`0.3`, and every place where precision is lost (multiplying, dividing,
converting to fewer digits) is a place you name.

```rust
use adars::Decimal;

type Money = Decimal<12, 2>;

assert_eq!(Money::lit("0.10") + Money::lit("0.20"), Money::lit("0.30"));
```

Values are stored as a scaled `i64`, so a `Money` of `19.99` holds the
integer 1999. Arithmetic is integer arithmetic.

## The problem: money in floating point and in bare integers

The first thing every programmer learns about `f64` is that it cannot hold
`0.1`:

```rust
assert_ne!(0.1 + 0.2, 0.3);
assert_eq!(0.1 + 0.2, 0.30000000000000004);

// Ten dimes are not a dollar.
let mut total = 0.0;
for _ in 0..10 {
    total += 0.1;
}
assert_ne!(total, 1.0);
```

The error is tiny, and it is the kind of tiny that makes two reports differ
by a cent, makes `==` on totals fail, and makes rounding go the wrong way on
exact halves:

```rust
// 1.005 is "obviously" 1.01 when rounded to cents.
let x = 1.005_f64;
assert_eq!((x * 100.0).round() / 100.0, 1.0);
```

The usual escape is to count cents in an integer. That is exact, and it
moves the problems elsewhere:

```rust
let price_cents: i64 = 1999;       // 19.99
let vat_percent: i64 = 21;

// 21% of 19.99 is 4.1979, so the tax is 4.20 rounded or 4.19 truncated.
let tax_cents = price_cents * vat_percent / 100;
assert_eq!(tax_cents, 419);        // it truncated, and nothing said so
```

Integer division silently truncated, the unit of every variable lives in a
naming convention, adding a number of cents to a number of dollars compiles,
and every rate needs hand-scaling. A generic decimal library fixes some of
this but picks its own rounding and scale at run time.

## The Ada idea

Ada has decimal fixed-point types: `type Money is delta 0.01 digits 12;`.
`delta` is the step between neighbouring values and `digits` is the total
number of significant decimal digits. The compiler stores a scaled integer,
so arithmetic is exact. The rules for operations are the interesting part,
and `adars` follows them:

- Adding, subtracting and multiplying by an integer stay in the type. If the
  result needs more than `digits` digits, that is Ada's `Constraint_Error`.
- Multiplying or dividing two fixed-point values does not give you "the same
  type". The product of `Money` and `Rate` has the digits of both, so you
  pick the type of the result, and the result is **truncated** toward zero
  unless you ask for rounding (`T'Round`).
- Converting between fixed-point types truncates too.

The point is that the places where a cent can vanish are visible in the
code, because each one is a function call with a result type.

## Declaring a type

The parameters are `DIGITS`, the total number of digits (1 to 18), and
`SCALE`, the digits after the point (0 to `DIGITS`):

```rust
use adars::Decimal;

type Money = Decimal<12, 2>;   // delta 0.01 digits 12
type Rate = Decimal<6, 4>;     // delta 0.0001 digits 6
type Qty = Decimal<9, 3>;      // grams, litres, metres
type Count = Decimal<10, 0>;   // an integer with a digit limit

assert_eq!(Money::DELTA.to_string(), "0.01");
assert_eq!(Rate::DELTA.to_string(), "0.0001");
assert_eq!(Money::MAX.to_string(), "9999999999.99");
assert_eq!(Money::MIN.to_string(), "-9999999999.99");
assert_eq!(Count::MAX.to_string(), "9999999999");
```

The range of a `Decimal<D, S>` is symmetric: `-(10^D - 1)` to `10^D - 1`
raw units, which is `±9999999999.99` for `Decimal<12, 2>`. `MIN`, `MAX`,
`ZERO` and `DELTA` are constants (Ada's `T'First`, `T'Last` and `T'Delta`).

Eighteen digits is the limit because the value is stored in an `i64`, and
every 18-digit number fits. Each type is `#[repr(transparent)]` over that
`i64`.

Different `DIGITS` and `SCALE` make different types. You cannot add a
`Decimal<12, 2>` to a `Decimal<12, 3>`, and that is the point. If you also
want two types with the same parameters to stay apart, such as dollars and
euros, wrap them with [`distinct!`](distinct.md).

## Making values

### `lit`: a literal checked at compile time

`lit` takes a string and parses it with the full precision rules. In a
`const` or `static`, a bad literal fails the build:

```rust
use adars::Decimal;

type Money = Decimal<12, 2>;
type Rate = Decimal<6, 4>;

const FEE: Money = Money::lit("2.50");
const VAT: Rate = Rate::lit("0.2100");
assert_eq!(FEE.to_string(), "2.50");
assert_eq!(VAT.to_string(), "0.2100");
```

```rust,compile_fail
type Money = adars::Decimal<12, 2>;
const FEE: Money = Money::lit("2.505"); // three fractional digits
```

```text
error[E0080]: evaluation panicked: decimal literal has more fractional digits than the type
```

Outside a `const`, `lit` is an ordinary function call, and a bad literal
panics when it runs with the same message. Use it for values you write in
the source.

### `parse` and `FromStr`: runtime text

`parse` is a `const fn` returning `Result<Self, DecimalError>`, and
`"19.99".parse::<Money>()` calls it. The accepted syntax is Ada's:

- an optional sign, `+` or `-`;
- digits, with single `_` separators between digits;
- an optional point with digits on both sides.

It rejects `1e3`, `.5`, `5.`, `1__0` and a trailing underscore. It never
rounds: text with more fractional digits than `SCALE` is an error.

```rust
use adars::{Decimal, DecimalError};

type Money = Decimal<12, 2>;

assert_eq!(Money::parse("1_000_000.5").unwrap().to_string(), "1000000.50");
assert_eq!(Money::parse("+7").unwrap().raw(), 700);
assert_eq!(Money::parse("-0.05").unwrap().raw(), -5);
assert_eq!("19.99".parse::<Money>().unwrap(), Money::lit("19.99"));

assert_eq!(Money::parse("1.234"), Err(DecimalError::TooPrecise));
assert_eq!(Money::parse("10000000000.00"), Err(DecimalError::Overflow));
for bad in ["", "-", ".5", "5.", "1e3", "abc", "1.2.3", "1__0"] {
    assert_eq!(Money::parse(bad), Err(DecimalError::Syntax), "{bad:?}");
}
```

Fewer fractional digits than `SCALE` are fine: the missing ones are zeros,
so `"7"` and `"7.5"` parse as `7.00` and `7.50` in a `Decimal<12, 2>`.
Extra zeros are fine too, because they do not change the value: `"1.500"`
is exactly `1.50`. Only a nonzero digit past `SCALE` is `TooPrecise`.

```rust
use adars::{Decimal, DecimalError};
type Money = Decimal<12, 2>;

assert_eq!(Money::parse("1.500").unwrap().to_string(), "1.50");
assert_eq!(Money::parse("1.501"), Err(DecimalError::TooPrecise));
```

### From integers and raw units

`from_int` makes a decimal from a whole number. `from_raw` takes the scaled
integer directly, which is the value times `10^SCALE`. Both are `const` and
fail with `Overflow` when the result needs too many digits:

```rust
use adars::{Decimal, DecimalError};

type Money = Decimal<12, 2>;

assert_eq!(Money::from_int(5).unwrap(), Money::lit("5.00"));
assert_eq!(Money::from_int(10_000_000_000), Err(DecimalError::Overflow));
assert_eq!(Money::from_raw(1999).unwrap(), Money::lit("19.99"));
assert_eq!(Money::from_raw(10_i64.pow(12)), Err(DecimalError::Overflow));
```

There is no constructor from `f64`. A float already carries the error you
are trying to avoid. If you must, format it to text with the precision you
want and parse that.

### `Default`

`Default` is zero, which is always in range:

```rust
use adars::Decimal;

assert_eq!(Decimal::<12, 2>::default(), Decimal::<12, 2>::ZERO);
```

## Getting the value out

| Method | Result |
|--------|--------|
| `raw()` | the scaled `i64`: `1999` for `19.99` at scale 2 |
| `trunc()` | the integer part as `i64`, truncated toward zero |
| `to_f64()` | the nearest `f64`, for display or statistics |
| `to_string()` | exact text with exactly `SCALE` fractional digits |
| `abs()`, `is_negative()` | absolute value, sign test |

```rust
use adars::Decimal;

type Money = Decimal<12, 2>;

let m = Money::lit("-12.99");
assert_eq!(m.raw(), -1299);
assert_eq!(m.trunc(), -12);       // toward zero, not floor
assert_eq!(m.abs(), Money::lit("12.99"));
assert!(m.is_negative());
assert_eq!(m.to_string(), "-12.99");
assert_eq!(Money::lit("0.07").to_f64(), 0.07);
```

`to_f64` is a one-way trip. Never convert to `f64`, compute, and convert
back: that reintroduces the drift. Use it for charts, for approximate
statistics and for display in a context that wants a float.

## Arithmetic that stays in the type

Addition, subtraction, negation and scaling by an integer return the same
type. Each one is exact. The only way it can fail is by needing more than
`DIGITS` digits, which is an `Overflow`.

| Expression | Result | On overflow |
|------------|--------|-------------|
| `a + b`, `a - b` | `Self` | panic |
| `-a` | `Self` | never (the range is symmetric) |
| `a * n` for `n: i64` | `Self` | panic |
| `a / n` for `n: i64` | `Self`, truncated toward zero | panic on `n == 0` |
| `a.checked_add(b)`, `checked_sub(b)` | `Result<Self, DecimalError>` | `Err(Overflow)` |
| `a.checked_mul_int(n)` | `Result<Self, DecimalError>` | `Err(Overflow)` |
| `a.checked_div_int(n)` | `Result<Self, DecimalError>` | `Err(DivisionByZero)` |

```rust
use adars::{Decimal, DecimalError};

type Money = Decimal<12, 2>;

let a = Money::lit("0.10");
let b = Money::lit("0.20");
assert_eq!(a + b, Money::lit("0.30"));        // no binary rounding
assert_eq!((a - b).to_string(), "-0.10");
assert_eq!(Money::lit("19.99") * 3, Money::lit("59.97"));
assert_eq!(Money::lit("10.00") / 3, Money::lit("3.33"));   // truncated
assert_eq!(Money::lit("-10.00") / 3, Money::lit("-3.33")); // toward zero

assert_eq!(Money::MAX.checked_add(Money::DELTA), Err(DecimalError::Overflow));
assert_eq!(Money::lit("1.00").checked_div_int(0), Err(DecimalError::DivisionByZero));
```

`+=` and `-=` exist as well. The panicking operators panic with the error
text and the operation:

```rust,should_panic
use adars::Decimal;

let m = Decimal::<12, 2>::MAX + Decimal::<12, 2>::DELTA;
```

```text
decimal overflow: result exceeds the type's digits in `+`
```

Division by an integer is truncated toward zero, which is why splitting a
sum needs care (see [the allocation pattern](#splitting-an-amount-without-losing-cents)).

Both operands of `+` and `-` must have the same parameters. Mixing scales or
adding a bare integer does not compile:

```rust,compile_fail
use adars::Decimal;

let a = Decimal::<12, 2>::lit("1");
let b = Decimal::<12, 3>::lit("1");
let c = a + b;
```

```text
error[E0308]: mismatched types
  expected `Decimal<_, 2>`, found `Decimal<12, 3>`
```

To combine different scales, convert one (see below).

### Sums

`Sum` is implemented for owned and borrowed values, starting from zero:

```rust
use adars::Decimal;

type Money = Decimal<12, 2>;

let parts = [Money::lit("1.25"), Money::lit("2.50"), Money::lit("3.75")];
let total: Money = parts.iter().sum();
assert_eq!(total, Money::lit("7.50"));
let again: Money = parts.into_iter().sum();
assert_eq!(again, total);
```

A sum that exceeds the type's digits panics, the same as `+`.

## Multiplying and dividing two decimals

`Decimal * Decimal` does not exist as an operator. A product of two
decimals needs a result type, and a choice about what happens to the extra
digits. You write both:

```rust,compile_fail
use adars::Decimal;

type Money = Decimal<12, 2>;
let area = Money::lit("1.00") * Money::lit("2.00");
```

```text
error[E0308]: mismatched types
  expected `i64`, found `Decimal<12, 2>`
```

The error is the integer-scaling `Mul<i64>` telling you it wanted a whole
number. The methods are `mul`, `mul_round`, `div` and `div_round`, each
returning `Result<Decimal<D3, S3>, DecimalError>` with the result type
chosen by an annotation:

```rust
use adars::Decimal;

type Money = Decimal<12, 2>;
type Rate = Decimal<6, 4>;
type Qty = Decimal<9, 3>;

let price = Money::lit("19.99");
let vat = Rate::lit("0.2100");

// 19.99 * 0.21 = 4.1979
let truncated: Money = price.mul(vat).unwrap();
assert_eq!(truncated, Money::lit("4.19"));        // toward zero, Ada's default
let rounded: Money = price.mul_round(vat).unwrap();
assert_eq!(rounded, Money::lit("4.20"));          // half away from zero, T'Round

// Choose a result type with enough scale and nothing is lost.
let exact: Decimal<12, 6> = price.mul(vat).unwrap();
assert_eq!(exact.to_string(), "4.197900");

// Division: the quotient type is also yours to choose.
let per_kg_cost = Money::lit("19.99");
let kilos = Qty::lit("2.500");
let per_kg: Money = per_kg_cost.div(kilos).unwrap();          // 7.996
assert_eq!(per_kg, Money::lit("7.99"));
let per_kg: Money = per_kg_cost.div_round(kilos).unwrap();
assert_eq!(per_kg, Money::lit("8.00"));
```

The math is done in `i128`, so the intermediate product of two 18-digit
values cannot overflow. The only failures are:

- `Overflow` if the result does not fit `Decimal<D3, S3>`;
- `DivisionByZero` for `div` and `div_round` with a zero divisor.

```rust
use adars::{Decimal, DecimalError};

let a = Decimal::<12, 2>::lit("19.99");
let zero = Decimal::<9, 3>::ZERO;
let r: Result<Decimal<12, 2>, _> = a.div(zero);
assert_eq!(r, Err(DecimalError::DivisionByZero));
```

When the result type cannot be inferred, spell the generic arguments, in the
order `D2, S2, D3, S3` (the digits and scale of the right operand, then of
the result): `price.div::<9, 3, 12, 2>(qty)`. An annotation on the result is
usually easier.

## Rounding and converting between decimal types

Two methods change the type of a value:

- `convert::<D2, S2>()` truncates extra fractional digits toward zero. This
  is Ada's conversion.
- `round::<D2, S2>()` rounds half away from zero. This is Ada's `T'Round`.

Both return `Result<Decimal<D2, S2>, DecimalError>` and fail with `Overflow`
when the integer part does not fit the target:

```rust
use adars::{Decimal, DecimalError};

type Mil = Decimal<4, 3>;   // 0.005 is the value below
type Cent = Decimal<4, 2>;

let half = Mil::lit("0.005");
assert_eq!(half.round::<4, 2>().unwrap().to_string(), "0.01");
assert_eq!((-half).round::<4, 2>().unwrap().to_string(), "-0.01");
assert_eq!(half.convert::<4, 2>().unwrap().to_string(), "0.00");
assert_eq!((-half).convert::<4, 2>().unwrap().to_string(), "0.00");

// Widening the scale is exact.
let wide: Decimal<9, 4> = Cent::lit("1.25").convert().unwrap();
assert_eq!(wide.to_string(), "1.2500");

// A value that does not fit the target digits.
assert_eq!(Decimal::<12, 2>::MAX.convert::<6, 2>(), Err(DecimalError::Overflow));
```

Rounding is always half away from zero: `2.5` rounds to `3` and `-2.5` to
`-3`. There is no banker's rounding (half to even) and no mode switch. If
your rules need another mode, work on `raw()` yourself.

## Comparing, hashing, formatting

A decimal is `Eq`, `Ord` and `Hash`, so it works as a map key and sorts.
Comparison is exact. There are no comparisons with bare integers, so
compare against a `lit`.

`Display` always shows exactly `SCALE` fractional digits, with no rounding
and no exponent, and it honours width, fill, `+` and zero-padding flags:

```rust
use adars::Decimal;

type Money = Decimal<12, 2>;

let m = Money::lit("-3.5");
assert_eq!(format!("{m}"), "-3.50");
assert_eq!(format!("{m:>8}"), "   -3.50");
assert_eq!(format!("{:+}", Money::lit("3.5")), "+3.50");
assert_eq!(format!("{m:08}"), "-0003.50");
assert_eq!(format!("{m:?}"), "Decimal<12, 2>(-3.50)");
assert_eq!(Decimal::<5, 0>::lit("42").to_string(), "42");
```

`Display` and `FromStr` round-trip exactly.

## Errors

`DecimalError` has four variants and is `#[non_exhaustive]`, so a `match`
needs a wildcard arm. It implements `core::error::Error` and is `Copy`.

| Variant | Raised by | `Display` |
|---------|-----------|-----------|
| `Overflow` | `from_raw`, `from_int`, `parse`, `checked_*`, `mul`, `div`, `convert`, `round` | `decimal overflow: result exceeds the type's digits` |
| `DivisionByZero` | `checked_div_int`, `div`, `div_round` | `decimal division by zero` |
| `Syntax` | `parse`, `FromStr` | `invalid decimal literal` |
| `TooPrecise` | `parse`, `FromStr` | `decimal literal has more fractional digits than the type` |

```rust
use adars::{Decimal, DecimalError};

type Money = Decimal<12, 2>;

fn describe(text: &str) -> String {
    match text.parse::<Money>() {
        Ok(m) => format!("ok: {m}"),
        Err(DecimalError::TooPrecise) => "give at most two decimal places".to_string(),
        Err(DecimalError::Overflow) => "amount is too large".to_string(),
        Err(e) => format!("not an amount: {e}"),
    }
}

assert_eq!(describe("12.5"), "ok: 12.50");
assert_eq!(describe("12.345"), "give at most two decimal places");
assert_eq!(describe("99999999999"), "amount is too large");
assert_eq!(describe("twelve"), "not an amount: invalid decimal literal");
```

## What is checked when

| Situation | When | How it fails |
|-----------|------|--------------|
| `Decimal<25, 2>`, `Decimal<3, 7>` or `Decimal<0, 0>` used anywhere | compile time | build error E0080, "Decimal needs 1 <= DIGITS <= 18 and SCALE <= DIGITS" |
| `lit` in a `const` with a bad literal | compile time | build error E0080 |
| `lit` outside a `const` with a bad literal | run time | panic |
| Mixing two decimal types in `+`, `-` or `==` | compile time | type error |
| `parse`, `from_int`, `from_raw`, `checked_*`, `mul`, `div`, `convert`, `round` | run time | `Err(DecimalError)` |
| `+`, `-`, `* i64`, `/ i64` | run time | panic with the error text and the operator |
| `-a`, `abs`, `trunc` | never | cannot fail, because the range is symmetric |

The type-parameter check fires on any use of the type's constants or
methods, including `Default` and `ZERO`:

```rust,compile_fail
let _ = adars::Decimal::<25, 2>::default();
```

```text
error[E0080]: evaluation panicked: Decimal needs 1 <= DIGITS <= 18 and SCALE <= DIGITS
```

```rust,compile_fail
let _ = adars::Decimal::<3, 7>::DELTA;
```

## Representation and cost

- `#[repr(transparent)]` over `i64`: eight bytes for any `Decimal`.
- No allocation, no dependencies, no `unsafe`, `no_std`. `Display` formats
  into a stack buffer.
- Addition and subtraction are one `i128` add and a range compare.
  Multiplication and division are `i128` operations with a divide by a power
  of ten, so they cost more than an integer multiply but nothing like a
  big-number library.
- `from_raw`, `from_int`, `parse`, `lit`, `checked_*`, `mul*`, `div*`,
  `convert`, `round`, `trunc`, `abs` and `raw` are `const fn`. The operators
  and `to_f64` are not.
- Decimals are not `Discrete` and not `BitField`. A value does not index an
  array, and a layout field of a decimal is done through `raw()` and a
  ranged type if you need one.

## Patterns

### An invoice with tax and rounding

The bookkeeping rule here is: round each line to cents, sum the rounded
lines, compute tax on the subtotal, round once. Every rounding is a named
call, and the whole thing is exact:

```rust
use adars::Decimal;

type Money = Decimal<12, 2>;
type Qty = Decimal<9, 3>;
type Rate = Decimal<6, 4>;

const VAT: Rate = Rate::lit("0.2100");

struct Line {
    unit_price: Money,
    quantity: Qty,
}

impl Line {
    /// The line total, rounded to cents.
    fn total(&self) -> Money {
        self.unit_price.mul_round(self.quantity).expect("line total fits")
    }
}

struct Invoice {
    lines: Vec<Line>,
}

impl Invoice {
    fn subtotal(&self) -> Money {
        self.lines.iter().map(Line::total).sum()
    }

    fn vat(&self) -> Money {
        self.subtotal().mul_round(VAT).expect("tax fits")
    }

    fn total(&self) -> Money {
        self.subtotal() + self.vat()
    }
}

let invoice = Invoice {
    lines: vec![
        Line { unit_price: Money::lit("19.99"), quantity: Qty::lit("3") },
        Line { unit_price: Money::lit("4.50"), quantity: Qty::lit("2.500") },
    ],
};
assert_eq!(invoice.lines[0].total().to_string(), "59.97");
assert_eq!(invoice.lines[1].total().to_string(), "11.25");
assert_eq!(invoice.subtotal().to_string(), "71.22");
assert_eq!(invoice.vat().to_string(), "14.96");   // 71.22 * 0.21 = 14.9562
assert_eq!(invoice.total().to_string(), "86.18");
```

If your jurisdiction rounds tax per line, change `total` to include the tax
and sum those. The code makes the choice visible in one place.

### Splitting an amount without losing cents

`/ n` truncates, so `three shares of total / 3` can be a cent short. Give
the remainder to someone on purpose:

```rust
use adars::Decimal;

type Money = Decimal<12, 2>;

/// Splits `total` into `parts` shares that sum to `total`. The first shares
/// get the extra cents.
fn split(total: Money, parts: i64) -> Vec<Money> {
    let share = total / parts;            // truncated toward zero
    let mut leftover = (total - share * parts).raw(); // raw cents left
    (0..parts)
        .map(|_| {
            let extra = if leftover > 0 { leftover -= 1; Money::DELTA } else { Money::ZERO };
            share + extra
        })
        .collect()
}

let shares = split(Money::lit("100.00"), 3);
let texts: Vec<String> = shares.iter().map(|s| s.to_string()).collect();
assert_eq!(texts, ["33.34", "33.33", "33.33"]);
let sum: Money = shares.into_iter().sum();
assert_eq!(sum, Money::lit("100.00"));
```

This assumes `total` is non-negative. For negative totals, `leftover` is
negative and no share gets an extra cent, so handle the sign first.

### Parse at the boundary, compute exactly inside

A form field or CSV column arrives as text. Parse it into the decimal type
once and report the right kind of error. Everything after that is exact:

```rust
use adars::{Decimal, DecimalError};

type Money = Decimal<12, 2>;

fn parse_column(cells: &[&str]) -> Result<Money, (usize, DecimalError)> {
    let mut total = Money::ZERO;
    for (row, cell) in cells.iter().enumerate() {
        let amount: Money = cell.trim().parse().map_err(|e| (row, e))?;
        total = total.checked_add(amount).map_err(|e| (row, e))?;
    }
    Ok(total)
}

assert_eq!(parse_column(&["10.10", " 0.20", "5"]), Ok(Money::lit("15.30")));
assert_eq!(parse_column(&["1.00", "2.005"]), Err((1, DecimalError::TooPrecise)));
assert_eq!(parse_column(&["1.00", "n/a"]), Err((1, DecimalError::Syntax)));
```

### Measurements with a declared precision

A decimal also suits a measurement with a fixed resolution, such as a
temperature sensor that reports tenths of a degree. The type documents the
resolution, and a reading with a finer one cannot slip in. Wrap it in a
[distinct type](distinct.md) so Celsius cannot be added to Fahrenheit:

```rust
use adars::{distinct, Decimal};

distinct! {
    pub type Celsius is new Decimal<5, 1>;
}

let readings: Vec<Celsius> = ["21.4", "21.6", "-0.5"]
    .iter()
    .map(|s| s.parse().unwrap())
    .collect();
let sum: Celsius = readings.iter().copied().sum();
assert_eq!(sum.to_string(), "42.5");
assert_eq!((sum / 3).to_string(), "14.1"); // truncated: 14.1666...
```

## Pitfalls and limits

- **18 digits at most** in a `Decimal`. The storage is an `i64`. For more,
  up to 38 digits, use [`WideDecimal`](#wide-decimals-up-to-38-digits).
  Beyond that, use a big-decimal library.
- **Precision is in the type, not the value.** `1.5` and `1.50` are the same
  value in a `Decimal<9, 2>`, and there is no way to represent "2 significant
  digits". `rust_decimal` and `bigdecimal` track scale per value.
- **Truncation is the default.** `mul`, `div`, `convert` and `/ n` truncate
  toward zero. Reach for `mul_round`, `div_round` and `round` when you mean
  it, and look at every `mul` as a place a fraction can vanish.
- **Only one rounding mode.** Half away from zero. No half-even.
- **No `Decimal * Decimal` operator, no `Decimal + integer`.** This is
  deliberate. You will write `mul` and a result type, and you will convert a
  bare integer with `from_int` first.
- **Operators panic on overflow.** For untrusted input, use `checked_add`
  and the other `Result` methods.
- **No `f64` constructor and no `From` for primitives.** Text and raw units
  are the entry points.
- **No `Discrete`, `BitField`, `Product` or `Rem`.**
- **`SCALE = 0` is allowed**, and gives a bounded integer with the
  arithmetic rules of a decimal.
- **`to_f64` is lossy** above 2^53 raw units, and the result is never exactly
  a decimal fraction.

## Wide decimals: up to 38 digits

Some amounts are counted in units so small that 18 digits are not enough.
An Ethereum amount has 18 decimals, so the widest `Decimal` for it,
`Decimal<18, 18>`, stops below 1 ETH. A NEAR amount has 24 decimals. `WideDecimal<DIGITS, SCALE>` is the same type as `Decimal`, stored
as an `i128`, with `DIGITS` up to 38:

```rust
use adars::{DecimalError, WideDecimal};

type Eth = WideDecimal<38, 18>;    // 20 integer digits, 18 decimals
type Near = WideDecimal<36, 24>;   // 12 integer digits, 24 decimals

let balance: Near = "1234.567890123456789012345678".parse().unwrap();
assert_eq!(balance.to_string(), "1234.567890123456789012345678");
// 25 decimals is one too many: an error, never a silent rounding.
assert_eq!("0.0000000000000000000000001".parse::<Near>(), Err(DecimalError::TooPrecise));

let wei = Eth::from_raw(1).unwrap();                // the smallest unit
let one_eth = Eth::from_int(1).unwrap();
assert_eq!((one_eth - wei).to_string(), "0.999999999999999999");

// Products and quotients go through 256 bits, so this cannot overflow on
// the way, only in the result type you ask for.
let price = WideDecimal::<12, 2>::lit("3141.59");   // USD per ETH
let usd: WideDecimal<38, 2> = one_eth.mul_round(price).unwrap();
assert_eq!(usd.to_string(), "3141.59");
let back: Eth = usd.div(price).unwrap();
assert_eq!(back, one_eth);
```

Everything in this chapter holds for `WideDecimal` too: `lit`, `parse`,
`checked_*`, `mul`/`div` with an explicit result type, truncation by default,
`mul_round`, `div_round`, `convert`, `round`, `Display`, `Sum`. The
differences are the integer types at the edges (`from_raw`, `raw`,
`from_int`, `trunc` and `* n` / `/ n` use `i128`), and that it is 16 bytes.

`mul` and `div` take two `WideDecimal`s. To combine one with a `Decimal`,
convert first: `WideDecimal::from(d)` is exact, and
`Decimal::try_from(w)` fails with `Overflow` past 18 digits.

```rust
use adars::{Decimal, WideDecimal};

let fee = Decimal::<6, 4>::lit("0.0030");
let wide = WideDecimal::from(fee);
assert_eq!(wide.to_string(), "0.0030");
assert_eq!(Decimal::<6, 4>::try_from(wide), Ok(fee));
```

## Compared with other crates

| Crate or type | Approach | Difference from `adars` |
|---------------|----------|--------------------------|
| [`rust_decimal`](https://crates.io/crates/rust_decimal) | A 128-bit decimal whose scale travels with each value, with a large set of operators, rounding modes and optional database and serde integrations | Far more flexible and more features. The scale of a result is decided at run time. `adars` fixes precision in the type and makes the places precision is lost explicit, and has fewer rounding modes |
| [`fixed`](https://crates.io/crates/fixed) | Binary fixed point, like `I16F16` | Fixed in the same sense, but binary: `0.1` is not exactly representable, which is what rules it out for money. Right for signal processing and embedded work |
| [`bigdecimal`](https://crates.io/crates/bigdecimal) | Arbitrary-precision decimal | Unbounded size and heap allocation. `adars` is 8 bytes, `Copy` and `no_std` |
| `f64` | Binary floating point | Fast and approximate. `adars` is exact for decimal fractions |

`adars` is the narrow choice: a few digits, a precision you declare, `Copy`,
`no_std`, and the Ada rules about what an operation returns. If you need a
wide range, a precision that varies per value or special rounding modes,
one of the others is the better tool.

## Cheat sheet

| Task | Code |
|------|------|
| Declare | `type Money = Decimal<12, 2>;` (1 to 18 digits, scale up to digits) |
| Declare, wide | `type Wei = WideDecimal<38, 18>;` (1 to 38 digits, `i128` inside) |
| Literal | `Money::lit("19.99")`, compile-checked in a `const` |
| Parse | `Money::parse(s)`, `s.parse::<Money>()`: `Result<_, DecimalError>` |
| From integer, from raw units | `Money::from_int(5)`, `Money::from_raw(1999)` |
| Bounds, step, zero | `Money::MAX`, `MIN`, `DELTA`, `ZERO`, `default()` |
| Raw units, integer part | `m.raw()`, `m.trunc()` |
| Approximate float | `m.to_f64()` |
| Add, subtract, negate | `a + b`, `a - b`, `-a`, `+=`, `-=` (panic on overflow) |
| Checked | `a.checked_add(b)`, `checked_sub`, `checked_mul_int(n)`, `checked_div_int(n)` |
| Scale by an integer | `a * 3`, `a / 3` (truncated) |
| Multiply, truncated | `let t: Money = a.mul(b)?;` |
| Multiply, rounded | `let t: Money = a.mul_round(b)?;` |
| Divide | `a.div(b)?`, `a.div_round(b)?` |
| Change type, truncating | `a.convert::<D, S>()?` |
| Change type, rounding | `a.round::<D, S>()?` |
| Sum | `iter.sum::<Money>()`, also over `&Money` |
| Absolute value, sign | `m.abs()`, `m.is_negative()` |
| Compare, hash | `==`, `<`, `Ord`, `Hash` |
| Format | `{}` prints exactly `SCALE` digits; flags `{:>8}`, `{:+}`, `{:08}` work |
| Keep two currencies apart | `distinct! { type Usd is new Decimal<12, 2>; }` |
