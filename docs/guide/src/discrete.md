# Discrete types and enum-indexed arrays

Many values in a program come from a small, fixed set: days of the week,
traffic light colours, a board's rows and columns, a protocol's states.
This chapter covers the `Discrete` trait, which names that idea, and
`DArray`, an array you index with such a value instead of a `usize`.

## The problem: parallel arrays and hand-written lists

Say you keep working hours per weekday. The usual Rust answer is an array
and a cast:

```rust
#[derive(Clone, Copy)]
enum Day { Mon, Tue, Wed, Thu, Fri, Sat, Sun }

const DAYS: [Day; 7] =
    [Day::Mon, Day::Tue, Day::Wed, Day::Thu, Day::Fri, Day::Sat, Day::Sun];

let mut hours = [0u32; 7];
hours[Day::Tue as usize] = 8;

// Somebody inserts a variant: `Holiday` between Fri and Sat.
// `Sat as usize` is now 6, `Sun as usize` is 7, and `hours` has 7 slots.
```

Now add the variant for real and see what the compiler says:

```rust,should_panic
#[derive(Clone, Copy)]
enum Day { Mon, Tue, Wed, Thu, Fri, Holiday, Sat, Sun }

fn log_hours(hours: &mut [u32; 7], day: Day, h: u32) {
    hours[day as usize] = h; // compiles; panics for Sun
}

let mut hours = [0u32; 7];
log_hours(&mut hours, Day::Sun, 4);
```

```text
index out of bounds: the len is 7 but the index is 7
```

That one at least fails loudly. The quieter version is the hand-written
list of all variants. `DAYS` above has seven entries and still compiles
after `Holiday` is added, so every loop over `DAYS` silently skips the new
day. A third form: you reorder variants and an `as usize` index now means a
different day, with no error anywhere.

These are three separate bugs with one cause. The array length, the list
of variants and the cast are all facts about the enum that you repeat by
hand, and nothing ties them back to it.

## The Ada idea

In Ada, an enumeration is a *discrete type*: a finite, ordered set of
values. Every discrete type has built-in attributes, written with a
tick: `Day'First` and `Day'Last` are the smallest and largest value,
`Day'Succ (X)` and `Day'Pred (X)` are the neighbours of `X`, `Day'Pos (X)`
is the position of `X` counting from zero, `Day'Val (N)` goes back from a
position to a value, and `Day'Range` is the range `Day'First .. Day'Last`
that you can loop over. Integer ranges and booleans are discrete types too.

The second half of the idea is that an array may be indexed by any discrete
type: `array (Day) of Hours`. The array has exactly one slot per day,
indexing needs no cast, and adding a day to the type grows the array.

`adars` gives you both halves. The `Discrete` trait carries the attributes,
and `DArray<I, T, N>` is the array.

## Basics

Derive `Discrete` on a fieldless enum. The enum also needs `Copy` and `Ord`
(and in practice `Clone`, `PartialEq` and `Eq`, which `Ord` requires):

```rust
use adars::{DArray, Discrete};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Day { Mon, Tue, Wed, Thu, Fri, Sat, Sun }

let mut hours: DArray<Day, u32, 7> = DArray::filled(0);
hours[Day::Tue] = 8;
hours[Day::Sat] += 3;

assert_eq!(hours[Day::Tue], 8);
assert_eq!(Day::COUNT, 7);
assert_eq!(hours.iter().map(|(_, h)| *h).sum::<u32>(), 11);
```

There is no cast and no way to index out of bounds: every `Day` has a
slot. The `7` is written out, but it is checked against `Day::COUNT` while
compiling (see [what is checked when](#what-is-checked-when)).

Position follows declaration order, so the order of the variants is the
order of the type. `Discrete` asks that `Ord` agrees with it, and the
derive refuses enums with explicit discriminants for that reason.

## The `Discrete` trait

```text
pub trait Discrete: Copy + Ord + Sized {
    const COUNT: usize;
    fn index(self) -> usize;
    fn from_index(index: usize) -> Option<Self>;

    // provided
    fn first() -> Self;
    fn last() -> Self;
    fn succ(self) -> Option<Self>;
    fn pred(self) -> Option<Self>;
    fn range() -> DiscreteRange<Self>;
    fn to(self, last: Self) -> DiscreteRange<Self>;
}
```

`COUNT`, `index` and `from_index` are what an implementation provides. The
rest come for free. Here is each one against the Ada attribute it mirrors.

### Position and value: `index`, `from_index`, `COUNT`

`index` is `'Pos`, zero based. `from_index` is `'Val`, but returns `None`
for a position that does not exist instead of raising an error. `COUNT` is
the number of values (`'Range_Length`).

```rust
use adars::Discrete;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Day { Mon, Tue, Wed, Thu, Fri, Sat, Sun }

assert_eq!(Day::COUNT, 7);
assert_eq!(Day::Thu.index(), 3);
assert_eq!(Day::from_index(4), Some(Day::Fri));
assert_eq!(Day::from_index(7), None);
```

### Ends and neighbours: `first`, `last`, `succ`, `pred`

`first` and `last` are `'First` and `'Last`. `succ` and `pred` are
`'Succ` and `'Pred`. Where Ada raises `Constraint_Error` for the successor
of the last value, these return `None`, so you handle the edge with
ordinary Rust:

```rust
use adars::Discrete;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Day { Mon, Tue, Wed, Thu, Fri, Sat, Sun }

assert_eq!(Day::first(), Day::Mon);
assert_eq!(Day::last(), Day::Sun);
assert_eq!(Day::Mon.succ(), Some(Day::Tue));
assert_eq!(Day::Mon.pred(), None);
assert_eq!(Day::Sun.succ(), None);

// Wrap around by hand when that is what you want.
let next = Day::Sun.succ().unwrap_or(Day::first());
assert_eq!(next, Day::Mon);
```

`first` and `last` panic if the type has no values at all. An empty enum
cannot be constructed, and a derived `Discrete` on one is of little use, so
this only matters for a hand-written implementation.

### Iterating every value: `range`

`T::range()` is `T'Range`: every value in order. It replaces the
hand-maintained `DAYS` array:

```rust
use adars::Discrete;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Day { Mon, Tue, Wed, Thu, Fri, Sat, Sun }

let names: Vec<String> = Day::range().map(|d| format!("{d:?}")).collect();
assert_eq!(names.len(), Day::COUNT);
assert_eq!(names[0], "Mon");

// Double ended: the last value comes off the back.
assert_eq!(Day::range().next_back(), Some(Day::Sun));
```

### Sub-ranges: `to` and `DiscreteRange`

`a.to(b)` is Ada's `A .. B`: the inclusive range from `a` to `b`. If `b`
comes before `a` the range is empty, as in Ada. Both `range()` and `to()`
return a `DiscreteRange<T>`.

```rust
use adars::Discrete;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Day { Mon, Tue, Wed, Thu, Fri, Sat, Sun }

let work: Vec<Day> = Day::Mon.to(Day::Fri).collect();
assert_eq!(work, [Day::Mon, Day::Tue, Day::Wed, Day::Thu, Day::Fri]);

assert_eq!(Day::Fri.to(Day::Mon).count(), 0); // reversed bounds: empty
```

A `DiscreteRange` is `Copy`, and it is an iterator in both directions with
an exact length: it implements `Iterator`, `DoubleEndedIterator`,
`ExactSizeIterator` and `FusedIterator`. It adds three methods:

- `contains(value)` is Ada's membership test `X in A .. B`.
- `is_empty()` says whether no values are left.
- `DiscreteRange::new(first, last)` is the constructor behind `to`.

```rust
use adars::{Discrete, DiscreteRange};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Day { Mon, Tue, Wed, Thu, Fri, Sat, Sun }

let weekend = Day::Sat.to(Day::Sun);
assert!(weekend.contains(Day::Sun));
assert!(!weekend.contains(Day::Mon));
assert_eq!(weekend.len(), 2);
assert!(!weekend.is_empty());

// Backwards.
let rev: Vec<Day> = weekend.rev().collect();
assert_eq!(rev, [Day::Sun, Day::Sat]);

// The constructor behind `to`.
assert_eq!(DiscreteRange::new(Day::Mon, Day::Tue).count(), 2);
```

Iterating advances the range itself, so `for` over a range variable uses it
up. Because a range is `Copy`, you can still test `contains` on the copy you
kept, as the example does.

## Which types are discrete

| Type | Values | Order of `index` |
|------|--------|------------------|
| A fieldless enum with `#[derive(Discrete)]` | one per variant | declaration order |
| `bool` | 2 | `false`, `true` |
| `u8`, `i8`, `u16`, `i16` | 256 or 65 536 | numeric order; `index` of `i8::MIN` is 0 |
| `RangedU8<MIN, MAX>` and the other ranged types | `MAX - MIN + 1` | numeric order, `MIN` at 0 |
| `ModU8<M>` and the other modular types | `M` | `0..M` |
| `(A, B)` and `(A, B, C)` | product of the parts | lexicographic |
| `Distinct<B, Tag>` over a discrete `B` | as `B` | as `B` |

There is no impl for `u32`, `i32`, `u64` or `i64`: indexing four billion
slots is never what you want, and the trait's `COUNT` is a `usize`. Use a
[ranged type](ranged.md) for those. `char` has no impl either.

### Ranged and modular integers

A ranged integer is the usual way to index with numbers. The index starts
at the lower bound, so no `- 1` arithmetic appears in your code:

```rust
use adars::{DArray, Discrete, RangedI8, RangedU8};

// Floors from -2 (basement) to 10.
type Floor = RangedI8<-2, 10>;
assert_eq!(Floor::COUNT, 13);
assert_eq!(Floor::first(), -2);
assert_eq!(Floor::lit::<0>().index(), 2);
assert_eq!(Floor::LAST.succ(), None);

// A DArray indexed 1..=5 by value, not by offset.
type Lane = RangedU8<1, 5>;
let mut lap_count: DArray<Lane, u32, 5> = DArray::default();
lap_count[Lane::lit::<3>()] += 1;
assert_eq!(lap_count.as_slice(), &[0, 0, 1, 0, 0]);
```

Modular types are discrete too, which is handy for ring buffers. `Hour`
below has 24 slots, and `ModU8::new` rejects 24:

```rust
use adars::{DArray, ModU8};

type Hour = ModU8<24>;
let mut calls: DArray<Hour, u32, 24> = DArray::default();
calls[Hour::lit::<23>()] += 1;
assert_eq!(calls[Hour::lit::<23>()], 1);
assert!(Hour::new(24).is_err());
```

### The small primitives

`bool`, `u8`, `i8`, `u16` and `i16` are discrete so that they index arrays
directly. `u8` gives you a 256-slot table, which is exactly a byte-keyed
lookup table:

```rust
use adars::{DArray, Discrete};

let mut seen: DArray<u8, u32, 256> = DArray::default();
for b in b"hello" {
    seen[*b] += 1;
}
assert_eq!(seen[b'l'], 2);
assert_eq!(seen[b'z'], 0);

// Signed types start at their minimum.
assert_eq!(i8::first(), -128);
assert_eq!((-128i8).index(), 0);
assert_eq!(0i8.index(), 128);

let mut flags: DArray<bool, &str, 2> = DArray::from_array(["off", "on"]);
flags[true] = "enabled";
assert_eq!(flags[false], "off");
```

### Tuples are multi-dimensional indices

A pair of discrete types is a discrete type with `A::COUNT * B::COUNT`
values, in lexicographic order (the first component varies slowest). A
triple works the same way. So `DArray<(Row, Col), T, N>` is a
two-dimensional array with `N = Row::COUNT * Col::COUNT`:

```rust
use adars::{DArray, Discrete};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Row { A, B, C }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Col { Left, Mid, Right }

assert_eq!(<(Row, Col)>::COUNT, 9);
assert_eq!((Row::B, Col::Left).index(), 3);
assert_eq!(<(Row, Col)>::from_index(8), Some((Row::C, Col::Right)));
assert_eq!((Row::A, Col::Right).succ(), Some((Row::B, Col::Left)));

let mut grid: DArray<(Row, Col), char, 9> = DArray::filled('.');
grid[(Row::B, Col::Mid)] = 'X';
assert_eq!(grid.iter().filter(|(_, c)| **c == 'X').count(), 1);
```

The elements of a triple are indexed `(a, b, c)`:

```rust
use adars::{DArray, Discrete};

let mut cube: DArray<(bool, bool, bool), u8, 8> = DArray::default();
cube[(true, false, true)] = 5;
assert_eq!((true, false, true).index(), 0b101);
assert_eq!(cube.as_slice()[5], 5);
```

For more dimensions, nest: `((A, B), (C, D))` is discrete because each pair
is. The index math is plain multiplication, done on every access. You
trade one multiply and add per dimension for the type safety.

## Writing your own `Discrete`

You rarely need to, because the derive and the existing impls cover enums
and integer ranges. A manual implementation is three items. It must be a
bijection with `0..COUNT` and must agree with `Ord`:

```rust
use adars::{DArray, Discrete};

/// A suit that Ord sorts in bridge order, written by hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Suit { Clubs, Diamonds, Hearts, Spades }

impl Discrete for Suit {
    const COUNT: usize = 4;
    fn index(self) -> usize { self as usize }
    fn from_index(i: usize) -> Option<Self> {
        [Suit::Clubs, Suit::Diamonds, Suit::Hearts, Suit::Spades].get(i).copied()
    }
}

let mut tricks: DArray<Suit, u8, 4> = DArray::default();
tricks[Suit::Hearts] = 3;
assert_eq!(Suit::last(), Suit::Spades);
```

A manual implementation is where the contract can be broken. Nothing checks
that `from_index(index(x)) == Some(x)`. If you break it, `DArray::from_fn`
panics with `Discrete::from_index broke its contract` or indexing returns
the wrong slot. The derive cannot break it.

## `DArray<I, T, N>`

`DArray` is a `[T; N]` that is indexed by `I`. It stores the array inline,
and `I` appears only as a phantom marker, so a `DArray<Day, u32, 7>` is the
same size as `[u32; 7]`.

### Building one

| Constructor | Meaning (Ada) | Needs |
|-------------|----------------|-------|
| `DArray::from_fn(\|i\| ..)` | `(for X in I => F (X))` | nothing |
| `DArray::filled(v)` | `(others => V)` | `T: Clone` |
| `DArray::from_array([..])` | an array aggregate | nothing |
| `DArray::default()` | all default values | `T: Default` |

```rust
use adars::{DArray, Discrete};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Day { Mon, Tue, Wed, Thu, Fri, Sat, Sun }

// From a function of the index.
let is_weekend: DArray<Day, bool, 7> = DArray::from_fn(|d| d >= Day::Sat);
assert!(is_weekend[Day::Sun]);
assert!(!is_weekend[Day::Fri]);

// The same value everywhere.
let zeros: DArray<Day, u32, 7> = DArray::filled(0);
assert_eq!(zeros.as_slice(), &[0; 7]);

// From a plain array: slots follow the order of the type.
let target = DArray::<Day, u32, 7>::from_array([8, 8, 8, 8, 6, 0, 0]);
assert_eq!(target[Day::Fri], 6);

// Default.
let d: DArray<Day, Option<u8>, 7> = DArray::default();
assert_eq!(d[Day::Mon], None);
```

`from_array` trusts you that the slots follow the type's order. It is the
one constructor where a wrong order is possible, so for a table of
data prefer `from_fn` with a `match`, which cannot be out of order:

```rust
use adars::{DArray, Discrete};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Day { Mon, Tue, Wed, Thu, Fri, Sat, Sun }

let rate: DArray<Day, u32, 7> = DArray::from_fn(|d| match d {
    Day::Sat => 150,
    Day::Sun => 200,
    _ => 100,
});
assert_eq!(rate[Day::Sat], 150);
```

Adding a `Holiday` variant to `Day` makes that `match` fail to compile
(non-exhaustive), and makes the `N = 7` fail to compile as well. That is
the point of the type.

### Indexing

`array[i]` and `array[i] = v` take an `I` by value. `Index` and `IndexMut`
are implemented for `I` only; `array[0usize]` does not compile. If you
need a position, use `as_slice()`.

### Iterating with the index

`iter()` yields `(I, &T)` pairs in order, and `iter_mut()` yields
`(I, &mut T)`. Both are double ended with an exact length. A `&DArray` is
`IntoIterator` with the same item, so `for (day, h) in &hours` works.

```rust
use adars::{DArray, Discrete};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Day { Mon, Tue, Wed, Thu, Fri, Sat, Sun }

let mut hours: DArray<Day, u32, 7> = DArray::filled(0);

for (d, h) in hours.iter_mut() {
    if d <= Day::Fri {
        *h = 8;
    }
}

let mut total = 0;
for (_day, h) in &hours {
    total += *h;
}
assert_eq!(total, 40);

let last_worked = hours.iter().rev().find(|(_, h)| **h > 0).map(|(d, _)| d);
assert_eq!(last_worked, Some(Day::Fri));
```

### Slices of a range

`slice(range)` is Ada's array slice `A (Mon .. Fri)`: a `&[T]` of the
elements whose index is in the range. `slice_mut` gives a `&mut [T]`. An
empty range gives an empty slice.

```rust
use adars::{DArray, Discrete};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Day { Mon, Tue, Wed, Thu, Fri, Sat, Sun }

let mut hours: DArray<Day, u32, 7> = DArray::filled(0);
hours.slice_mut(Day::Mon.to(Day::Fri)).fill(8);

assert_eq!(hours.slice(Day::Mon.to(Day::Fri)), &[8; 5]);
assert_eq!(hours.slice(Day::Sat.to(Day::Sun)), &[0, 0]);
assert_eq!(hours.slice(Day::Sun.to(Day::Mon)), &[] as &[u32]);
assert_eq!(hours.slice(Day::Mon.to(Day::Fri)).iter().sum::<u32>(), 40);
```

### Whole-array views and conversion

`as_slice` and `as_mut_slice` give the elements in the type's order.
`into_array` returns the `[T; N]`. `map` transforms every element and keeps
the index type:

```rust
use adars::{DArray, Discrete};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Light { Red, Green }

let wait: DArray<Light, u32, 2> = DArray::from_array([30, 45]);
let ms = wait.map(|s| s * 1000);
assert_eq!(ms[Light::Green], 45_000);
assert_eq!(ms.into_array(), [30_000, 45_000]);

let mut a: DArray<Light, u8, 2> = DArray::default();
a.as_mut_slice().swap(0, 1);
```

### Traits `DArray` implements

`Clone` and `Copy` (when `I` and `T` allow), `PartialEq`, `Eq`,
`PartialOrd`, `Ord` and `Hash` (comparing the slots in order), `Default`
(when `T: Default`), `Debug`, `Index<I>` and `IndexMut<I>`, and
`IntoIterator for &DArray`. `Debug` prints as a map from index to value:

```rust
use adars::{DArray, Discrete};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Light { Red, Green }

let a = DArray::<Light, u8, 2>::filled(1);
assert_eq!(format!("{a:?}"), "{Red: 1, Green: 1}");
assert_eq!(a, a.clone());
```

There is no `IntoIterator` for an owned `DArray` and no `iter_mut` through
`&mut DArray`. Call `iter_mut()`, or use `into_array()`.

## What is checked when

### While compiling

- **`N` equals `I::COUNT`.** `DArray::from_fn`, `filled`, `from_array` and
  `default` evaluate a constant assertion. Writing the wrong length is an
  error at the place that builds the array:

```rust,compile_fail
use adars::{DArray, Discrete};
// bool has 2 values, not 3.
let a: DArray<bool, u8, 3> = DArray::filled(0);
```

```text
error[E0080]: evaluation panicked: DArray: N must equal I::COUNT
```

  The check runs when you build a value, not when you only name the type.
  A `DArray<bool, u8, 3>` in a signature with no constructor call compiles.
  In practice a type that is never built does no harm.

- **Invalid index types.** `RangedU8<5, 1>` and `ModU8<0>` fail wherever
  they are used, `COUNT` included.
- **Derive restrictions.** `#[derive(Discrete)]` accepts only non-generic,
  fieldless enums without explicit discriminants. Anything else is a
  compile error from the macro:

```rust,compile_fail
use adars::Discrete;
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Code { Ok = 200, NotFound = 404 }
```

```text
error: variant `Ok` has an explicit discriminant; Discrete positions follow declaration order
```

The reason is that a derived `Ord` orders by discriminant, while `index`
uses declaration order. For `Ok = 200, NotFound = 404, Teapot = 1` the two
would disagree. If you need codes on the wire, keep the codes in a separate
`BitField` enum (see [representation clauses](layout.md)) or a `match`.

```rust,compile_fail
use adars::Discrete;
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Shape { Circle(u8), Square }
```

```text
error: variant `Circle` has fields; Discrete needs a fieldless enum
```

### While running

- `succ` and `pred` return `None` at the ends. `from_index` returns `None`
  past `COUNT`. No panic.
- `DArray` indexing with an `I` cannot go out of bounds. The underlying
  slice index is still bounds-checked, so a broken manual `Discrete` impl
  would panic with the ordinary `index out of bounds`, not read stray memory.
- `first` and `last` panic with `Discrete type has no values` on an empty
  type (only possible for a hand-written implementation).
- `from_fn` panics if the closure does, or with
  `Discrete::from_index broke its contract` for a broken manual impl.

### Never

Nothing in `Discrete` or `DArray` uses `unsafe`, and nothing allocates.
A `DArray` has the size and alignment of `[T; N]`. The `index` of a derived
enum is a `match` the optimiser turns into the discriminant for ordinary
enums, so `hours[Day::Tue]` compiles to the same load as `hours[1]`.
This is observed behaviour of the optimiser, not a guarantee.

## Patterns

### A weekly timetable

Hours worked per employee per day, with the weekly total and the busiest day
computed without any index arithmetic:

```rust
use adars::{DArray, Discrete};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Day { Mon, Tue, Wed, Thu, Fri, Sat, Sun }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Who { Ada, Grace }

struct Timetable {
    hours: DArray<(Who, Day), u8, 14>,
}

impl Timetable {
    fn new() -> Self {
        Timetable { hours: DArray::default() }
    }

    fn book(&mut self, who: Who, days: std::ops::RangeInclusive<Day>, h: u8) {
        for d in Day::range().filter(|d| days.contains(d)) {
            self.hours[(who, d)] = h;
        }
    }

    fn week_total(&self, who: Who) -> u32 {
        Day::range().map(|d| self.hours[(who, d)] as u32).sum()
    }

    fn busiest(&self) -> Day {
        Day::range()
            .max_by_key(|&d| Who::range().map(|w| self.hours[(w, d)] as u32).sum::<u32>())
            .unwrap()
    }
}

let mut t = Timetable::new();
t.book(Who::Ada, Day::Mon..=Day::Fri, 8);
t.book(Who::Grace, Day::Wed..=Day::Sat, 6);
t.book(Who::Grace, Day::Wed..=Day::Wed, 12);

assert_eq!(t.week_total(Who::Ada), 40);
assert_eq!(t.week_total(Who::Grace), 30);
assert_eq!(t.busiest(), Day::Wed);
```

`std::ops::RangeInclusive<Day>` works as the parameter because `Day` is
`Ord`; you could equally take a `DiscreteRange<Day>` and write
`for d in days`, which is shorter. The point is that `Day::range()` is
always the complete list, so a `Holiday` variant is visited automatically,
and `DArray<(Who, Day), u8, 14>` stops compiling until you write `16`.

### A game board indexed by (Row, Col)

```rust
use adars::{DArray, Discrete};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Row { Top, Middle, Bottom }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Col { Left, Centre, Right }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Cell { #[default] Empty, X, O }

type Pos = (Row, Col);
type Board = DArray<Pos, Cell, 9>;

fn winner(b: &Board) -> Option<Cell> {
    let lines: Vec<[Pos; 3]> = {
        let mut v = Vec::new();
        for r in Row::range() {
            v.push([(r, Col::Left), (r, Col::Centre), (r, Col::Right)]);
        }
        for c in Col::range() {
            v.push([(Row::Top, c), (Row::Middle, c), (Row::Bottom, c)]);
        }
        v.push([(Row::Top, Col::Left), (Row::Middle, Col::Centre), (Row::Bottom, Col::Right)]);
        v.push([(Row::Top, Col::Right), (Row::Middle, Col::Centre), (Row::Bottom, Col::Left)]);
        v
    };
    lines.into_iter().find_map(|[a, b2, c]| {
        let cell = b[a];
        (cell != Cell::Empty && cell == b[b2] && cell == b[c]).then_some(cell)
    })
}

let mut board: Board = DArray::default();
board[(Row::Top, Col::Left)] = Cell::X;
board[(Row::Middle, Col::Centre)] = Cell::X;
assert_eq!(winner(&board), None);
board[(Row::Bottom, Col::Right)] = Cell::X;
assert_eq!(winner(&board), Some(Cell::X));

// Every empty square, in reading order, with no index arithmetic.
let free: Vec<Pos> = board.iter().filter(|(_, c)| **c == Cell::Empty).map(|(p, _)| p).collect();
assert_eq!(free.len(), 6);
assert_eq!(free[0], (Row::Top, Col::Centre));
```

Because `Cell` implements `Default`, `DArray::default()` builds the empty
board. Row and column are separate types, so `board[(col, row)]` is a type
error and not a transposed move.

### A state machine table

A table indexed by `(State, Event)` gives the next state. The table is
built with `from_fn` and a `match`, so a new state or event cannot be
forgotten:

```rust
use adars::{DArray, Discrete};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum State { Closed, Listen, Established }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Event { Open, Connect, Close }

type Table = DArray<(State, Event), Option<State>, 9>;

fn build() -> Table {
    DArray::from_fn(|(s, e)| match (s, e) {
        (State::Closed, Event::Open) => Some(State::Listen),
        (State::Listen, Event::Connect) => Some(State::Established),
        (State::Listen | State::Established, Event::Close) => Some(State::Closed),
        _ => None,
    })
}

let t = build();
let mut s = State::Closed;
for e in [Event::Open, Event::Connect, Event::Open, Event::Close] {
    s = t[(s, e)].unwrap_or(s); // ignore events that do not apply
}
assert_eq!(s, State::Closed);

// How many transitions exist? Which states can never be left?
assert_eq!(t.iter().filter(|(_, n)| n.is_some()).count(), 4);
let sinks: Vec<State> = State::range()
    .filter(|&s| Event::range().all(|e| t[(s, e)].is_none()))
    .collect();
assert!(sinks.is_empty());
```

Because the table is data, you can ask questions about it (total
transitions, dead states) that a nest of `match` arms hides.

## Pitfalls and limits

- **`N` is written by hand.** Stable Rust cannot compute an array length
  from a trait constant, so you write `DArray<Day, u32, 7>`. It is checked,
  but only when a value is constructed. Use a type alias per table
  (`type Hours = DArray<Day, u32, 7>;`) so the number appears once.
- **Big tuples get big.** `(u16, u16)` has four billion values, so a
  `DArray` over it is not something you want to build. `COUNT` is a
  `usize` and is multiplied in a constant, so on a 32-bit target that
  product overflows and the build fails.
- **`u8` and `u16` are indexes, not ranges.** `DArray<u16, T, 65536>` is
  a real 65 536-slot array. A large `T` on the stack overflows it.
- **Enums only, and only fieldless ones.** Variants carrying data, generics
  and explicit discriminants are rejected by the derive. For an enum with
  data, map it to a fieldless "kind" enum and index by that.
- **`first` and `last` can panic** on an empty type, unlike `succ`
  and `pred`.
- **`Discrete` is a trait for `Copy + Ord` types.** A `String` key or a
  type that is not `Copy` cannot be an index. Use a `HashMap`.
- **No `u32`, `i32`, `u64`, `i64`, `usize` or `char` impl.** Use a
  ranged type, or write your own newtype and implement the trait.
- **A manual impl is trusted.** The derive is correct by construction; a
  manual one is as correct as you wrote it.
- **`DArray` is always dense.** Every slot exists. If most slots are
  empty, a map is smaller.

## Compared with other crates

These crates solve parts of the same problem. The summary is from their
documented purpose, so check their docs for details.

| Crate | What it gives you | Where adars differs |
|-------|-------------------|---------------------|
| `enum-map` | a map type with an enum key, stored as an array | `DArray` is the same shape. `adars` adds ranged and modular integers, tuples and `bool` as keys, and Ada-style ranges and slices. `enum-map` has a derive that supports more kinds of enums and a richer map API. |
| `strum` | derives such as `EnumIter` and `EnumCount` | iteration and a count, but no array. `Discrete::range()` and `COUNT` cover those two, and `DArray` replaces the array you would size with `EnumCount`. `strum` also has string conversions, which `adars` does not. |
| `enum-iterator` | iterate over all values of a type, including nested types and structs of enums | broader iteration than `Discrete`, which is fieldless enums and integers. It has no array type. |

Choose `adars` when you want ranged integers, modular integers and enums
treated the same way, or the Ada vocabulary. Choose `enum-map` when you
only need enum keys and its more flexible derive. Nothing stops you
using them together, since the `Discrete` derive and their derives are
independent.

## Cheat sheet

| Ada | adars | Notes |
|-----|-------|-------|
| `T'First` / `T'Last` | `T::first()` / `T::last()` | panic on an empty type |
| `T'Succ (X)` / `T'Pred (X)` | `x.succ()` / `x.pred()` | `None` at the ends |
| `T'Pos (X)` | `x.index()` | zero based |
| `T'Val (N)` | `T::from_index(n)` | `None` if out of range |
| `T'Range` | `T::range()` | `DiscreteRange<T>` |
| `A .. B` | `a.to(b)` | empty when `b < a` |
| `X in A .. B` | `a.to(b).contains(x)` | |
| `T'Range_Length` | `T::COUNT` | |
| `array (T) of E` | `DArray<T, E, N>` | `N == T::COUNT`, checked when built |
| `(others => V)` | `DArray::filled(v)` | |
| `(for X in T => F (X))` | `DArray::from_fn(\|x\| ..)` | |
| `A (L .. H)` | `a.slice(l.to(h))` | `slice_mut` for writes |
| `array (R, C) of E` | `DArray<(R, C), E, N>` | `N == R::COUNT * C::COUNT` |

Next: [subtypes with predicates](subtypes.md) cover values that must satisfy
a rule beyond their type, and [representation clauses](layout.md) put
discrete values into bit fields.
