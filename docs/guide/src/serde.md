# Serde: checked at the boundary

A range, a precision or a predicate is only worth something if no value
can get around it. The usual way around is the wire: a JSON field that
arrives as `70000` for a port, `150` for a percentage or `10.005` for an
amount in cents. With the `serde` feature, adars types are checked while
they are deserialized, so a struct that holds them cannot be built from
bad data.

```toml
[dependencies]
adars = { version = "0.1", features = ["serde"] }
```

The feature is off by default and adds `serde` (without its derive) as the
only dependency. It works without `std`.

## What each type looks like on the wire

| Type | Serialized as | Deserializing fails when |
|------|---------------|--------------------------|
| `RangedU16<1, 4094>` and the other ranged types | the integer | outside `MIN ..= MAX`, or not an integer of the base type |
| `ModU8<200>` and the other modular types | the integer | `>= M`: data is checked, never reduced |
| `Decimal<D, S>`, `WideDecimal<D, S>` | a string, `"19.99"`, in human-readable formats; the raw scaled integer in binary formats | more fractional digits than `S`, more digits than `D`, or not a number |
| `Distinct<B, T>` (`distinct!` types) | `B` | `B` fails |
| `DArray<I, T, N>` | a sequence of `N` elements, in `I`'s order | not exactly `N` elements, or an element fails |
| `subtype!` types | the base, through `#[serde(try_from, into)]` (below) | the predicate fails |

A decimal is written as a string because that is the only form every
reader keeps exact: a JSON number goes through `f64` in most parsers. It
reads all three forms:

- a string, `"19.99"`: exact for any value;
- an integer, `20`: whole units, so `20` is `20.00`, not 20 cents;
- a float, `19.99`: read through the shortest decimal form of the `f64`,
  which is the text that was written for any number up to 15 significant
  digits. `0.07` is `0.07`, not `0.07000000000000000666`. A float with too
  many decimals is an error, as text is.

For `WideDecimal` amounts with more than 15 significant digits, send
strings: the float has already lost digits before adars sees it.

### When the protocol says "number"

Some wire formats have already fixed an amount as a JSON number, and the
other side will not accept a string. Put `adars::serde_number` on those
fields (and `adars::serde_number::option` on `Option` fields):

```rust
use adars::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Charge {
    #[serde(with = "adars::serde_number")]
    amount_eur: Decimal<12, 2>,
}

let c: Charge = serde_json::from_str(r#"{"amount_eur": 0.07}"#).unwrap();
assert_eq!(c.amount_eur.raw(), 7);                       // 7 cents, exactly
assert_eq!(serde_json::to_string(&c).unwrap(), r#"{"amount_eur":0.07}"#);
```

The number written is the `f64` whose shortest form is the value's digits,
so any reader that parses floats normally gets the same amount back. When
no such `f64` exists, because the value has more significant digits than
about 15, serializing fails and says to use a string. It never sends an
approximation. A `Decimal` with at most 15 digits always fits.

## A whole record

```rust
use adars::{DArray, Decimal, Discrete, RangedU16, WideDecimal, distinct, subtype};
use serde::{Deserialize, Serialize};

type Vlan = RangedU16<1, 4094>;

distinct! {
    pub type Eur is new Decimal<12, 2>;
}

subtype! {
    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(try_from = "RangedU16<0, 100>", into = "RangedU16<0, 100>")]
    pub subtype EvenPercent is RangedU16<0, 100> where |p| p.get() % 2 == 0;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete, Serialize, Deserialize)]
enum Shift { Early, Late, Night }

#[derive(Debug, Serialize, Deserialize)]
struct Order {
    vlan: Vlan,
    price: Eur,
    discount: EvenPercent,
    near: WideDecimal<36, 24>,
    staff: DArray<Shift, u8, 3>,
}

let o: Order = serde_json::from_str(r#"{
    "vlan": 10, "price": "12.50", "discount": 20,
    "near": "1.5", "staff": [2, 3, 1]
}"#).unwrap();
assert_eq!(o.near.raw(), 1_500_000_000_000_000_000_000_000);
assert_eq!(o.staff[Shift::Night], 1);
assert_eq!(
    serde_json::to_string(&o).unwrap(),
    r#"{"vlan":10,"price":"12.50","discount":20,"near":"1.500000000000000000000000","staff":[2,3,1]}"#
);

let bad = |json: &str| serde_json::from_str::<Order>(json).unwrap_err().to_string();
let ok = r#""price": "12.50", "discount": 20, "near": "1", "staff": [1, 1, 1]"#;
assert!(bad(&format!(r#"{{"vlan": 5000, {ok}}}"#)).contains("not in range 1 ..= 4094"));
assert!(bad(r#"{"vlan": 1, "price": 10.005, "discount": 20, "near": "1", "staff": [1, 1, 1]}"#)
    .contains("more fractional digits"));
assert!(bad(r#"{"vlan": 1, "price": "1", "discount": 21, "near": "1", "staff": [1, 1, 1]}"#)
    .contains("fails the predicate of subtype EvenPercent"));
assert!(bad(r#"{"vlan": 1, "price": "1", "discount": 20, "near": "1", "staff": [1, 1]}"#)
    .contains("expected a sequence of 3 elements"));
```

## Subtypes

`subtype!` cannot add serde impls itself: it does not know whether your
base type supports serde. It does provide `TryFrom<Base>` and
`From<Subtype> for Base`, which is what serde's container attributes need,
so two lines on the declaration are enough, as in `EvenPercent` above:

```rust,ignore
#[derive(Clone, Serialize, Deserialize)]
#[serde(try_from = "Base", into = "Base")]
```

`into` needs the subtype to be `Clone`.

## Enums and `#[layout]` records

A `#[derive(Discrete)]` enum or a `#[layout]` struct is your own type:
derive `Serialize` and `Deserialize` on it as usual. A `#[layout]` record
is then serialized field by field. To send its packed form instead, use
`to_bits` and `from_bits` at the boundary, or the `try_from` / `into`
attributes through a small wrapper.
