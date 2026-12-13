//! The `serde` feature: every type round-trips, and deserializing checks
//! the value. Run with `cargo test --features serde --test serde`.
#![cfg(feature = "serde")]

use adars::{
    DArray, Decimal, Discrete, ModU8, ModU64, RangedI8, RangedU16, RangedU64, RangedUsize,
    WideDecimal, distinct, subtype,
};
use serde::{Deserialize, Serialize};
use serde_json::{from_str, json, to_string};

type Vlan = RangedU16<1, 4094>;
type Money = Decimal<12, 2>;
type Near = WideDecimal<36, 24>;

fn err<T: for<'de> Deserialize<'de> + std::fmt::Debug>(text: &str) -> String {
    from_str::<T>(text).unwrap_err().to_string()
}

#[test]
fn ranged_is_its_integer_and_is_checked() {
    let v = Vlan::new(100).unwrap();
    assert_eq!(to_string(&v).unwrap(), "100");
    assert_eq!(from_str::<Vlan>("4094").unwrap().get(), 4094);
    assert!(err::<Vlan>("0").contains("value 0 not in range 1 ..= 4094"));
    assert!(err::<Vlan>("4095").contains("not in range"));
    assert!(err::<Vlan>("70000").contains("invalid value")); // not even a u16
    assert!(err::<Vlan>("\"12\"").contains("invalid type"));
    assert_eq!(from_str::<RangedI8<-5, 5>>("-5").unwrap().get(), -5);
    assert!(from_str::<RangedI8<-5, 5>>("-6").is_err());
    assert_eq!(
        from_str::<RangedU64<0, { u64::MAX }>>("18446744073709551615")
            .unwrap()
            .get(),
        u64::MAX
    );
    assert_eq!(from_str::<RangedUsize<0, 9>>("9").unwrap().get(), 9);
}

#[test]
fn modular_rejects_instead_of_wrapping() {
    type Seq = ModU8<200>;
    assert_eq!(to_string(&Seq::new(199).unwrap()).unwrap(), "199");
    assert_eq!(from_str::<Seq>("199").unwrap().get(), 199);
    assert!(err::<Seq>("200").contains("not in range"));
    assert_eq!(
        from_str::<ModU64<{ 1 << 64 }>>("18446744073709551615")
            .unwrap()
            .get(),
        u64::MAX
    );
}

#[test]
fn decimal_is_an_exact_string() {
    let m = Money::lit("19.99");
    assert_eq!(to_string(&m).unwrap(), "\"19.99\"");
    assert_eq!(to_string(&-Money::lit("0.05")).unwrap(), "\"-0.05\"");
    for text in ["\"19.99\"", "19.99", "\"19.990\"", "\"+19.99\""] {
        assert_eq!(from_str::<Money>(text).unwrap(), m, "{text}");
    }
    // Integers are whole units, not raw cents.
    assert_eq!(from_str::<Money>("20").unwrap(), Money::lit("20"));
    assert_eq!(from_str::<Money>("-3").unwrap(), Money::lit("-3"));
    // Never rounded: 10.005 is an error, whether text or number.
    assert!(err::<Money>("\"10.005\"").contains("more fractional digits"));
    assert!(err::<Money>("10.005").contains("more fractional digits"));
    // A float is read as the digits that were written, not its binary value.
    assert_eq!(from_str::<Money>("0.07").unwrap().raw(), 7);
    assert_eq!(
        from_str::<Money>("0.1").unwrap() + from_str("0.2").unwrap(),
        Money::lit("0.3")
    );
    assert!(err::<Money>("1e12").contains("exceeds the type's digits"));
    assert!(err::<Money>("1e300").contains("exceeds the type's digits"));
    assert!(err::<Money>("1e-300").contains("more fractional digits"));
    assert!(err::<Money>("10000000000000000000").contains("exceeds"));
    assert!(err::<Money>("\"12,50\"").contains("invalid decimal literal"));
    assert!(err::<Money>("true").contains("a decimal number or a string"));
}

#[test]
fn wide_decimal_keeps_every_digit() {
    let n = Near::lit("123456789.123456789012345678901234");
    let text = to_string(&n).unwrap();
    assert_eq!(text, "\"123456789.123456789012345678901234\"");
    assert_eq!(from_str::<Near>(&text).unwrap(), n);
    // The my_ledger case: 1.5 NEAR in yocto, exactly.
    assert_eq!(
        from_str::<Near>("\"1.5\"").unwrap().raw(),
        15 * 10i128.pow(23)
    );
    assert_eq!(from_str::<Near>("1.5").unwrap().raw(), 15 * 10i128.pow(23));
    assert_eq!(
        from_str::<Near>("1000").unwrap(),
        Near::from_int(1000).unwrap()
    );
    assert!(err::<Near>("\"1.0000000000000000000000001\"").contains("more fractional digits"));
}

#[test]
fn binary_formats_use_the_raw_integer() {
    let m = Money::lit("19.99");
    let bytes = bincode::serialize(&m).unwrap();
    assert_eq!(bytes, 1999i64.to_le_bytes());
    assert_eq!(bincode::deserialize::<Money>(&bytes).unwrap(), m);
    let too_big = bincode::serialize(&10i64.pow(13)).unwrap();
    assert!(bincode::deserialize::<Money>(&too_big).is_err());

    let n = Near::MAX;
    let bytes = bincode::serialize(&n).unwrap();
    assert_eq!(bytes, n.raw().to_le_bytes());
    assert_eq!(bincode::deserialize::<Near>(&bytes).unwrap(), n);
    let bad = bincode::serialize(&(10i128.pow(36))).unwrap();
    assert!(bincode::deserialize::<Near>(&bad).is_err());

    let v = bincode::serialize(&Vlan::new(7).unwrap()).unwrap();
    assert_eq!(bincode::deserialize::<Vlan>(&v).unwrap().get(), 7);
    assert!(bincode::deserialize::<Vlan>(&bincode::serialize(&0u16).unwrap()).is_err());
}

distinct! {
    pub type Eur is new Decimal<12, 2>;
    pub type Port is new RangedU16<1, 65535>;
}

#[test]
fn distinct_is_its_base() {
    let e = Eur(Decimal::lit("5.00"));
    assert_eq!(to_string(&e).unwrap(), "\"5.00\"");
    assert_eq!(from_str::<Eur>("5").unwrap(), e);
    assert_eq!(from_str::<Port>("8080").unwrap().get(), 8080);
    assert!(err::<Port>("0").contains("not in range"));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete, Serialize, Deserialize)]
enum Day {
    Mon,
    Tue,
    Wed,
}

#[test]
fn darray_is_a_sequence_of_exactly_n() {
    let a: DArray<Day, u32, 3> = DArray::from_fn(|d: Day| d.index() as u32 * 10);
    assert_eq!(to_string(&a).unwrap(), "[0,10,20]");
    assert_eq!(from_str::<DArray<Day, u32, 3>>("[0,10,20]").unwrap(), a);
    assert!(
        err::<DArray<Day, u32, 3>>("[1,2]")
            .contains("invalid length 2, expected a sequence of 3 elements")
    );
    assert!(err::<DArray<Day, u32, 3>>("[1,2,3,4]").contains("invalid length 4"));
    let b = bincode::serialize(&a).unwrap();
    assert_eq!(bincode::deserialize::<DArray<Day, u32, 3>>(&b).unwrap(), a);
    // Elements are checked too.
    assert!(from_str::<DArray<Day, Vlan, 3>>("[1,2,5000]").is_err());
}

// A subtype gets serde through serde's own `try_from` / `into`, which use
// the `TryFrom<Base>` and `From<Subtype>` impls that `subtype!` provides.
subtype! {
    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(try_from = "RangedU16<0, 100>", into = "RangedU16<0, 100>")]
    pub subtype EvenPercent is RangedU16<0, 100> where |p| p.get() % 2 == 0;
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Order {
    vlan: Vlan,
    price: Eur,
    amount: Near,
    discount: EvenPercent,
    weekdays: DArray<Day, Money, 3>,
}

#[test]
fn a_whole_record() {
    let o: Order = serde_json::from_value(json!({
        "vlan": 10,
        "price": "12.50",
        "amount": "0.000000000000000000000001",
        "discount": 20,
        "weekdays": ["1.00", 2, 3.5],
    }))
    .unwrap();
    assert_eq!(o.discount.get(), 20);
    assert_eq!(o.weekdays[Day::Wed], Money::lit("3.50"));
    let back = serde_json::to_value(&o).unwrap();
    assert_eq!(back["weekdays"], json!(["1.00", "2.00", "3.50"]));
    assert_eq!(back["discount"], json!(20));
    assert_eq!(serde_json::from_value::<Order>(back).unwrap(), o);

    let bad = |field: &str, v: serde_json::Value| {
        let mut j = serde_json::to_value(&o).unwrap();
        j[field] = v;
        serde_json::from_value::<Order>(j).unwrap_err().to_string()
    };
    assert!(bad("discount", json!(21)).contains("fails the predicate of subtype EvenPercent"));
    assert!(bad("discount", json!(150)).contains("not in range 0 ..= 100"));
    assert!(bad("vlan", json!(0)).contains("not in range 1 ..= 4094"));
    assert!(bad("price", json!(10.005)).contains("more fractional digits"));
}
