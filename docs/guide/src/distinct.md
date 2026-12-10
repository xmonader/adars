# Distinct types

A distinct type has the same representation and the same arithmetic as an
existing type, but the compiler treats it as a different type. You cannot add
metres to feet, pass a `UserId` where an `OrderId` is expected, or hand a raw
`Decimal` to a function that wants `Meters`. You declare one with the
`distinct!` macro:

```rust
use adars::{distinct, Decimal};

distinct! {
    pub type Meters is new Decimal<9, 3>;
    pub type Feet is new Decimal<9, 3>;
}

let a = Meters(Decimal::lit("1.500"));
let b = Meters(Decimal::lit("2.250"));
assert_eq!((a + b).to_string(), "3.750");
```

The type behind it is `Distinct<B, Tag>`, a `#[repr(transparent)]` wrapper
around a base type `B` with a zero-sized tag that makes each declaration
unique.

## The problem: the same number type for different things

Most programs use one number type for many meanings. A function that takes
`f64` cannot tell metres from feet, and nothing stops you adding them:

```rust
struct Flight {
    altitude_ft: f64,
}

struct Terrain {
    height_m: f64,
}

/// Clearance above the terrain. Both fields are f64, so this compiles.
fn clearance(flight: &Flight, terrain: &Terrain) -> f64 {
    flight.altitude_ft - terrain.height_m
}

let flight = Flight { altitude_ft: 1000.0 };
let terrain = Terrain { height_m: 300.0 };
// 1000 ft is about 305 m of altitude, so the real clearance is about 5 m.
// The function reports 700, a comfortable-looking and wrong answer.
assert_eq!(clearance(&flight, &terrain), 700.0);
```

Unit mix-ups like this have lost real spacecraft. The same shape of bug
appears with identifiers:

```rust
use std::collections::HashMap;

fn cancel_order(orders: &mut HashMap<u64, String>, order_id: u64) -> Option<String> {
    orders.remove(&order_id)
}

let mut orders = HashMap::new();
orders.insert(1001, "two keyboards".to_string());

let user_id: u64 = 1001; // a user, not an order
// Compiles, and cancels somebody else's order.
assert!(cancel_order(&mut orders, user_id).is_some());
```

The usual fixes:

- **Naming discipline** (`altitude_ft`, `height_m`) helps a reader but does
  not stop the compiler accepting the wrong thing.
- **Hand-written newtypes** (`struct Meters(f64);`) work, but each one needs
  its own `Add`, `Sub`, `Neg`, `Sum`, `Display`, `FromStr`, `Ord` and the
  rest, or you reach for `.0` everywhere and lose the protection.
- **A units crate** (`uom`, `dimensioned`) tracks dimensions through
  multiplication and division, at the price of a large type machinery. That
  is overkill for "these two ids must not be confused".

## The Ada idea

Ada has two ways to give a type a new name. `subtype Metres is Float;` is
an alias: it is the same type, and mixing it with `Float` is fine. `type
Metres is new Float;` makes a new type that has all of `Float`'s operations
but is not compatible with `Float` or with any other `new` type. You convert
explicitly, by writing `Metres (X)`.

Ada calls the second form a derived type. In this crate it is a distinct type,
and `distinct!` accepts nearly the same syntax:

```text
type Meters is new Float;                    -- Ada
distinct! { pub type Meters is new f64; }    // adars
```

A plain Rust `type Meters = f64;` is Ada's `subtype`: it changes nothing for
the compiler.

## Declaring distinct types

`distinct!` takes any number of declarations. Each has an optional visibility,
the name, and the base type:

```rust
use adars::{distinct, Decimal, ModU8, RangedU8};

distinct! {
    /// Lengths in metres.
    pub type Meters is new Decimal<9, 3>;
    pub type Feet is new Decimal<9, 3>;
    pub type Hour is new ModU8<24>;
    pub type Percent is new RangedU8<0, 100>;
    type UserId is new u64;
    type OrderId is new u64;
}

assert_eq!(Hour(ModU8::lit::<23>()) + Hour(ModU8::lit::<2>()), Hour(ModU8::lit::<1>()));
assert_eq!(UserId(7).0, 7);
```

Doc comments go on the alias. Attributes named `cfg` or `cfg_attr` go on
every item the macro generates, so a configured-out declaration leaves
nothing behind.

Each declaration expands to three things:

- an empty enum used as the tag (named `__adars_distinct_<Name>`, hidden from
  docs), with a `DistinctTag` impl that supplies the name for `Debug`;
- a type alias `Name = adars::Distinct<Base, Tag>`;
- a `const fn Name(base: Base) -> Name`, the constructor, with the same name
  as the type.

The type and the function live in different namespaces, so one identifier
names both, as in Ada. A `use` of `Meters` imports the type and the
constructor together.

The macro refers to the crate as `::adars`, so `adars` must be a direct
dependency of the crate that calls `distinct!`.

Two declarations in the same module must have different names, but two
declarations with the same base and different names are different types.
Declaring `Meters` in two different modules makes two different types too,
because each tag is a separate enum.

## Making and unwrapping values

Conversion is always explicit. There are four spellings, which do the same
thing:

```rust
use adars::{distinct, Decimal};

distinct! { pub type Meters is new Decimal<9, 3>; }

type Raw = Decimal<9, 3>;

let a = Meters(Raw::lit("1.500"));          // the generated constructor
let b = Meters::new(Raw::lit("1.500"));     // Distinct::new
let c: Meters = "1.500".parse().unwrap();   // FromStr, if the base has it
assert_eq!(a, b);
assert_eq!(b, c);

let raw: Raw = a.0;                         // the public field
let raw2: Raw = a.into_inner();             // Distinct::into_inner
assert_eq!(raw, raw2);
```

`Meters(x)` and `Meters::new(x)` are `const`, so a distinct constant is
fine:

```rust
use adars::{distinct, Decimal};

distinct! { pub type Meters is new Decimal<9, 3>; }

const WINGSPAN: Meters = Meters(Decimal::lit("35.800"));
assert_eq!(WINGSPAN.to_string(), "35.800");
```

The conversions do not check anything about the value. If the base is a
[ranged](ranged.md) or [decimal](decimal.md) type, the value is already
valid in the base. The distinct wrapper adds a name and removes
compatibility, nothing more.

## What cannot be mixed

Two distinct types with the same base are unrelated:

```rust,compile_fail
use adars::{distinct, Decimal};

distinct! {
    pub type Meters is new Decimal<9, 3>;
    pub type Feet is new Decimal<9, 3>;
}

let oops = Meters(Decimal::lit("1")) + Feet(Decimal::lit("1"));
```

```text
error[E0308]: mismatched types
  expected struct `Distinct<_, __adars_distinct_Meters>`
     found struct `Distinct<_, __adars_distinct_Feet>`
```

Neither is the base type:

```rust,compile_fail
use adars::{distinct, Decimal};

distinct! { pub type Meters is new Decimal<9, 3>; }

fn climb(height: Meters) {}
climb(Decimal::<9, 3>::lit("1"));
```

```text
error[E0308]: mismatched types
  expected `Distinct<Decimal<_, _>, __adars_distinct_Meters>`, found `Decimal<9, 3>`
```

The reverse also fails, and so does adding a bare number to a distinct
number:

```rust,compile_fail
use adars::distinct;

distinct! { type Count is new u32; }

let n = Count(1) + 1u32;
```

```text
error[E0308]: mismatched types
  expected struct `Distinct<u32, __adars_distinct_Count>`, found `u32`
```

Even `==` between two different distinct types is rejected, which is what
you want for identifiers:

```rust,compile_fail
use adars::distinct;

distinct! {
    type UserId is new u64;
    type OrderId is new u64;
}

let same = UserId(1) == OrderId(1);
```

```text
error[E0308]: mismatched types
  expected struct `Distinct<_, __adars_distinct_UserId>`, found `Distinct<_, __adars_distinct_OrderId>`
```

Now the identifier bug from the start of the chapter cannot be written:

```rust,compile_fail
use std::collections::HashMap;
use adars::distinct;

distinct! {
    type UserId is new u64;
    type OrderId is new u64;
}

fn cancel_order(orders: &mut HashMap<OrderId, String>, id: OrderId) -> Option<String> {
    orders.remove(&id)
}

let mut orders = HashMap::new();
orders.insert(OrderId(1001), "two keyboards".to_string());
cancel_order(&mut orders, UserId(1001));
```

## Traits a distinct type gets

A `Distinct<B, Tag>` implements a trait whenever `B` does. You declare
nothing and derive nothing. Nothing is bounded on the tag, so the tag never
blocks a trait.

| Trait | Condition on `B` | Behaviour |
|-------|------------------|-----------|
| `Clone`, `Copy` | `B: Clone`, `B: Copy` | as `B` |
| `PartialEq`, `Eq` | `B: PartialEq`, `B: Eq` | compares the base, same tag only |
| `PartialOrd`, `Ord` | `B: PartialOrd`, `B: Ord` | compares the base |
| `Hash` | `B: Hash` | hashes the base |
| `Default` | `B: Default` | `Distinct::new(B::default())` |
| `Debug` | `B: Debug` | `Name(base_debug)`, using the declared name |
| `Display` | `B: Display` | prints the base |
| `FromStr` | `B: FromStr` | parses the base, same `Err` type |
| `Deref<Target = B>` | none | read-only access to the base's methods |
| `Add`, `Sub`, `AddAssign`, `SubAssign` | `B: ClosedAdd` (`+=` and `-=` also `Copy`) | `T op T -> T` |
| `Mul`, `MulAssign` | `B: ClosedMul` (`*=` also `Copy`) | `T * T -> T` |
| `Neg` | `B: ClosedNeg` | `-T -> T` |
| `Mul<i64>`, `Div<i64>` | `B: Mul<i64, Output = B>`, `B: Div<i64, Output = B>` | scaling by an integer |
| `Sum` | `B: Sum` | sums an iterator of the type |
| `Discrete` | `B: Discrete` | same values and order as `B` |
| `BitField` | `B: BitField` | same bits as `B` |

`Debug` shows the declared name, which makes logs readable:

```rust
use adars::{distinct, Decimal};

distinct! {
    pub type Celsius is new Decimal<5, 1>;
    type UserId is new u64;
}

let t: Celsius = "-4.5".parse().unwrap();
assert_eq!(format!("{t}"), "-4.5");
assert_eq!(format!("{t:?}"), "Celsius(Decimal<5, 1>(-4.5))");
assert_eq!(format!("{:?}", UserId(7)), "UserId(7)");
assert_eq!(Celsius::default().to_string(), "0.0");
```

### Reaching the base's methods

`Deref` gives access to the base type's `&self` methods, so `t.is_negative()`
works on a `Celsius` without unwrapping. Methods that take `self` by value
and return the base type give you back a bare base value:

```rust
use adars::{distinct, Decimal};

distinct! { pub type Celsius is new Decimal<5, 1>; }

let t = Celsius(Decimal::lit("-4.5"));
assert!(t.is_negative());          // Decimal::is_negative, through Deref
let a = t.abs();                   // a Decimal<5, 1>, not a Celsius
assert_eq!(a.to_string(), "4.5");
let back = Celsius(a);             // convert again if you want the type back
assert!(!back.is_negative());
```

This is a convenience, and also a leak: any base method that returns the
base type returns it without the distinct type. Wrap the result again where
it matters.

## The arithmetic model

`a + b` on two `Meters` is a `Meters`. Under the hood, `Distinct` implements
`Add`, `Sub`, `Mul` and `Neg` using three small traits, one per operation
family:

```rust
pub trait ClosedAdd: Sized {
    fn closed_add(self, rhs: Self) -> Self;
    fn closed_sub(self, rhs: Self) -> Self;
}
pub trait ClosedMul: Sized {
    fn closed_mul(self, rhs: Self) -> Self;
}
pub trait ClosedNeg: Sized {
    fn closed_neg(self) -> Self;
}
```

"Closed" means the result stays in the type. `Distinct<B, T>` is `Add` when
`B: ClosedAdd`, and so on. Each base type decides what closed arithmetic
means for it:

| Base | `ClosedAdd` and `-` | `ClosedMul` | `ClosedNeg` | On overflow |
|------|---------------------|-------------|-------------|-------------|
| `i8` ... `i128`, `isize`, `u8` ... `u128`, `usize`, `f32`, `f64` | yes, Rust's operators | yes | signed and float only | Rust's: panic in debug builds, wrap in release |
| [`RangedI8` ... `RangedUsize`](ranged.md) | yes, computed in `i128`, then range-checked | yes | yes | panic `range check failed: value V not in range MIN ..= MAX` |
| [`ModU8` ... `ModU64`](modular.md) | yes, wraps | yes, wraps | yes, wraps | wraps |
| [`Decimal<D, S>`](decimal.md) | yes | **no** | yes | panic, message "decimal overflow: result exceeds the type's digits in `+`" |

The ranged case is the one worth noting. A bare `RangedU8<0, 100>` returns a
plain `u8` from `+` and checks nothing (see [Ranged integers](ranged.md)).
Wrap it in `distinct!` and `+` becomes Ada's checked operation: compute in
the base, check the range, and panic like `Constraint_Error` on failure.

```rust
use adars::{distinct, RangedI8};

distinct! { pub type Floor is new RangedI8<-2, 10>; }

let nine = Floor(RangedI8::lit::<9>());
let one = Floor(RangedI8::lit::<1>());

assert_eq!((nine + one).get(), 10);
assert_eq!((nine - one).get(), 8);
assert_eq!((-one).get(), -1);

let mut g = one;
g += one;
g *= one;
assert_eq!(g.get(), 2);
```

The panic message names the failed range, and `#[track_caller]` makes it
point at your line, not at the library:

```rust,should_panic
use adars::{distinct, RangedI8};

distinct! { pub type Floor is new RangedI8<-2, 10>; }

let top = Floor(RangedI8::lit::<10>());
let one = Floor(RangedI8::lit::<1>());
let _ = top + one;
```

```text
range check failed: value 11 not in range -2 ..= 10
```

To handle the failure instead of panicking, go to the base: `top.0.checked_add(1)`
returns a `Result<_, RangeError>`.

### Why decimals have no `T * T`

`Decimal` is not `ClosedMul` on purpose. The product of two decimals has
more fractional digits than either, and in Ada the result type of such a
product is chosen by the programmer. So `Meters * Meters` does not compile.
`Meters * i64` does, because scaling by an integer is exact:

```rust
use adars::{distinct, Decimal};

distinct! { pub type Meters is new Decimal<9, 3>; }

let side = Meters(Decimal::lit("1.250"));
assert_eq!((side * 4).to_string(), "5.000");
assert_eq!((side / 2).to_string(), "0.625");
```

```rust,compile_fail
use adars::{distinct, Decimal};

distinct! { pub type Meters is new Decimal<9, 3>; }

let side = Meters(Decimal::lit("1.250"));
let area = side * side;
```

```text
error[E0308]: mismatched types
  expected `i64`, found `Distinct<Decimal<9, 3>, __adars_distinct_Meters>`
```

When you want a product with a chosen type, unwrap, multiply, and wrap into
the result type. The [decimal chapter](decimal.md) shows `mul` and
`mul_round`.

### The scaling operators

`T * i64` and `T / i64` exist whenever the base implements `Mul<i64>` and
`Div<i64>` with the base as output. Decimal bases do, and so does an `i64` base. Other primitives such as `u32`, and ranged and modular bases, do not,
so for a `Count` of `u32`, write `Count(n.0 * 3)`.

Primitives work without ceremony through the closed operators:

```rust
use adars::distinct;

distinct! {
    type Count is new u32;
    type Ratio is new f64;
}

assert_eq!(Count(3) * Count(4), Count(12));
assert_eq!(Ratio(1.5) - Ratio(0.5), Ratio(1.0));
```

Closed `Mul` on primitives means that `Meters(2.0) * Meters(3.0)` for an
`f64` base is another `Meters`, though a physicist would call it square
metres. A distinct type is a naming tool, not a dimensional analysis. See
[the pitfalls](#pitfalls-and-limits).

### Summing

`Sum` works on any iterator of the distinct type, so invoices and totals do
not unwrap:

```rust
use adars::{distinct, Decimal};

distinct! { pub type Usd is new Decimal<12, 2>; }

let lines = [Usd(Decimal::lit("19.99")), Usd(Decimal::lit("5.01")), Usd(Decimal::lit("0.10"))];
let total: Usd = lines.into_iter().sum();
assert_eq!(total.to_string(), "25.10");
```

The empty sum is the base's `Sum` of nothing: zero for decimals.

## Distinct types are discrete and bit-packable

A distinct type has the same values as its base, so a distinct ranged or
modular type is [`Discrete`](discrete.md) and can index a `DArray`. A
distinct type is also a [`BitField`](layout.md), so it can sit in a
`#[layout]` struct, with the same bits and the same validity check as the
base.

```rust
use adars::{distinct, BitField, DArray, Discrete, RangedI8};

distinct! { pub type Floor is new RangedI8<-2, 10>; }

let mut calls: DArray<Floor, u32, 13> = DArray::default();
calls[Floor(RangedI8::lit::<3>())] += 1;
assert_eq!(calls[Floor(RangedI8::lit::<3>())], 1);

assert_eq!(Floor::COUNT, 13);
assert_eq!(Floor::first(), Floor(RangedI8::lit::<-2>()));
assert_eq!(Floor::BITS, 5);
assert_eq!(Floor::from_raw(0b11111).map(|f| f.get()), Some(-1)); // 5 bits, two's complement
assert_eq!(Floor::from_raw(0b01011), None); // 11 is above the top floor
```

The practical effect is that `Hour` and `Day` can both be modular counters
yet index different arrays, and an array indexed by `Row` cannot be indexed
by `Column` by mistake.

## What is checked when

| What | When | How |
|------|------|-----|
| Mixing two distinct types, or a distinct and its base | compile time | type error `E0308` |
| Using an operator the base does not support (`Decimal * Decimal`, `String + String`) | compile time | trait-bound error |
| A bad `distinct!` declaration (missing `is new`, no base, no `;`) | compile time | macro error naming the problem |
| Range or overflow in closed arithmetic | run time | depends on the base: ranged panics, decimal panics, modular wraps, primitives follow Rust |
| Anything else | never | the wrapper adds no checks of its own |

A bad declaration gets a message that tells you what the macro expected, for
example "expected `type Meters is new Base;`".

## Representation and cost

`Distinct<B, Tag>` is `#[repr(transparent)]` over `B`, and the tag is held in
a `PhantomData<fn() -> Tag>`. It has the size, alignment and ABI of `B`.
There is no allocation, no runtime tag and no `unsafe`. The tag never
appears at run time, apart from `Debug`, which prints the declared name, so
the operators compile to the same code as the base's.

`Send`, `Sync`, `Copy` and `Hash` do not depend on the tag, because the tag
sits behind `fn() -> Tag`.

The crate is `no_std`, and so is the macro's output.

## Patterns

### Units that must not mix

Keep the base as a decimal for exact values, make each unit a distinct type,
and make every conversion an explicit function. The only way from feet to
metres is the function, so the factor is written once:

```rust
use adars::{distinct, Decimal};

distinct! {
    pub type Meters is new Decimal<9, 3>;
    pub type Feet is new Decimal<9, 3>;
}

/// One foot is exactly 0.3048 metres.
const METRES_PER_FOOT: Decimal<5, 4> = Decimal::lit("0.3048");

fn to_meters(f: Feet) -> Meters {
    // Rounded to the nearest millimetre, half away from zero.
    Meters(f.0.mul_round(METRES_PER_FOOT).expect("fits in Decimal<9, 3>"))
}

fn clearance(altitude: Meters, terrain: Meters) -> Meters {
    altitude - terrain
}

let altitude = Feet(Decimal::lit("1000.000"));
let terrain = Meters(Decimal::lit("300.000"));
assert_eq!(clearance(to_meters(altitude), terrain).to_string(), "4.800");
// clearance(altitude, terrain)   // does not compile: Feet is not Meters
```

The flight example from the start now has only one way to compile, and the
answer is 4.8 m, not 700.

### Identifiers that must not mix

Distinct identifiers cost one line each. They hash, compare and format as
their base, and nobody can add two of them by mistake... except that
`Distinct<u64, _>` does implement `+`. If ids should not support arithmetic
at all, see the pitfalls.

```rust
use std::collections::HashMap;
use adars::distinct;

distinct! {
    pub type UserId is new u64;
    pub type OrderId is new u64;
}

struct Shop {
    owners: HashMap<OrderId, UserId>,
}

impl Shop {
    fn owner_of(&self, order: OrderId) -> Option<UserId> {
        self.owners.get(&order).copied()
    }
}

let mut shop = Shop { owners: HashMap::new() };
shop.owners.insert(OrderId(1001), UserId(7));

assert_eq!(shop.owner_of(OrderId(1001)), Some(UserId(7)));
assert_eq!(shop.owner_of(OrderId(7)), None);
// shop.owner_of(UserId(7))   // does not compile
```

### Money in more than one currency

Amounts in different currencies share a representation and must not be
added. Distinct decimal types make that a compile error, and the
conversion between them is the one place that holds the exchange rate:

```rust
use adars::{distinct, Decimal};

distinct! {
    pub type Usd is new Decimal<12, 2>;
    pub type Eur is new Decimal<12, 2>;
}

type Rate = Decimal<8, 6>;

fn eur_to_usd(amount: Eur, rate: Rate) -> Usd {
    Usd(amount.0.mul_round(rate).expect("amount fits"))
}

let invoice = [Eur(Decimal::lit("19.99")), Eur(Decimal::lit("5.01"))];
let eur_total: Eur = invoice.into_iter().sum();
assert_eq!(eur_total.to_string(), "25.00");

let usd_total = eur_to_usd(eur_total, Rate::lit("1.083400"));
assert_eq!(usd_total.to_string(), "27.09");
// usd_total + eur_total   // does not compile
```

### Checked values with their own name

A distinct ranged type is a checked quantity whose `+` panics when it leaves
the range. This suits an index such as a floor or a board row, where an
overflow is a bug in the caller:

```rust
use adars::{distinct, RangedU8};

distinct! { pub type Row is new RangedU8<1, 8>; }

fn up(r: Row) -> Option<Row> {
    // Where going out of range is normal, check first.
    (r.get() < 8).then(|| r + Row(RangedU8::lit::<1>()))
}

assert_eq!(up(Row(RangedU8::lit::<7>())), Some(Row(RangedU8::lit::<8>())));
assert_eq!(up(Row(RangedU8::lit::<8>())), None);
```

## Giving your own type closed arithmetic

If the base is a type of your own, implement `ClosedAdd`, `ClosedMul` or
`ClosedNeg` for it, and every distinct type over it gets the operators:

```rust
use adars::{distinct, ClosedAdd};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cents(i64);

impl ClosedAdd for Cents {
    fn closed_add(self, rhs: Self) -> Self {
        Cents(self.0 + rhs.0)
    }
    fn closed_sub(self, rhs: Self) -> Self {
        Cents(self.0 - rhs.0)
    }
}

distinct! { pub type Tip is new Cents; }

let total = Tip(Cents(150)) + Tip(Cents(75));
assert_eq!(total, Tip(Cents(225)));
let mut running = Tip(Cents(0));
running += total;
assert_eq!(running.0, Cents(225));
```

A base with no closed operators still works as a distinct type, with the
traits it does have:

```rust
use adars::distinct;

distinct! { pub type Name is new String; }

let n = Name("Ada".to_string());
assert_eq!(n.len(), 3);     // String::len through Deref
assert_eq!(n.clone(), n);
```

## Pitfalls and limits

- **The tuple field is public.** `Meters(x).0` and `into_inner` are the
  escape hatch, and anyone can write `Feet(m.0)` to convert without a
  factor. Keep conversions in named functions and treat a raw `.0` outside
  them as a code-review flag.
- **A distinct type is not a unit system.** Closed `Mul` on `f64`, `u32` and
  ranged bases means `Meters * Meters` is `Meters`. There is no `Meters /
  Seconds = MetersPerSecond`. For derived dimensions use a units crate.
- **Arithmetic comes with the base.** A distinct `u64` id can be added,
  subtracted and multiplied. If ids should be opaque, make the base a type
  with no closed operators, such as a tiny struct of your own: `struct Raw(u64);`
  with `Copy`, `Eq` and `Hash` derived.
- **Mixed-base arithmetic is not provided.** There is no `Meters + Decimal`
  and no `Count * f64`. Convert first.
- **`Deref` leaks base results.** Methods called through `Deref` return base
  types. Wrap results again where the type matters.
- **Hidden generic noise in errors.** Type errors mention
  `Distinct<_, __adars_distinct_Meters>`. The tag name contains the declared
  name, so read it as `Meters`.
- **`Mul<i64>` and `Div<i64>` need a base that has them.** Decimal and `i64`
  do. Ranged, modular and the other primitive bases do not.
- **Same name twice in one module is an error.** The generated tag and
  constructor would collide.
- **The macro does not take generics or `where` clauses.** Declare one
  concrete type per line.

## Compared with other approaches

| Approach | How it differs |
|----------|----------------|
| Hand-written newtype (`struct Meters(f64);`) | Same safety and the same layout. You write each trait impl and each operator yourself, or give up on `meters + meters`. `distinct!` generates them from the base. |
| [`derive_more`](https://crates.io/crates/derive_more) | Derives `Add`, `Display`, `From`, `Deref` and more for a struct you declare. It saves the boilerplate for a newtype you still write by hand. `distinct!` has no struct, only a declaration and a base. |
| [`nutype`](https://crates.io/crates/nutype) | A newtype with validation and sanitisation, aimed at constructors that reject bad values. A distinct type has no validation of its own: put that in the base, for example a [ranged](ranged.md) type. |
| [`uom`](https://crates.io/crates/uom), [`dimensioned`](https://crates.io/crates/dimensioned) | Full units of measure, where multiplying lengths gives areas and dividing by time gives speeds. Far more power, and far more type machinery. `distinct!` only keeps types apart, with no dimensional rules. |

Choose `distinct!` when the question is "must these two never be confused",
and a units crate when the question is "what unit is this product".

## Cheat sheet

| Task | Code |
|------|------|
| Declare | `distinct! { pub type Meters is new Decimal<9, 3>; }` |
| Convert in | `Meters(x)`, `Meters::new(x)`, `"1.5".parse::<Meters>()` |
| Convert out | `m.0`, `m.into_inner()` |
| Call a base method | `m.is_negative()` (via `Deref`) |
| Add, subtract | `a + b`, `a - b`, `a += b`, `a -= b` (needs `ClosedAdd`) |
| Multiply | `a * b`, `a *= b` (needs `ClosedMul`; not for decimals) |
| Negate | `-a` (needs `ClosedNeg`) |
| Scale | `a * 3`, `a / 3` for bases with `Mul<i64>` and `Div<i64>` |
| Sum | `iter.sum::<Meters>()` |
| Compare, hash, order | `==`, `<`, `HashMap<Meters, _>` |
| Index an array | `DArray<Floor, T, N>` when the base is `Discrete` |
| Pack in a layout | a `#[layout]` field when the base is `BitField` |
| Print | `{}` prints the base, `{:?}` prints `Meters(...)` |
| Your own base type | implement `ClosedAdd`, `ClosedMul`, `ClosedNeg` |
