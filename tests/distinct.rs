use std::collections::HashSet;

use adars::{BitField, DArray, Decimal, Discrete, ModU8, RangedI8, RangedU8, distinct, layout};

distinct! {
    pub type Meters is new Decimal<9, 3>;
    pub type Celsius is new Decimal<5, 1>;
    pub type Hour is new ModU8<24>;
    pub type Row is new RangedU8<1, 8>;
    /// Works for any base, even ones with few traits.
    pub type Name is new String;
    pub type Ratio is new f64;
}

#[test]
fn closed_arithmetic_on_decimal_and_modular_bases() {
    let a = Meters(Decimal::lit("1.250"));
    let mut b = Meters(Decimal::lit("0.750"));
    assert_eq!(a + b, Meters(Decimal::lit("2.000")));
    assert_eq!(a - b, Meters(Decimal::lit("0.500")));
    assert_eq!(-a, Meters(Decimal::lit("-1.250")));
    assert_eq!(a * 4, Meters(Decimal::lit("5.000")));
    assert_eq!(a / 2, Meters(Decimal::lit("0.625")));
    b += a;
    b -= Meters(Decimal::lit("1.000"));
    assert_eq!(b.to_string(), "1.000");
    let total: Meters = [a, b].into_iter().sum();
    assert_eq!(total.to_string(), "2.250");

    let late = Hour(ModU8::lit::<23>());
    assert_eq!(late + Hour(ModU8::lit::<2>()), Hour(ModU8::lit::<1>()));
    assert_eq!(late * late, Hour(ModU8::lit::<1>())); // 529 mod 24
}

#[test]
fn conversions_parsing_and_formatting() {
    let t: Celsius = "-4.5".parse().unwrap();
    assert_eq!(format!("{t}"), "-4.5");
    assert_eq!(format!("{t:?}"), "Celsius(Decimal<5, 1>(-4.5))");
    let raw: Decimal<5, 1> = t.into_inner();
    assert_eq!(raw, t.0);
    assert!(t.is_negative()); // Deref reaches base methods
    assert_eq!(Celsius::default().to_string(), "0.0");
}

#[test]
fn distinct_discrete_types_index_arrays() {
    assert_eq!(Row::COUNT, 8);
    assert_eq!(Row::first(), Row(RangedU8::lit::<1>()));
    let mut seen: DArray<Row, bool, 8> = DArray::default();
    seen[Row(RangedU8::lit::<8>())] = true;
    assert_eq!(seen.iter().filter(|(_, s)| **s).count(), 1);
    let set: HashSet<Row> = Row::range().collect();
    assert_eq!(set.len(), 8);
}

#[layout(u8)]
#[derive(Debug, PartialEq)]
struct Cell {
    #[bits(0..=3)]
    row: Row,
    #[bits(4..=7)]
    flags: ModU8<16>,
}

#[test]
fn distinct_types_in_layouts() {
    assert_eq!(Row::BITS, 4);
    let c = Cell {
        row: Row(RangedU8::lit::<5>()),
        flags: ModU8::lit::<0xA>(),
    };
    assert_eq!(Cell::from_bits(c.to_bits()).unwrap(), c);
    assert!(Cell::from_bits(0x00).is_err()); // row 0 is not in 1..=8
}

#[test]
fn bases_with_few_traits() {
    let n = Name("Ada".to_string());
    assert_eq!(n.len(), 3);
    assert_eq!(n.clone(), n);
    let r = Ratio(0.5);
    assert_eq!(r.0 * 2.0, 1.0);
    assert!(r == Ratio(0.5));
}

distinct! {
    pub type Floor is new RangedI8<-2, 10>;
    pub type Count is new u32;
}

#[test]
fn distinct_ranged_types_check_like_ada() {
    let f = Floor(RangedI8::lit::<9>());
    let one = Floor(RangedI8::lit::<1>());
    assert_eq!((f + one).get(), 10);
    assert_eq!((f - one).get(), 8);
    assert!(std::panic::catch_unwind(|| one - f).is_err()); // -8 is not a Floor
    assert_eq!((-one).get(), -1);
    let mut g = one;
    g += one;
    g *= one;
    assert_eq!(g.get(), 2);
    let err = std::panic::catch_unwind(|| f + one + one).unwrap_err();
    assert_eq!(
        err.downcast_ref::<String>().unwrap(),
        "range check failed: value 11 not in range -2 ..= 10"
    );
    assert!(std::panic::catch_unwind(|| -Floor(RangedI8::lit::<5>())).is_err());

    // Primitive bases use Rust's operators.
    assert_eq!(Count(3) * Count(4), Count(12));
    assert_eq!(Ratio(1.5) - Ratio(0.5), Ratio(1.0));
}
