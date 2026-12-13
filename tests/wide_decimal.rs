//! `WideDecimal`: exact results against Python's big integers
//! (tests/data/wide_decimal_cases.txt, from scripts/gen_wide_cases.py), plus
//! agreement with `Decimal` wherever both can hold the values.

use adars::{Decimal, DecimalError, WideDecimal};

fn expect(s: &str) -> Result<i128, DecimalError> {
    match s {
        "O" => Err(DecimalError::Overflow),
        "Z" => Err(DecimalError::DivisionByZero),
        n => Ok(n.parse().unwrap()),
    }
}

/// Run one case of combo `$a × $b -> $c`, in the generator's order.
macro_rules! combos {
    ($($i:literal: ($d1:literal, $s1:literal), ($d2:literal, $s2:literal) -> ($d3:literal, $s3:literal);)*) => {
        fn run(op: &str, case: usize, a: i128, b: i128) -> (Result<i128, DecimalError>, Result<i128, DecimalError>) {
            match case {
                $($i => {
                    let a = WideDecimal::<$d1, $s1>::from_raw(a).unwrap();
                    let b = WideDecimal::<$d2, $s2>::from_raw(b).unwrap();
                    let r = |x: Result<WideDecimal<$d3, $s3>, DecimalError>| x.map(WideDecimal::raw);
                    match op {
                        "mul" => (r(a.mul(b)), r(a.mul_round(b))),
                        "div" => (r(a.div(b)), r(a.div_round(b))),
                        "conv" => (r(a.convert()), r(a.round())),
                        _ => unreachable!(),
                    }
                })*
                _ => unreachable!(),
            }
        }
    };
}

combos! {
    0: (36, 24), (36, 24) -> (36, 24);
    1: (38, 18), (38, 18) -> (38, 18);
    2: (36, 24), (20, 4) -> (36, 24);
    3: (38, 38), (38, 38) -> (38, 38);
    4: (38, 0), (38, 38) -> (38, 0);
    5: (38, 0), (38, 0) -> (38, 0);
    6: (38, 18), (36, 24) -> (38, 38);
    7: (20, 4), (38, 30) -> (38, 2);
}

#[test]
fn matches_big_integer_reference() {
    let data = include_str!("data/wide_decimal_cases.txt");
    let mut n = 0;
    for line in data.lines() {
        let f: Vec<&str> = line.split(' ').collect();
        let (op, case) = (f[0], f[1].parse().unwrap());
        let (a, b) = (f[2].parse().unwrap(), f[3].parse().unwrap());
        let got = run(op, case, a, b);
        assert_eq!(got, (expect(f[4]), expect(f[5])), "{line}");
        n += 1;
    }
    assert_eq!(n, 1440);
}

type Near = WideDecimal<36, 24>;
type Max = WideDecimal<38, 0>;

#[test]
fn limits_and_add_sub_overflow() {
    assert_eq!(Max::MAX.to_string(), "9".repeat(38));
    assert_eq!(Max::MIN.to_string(), format!("-{}", "9".repeat(38)));
    // MAX - MIN passes i128::MAX: an error, not a wrap.
    assert_eq!(Max::MAX.checked_sub(Max::MIN), Err(DecimalError::Overflow));
    assert_eq!(Max::MAX.checked_add(Max::MAX), Err(DecimalError::Overflow));
    assert_eq!(
        Max::MAX.checked_add(Max::DELTA),
        Err(DecimalError::Overflow)
    );
    assert_eq!(
        Max::MAX.checked_add(-Max::DELTA).unwrap().raw(),
        10i128.pow(38) - 2
    );
    assert_eq!(Max::MAX.checked_mul_int(2), Err(DecimalError::Overflow));
    assert_eq!(
        Max::MAX.checked_mul_int(i128::MAX),
        Err(DecimalError::Overflow)
    );
    assert_eq!(
        Max::MAX.checked_div_int(0),
        Err(DecimalError::DivisionByZero)
    );
    assert_eq!((Max::MAX / -3).raw(), -(10i128.pow(38) - 1) / 3);
    assert_eq!(Max::from_int(i128::MAX), Err(DecimalError::Overflow));
    assert_eq!(Near::from_int(10i128.pow(12)), Err(DecimalError::Overflow));
    assert_eq!(
        Near::from_int(999_999_999_999).unwrap().trunc(),
        999_999_999_999
    );
}

#[test]
fn parse_and_display() {
    let v: Near = "-1_000.000000000000000000000001".parse().unwrap();
    assert_eq!(v.raw(), -(1000 * 10i128.pow(24) + 1));
    assert_eq!(v.to_string(), "-1000.000000000000000000000001");
    assert_eq!(format!("{v:>40}"), format!("{:>40}", v.to_string()));
    assert_eq!(format!("{:+}", -v), "+1000.000000000000000000000001");
    assert_eq!(
        Near::parse("1.0000000000000000000000001"),
        Err(DecimalError::TooPrecise)
    );
    assert_eq!(
        Near::parse("1.00000000000000000000000000").unwrap(),
        Near::from_int(1).unwrap()
    );
    assert_eq!(Near::parse("1000000000000"), Err(DecimalError::Overflow));
    assert_eq!(Near::parse("1.2.3"), Err(DecimalError::Syntax));
    assert_eq!(Near::parse(""), Err(DecimalError::Syntax));
    // 39 nines: past 10^38, and the digit loop must not overflow u128.
    assert_eq!(Max::parse(&"9".repeat(39)), Err(DecimalError::Overflow));
    assert_eq!(Max::parse(&"9".repeat(60)), Err(DecimalError::Overflow));
    assert_eq!(Max::parse(&"9".repeat(38)).unwrap(), Max::MAX);
    assert_eq!(
        WideDecimal::<38, 38>::parse("0.".to_string().add_nines(38))
            .unwrap()
            .raw(),
        10i128.pow(38) - 1
    );
    assert_eq!(
        format!("{:?}", Near::DELTA),
        "WideDecimal<36, 24>(0.000000000000000000000001)"
    );
    assert_eq!(Near::lit("2.5").to_f64(), 2.5);
    assert_eq!((-Near::lit("0.1")).to_f64(), -0.1);
    assert_eq!(Max::MAX.to_f64(), 1e38);
    assert_eq!(WideDecimal::<38, 38>::MAX.to_f64(), 1.0);
}

trait AddNines {
    fn add_nines(self, n: usize) -> &'static str;
}
impl AddNines for String {
    fn add_nines(self, n: usize) -> &'static str {
        Box::leak((self + &"9".repeat(n)).into_boxed_str())
    }
}

#[test]
fn agrees_with_decimal_on_shared_ground() {
    type M = Decimal<12, 2>;
    type R = Decimal<6, 4>;
    let samples = [
        "0",
        "0.01",
        "-0.01",
        "1",
        "-1",
        "12.34",
        "-99.99",
        "9999999999.99",
        "-9999999999.99",
        "123.45",
    ];
    let rates = [
        "0", "0.0001", "-0.0001", "1.0500", "-0.3333", "99.9999", "-99.9999", "0.5000",
    ];
    for a in samples {
        for b in rates {
            let (da, db) = (M::lit(a), R::lit(b));
            let (wa, wb) = (WideDecimal::from(da), WideDecimal::from(db));
            let dm: Result<M, _> = da.mul(db);
            let wm: Result<WideDecimal<12, 2>, _> = wa.mul(wb);
            assert_eq!(
                dm.map(|d| d.raw() as i128),
                wm.map(|w| w.raw()),
                "{a} * {b}"
            );
            let dm: Result<M, _> = da.mul_round(db);
            let wm: Result<WideDecimal<12, 2>, _> = wa.mul_round(wb);
            assert_eq!(
                dm.map(|d| d.raw() as i128),
                wm.map(|w| w.raw()),
                "{a} * {b} rounded"
            );
            let dd: Result<M, _> = da.div_round(db);
            let wd: Result<WideDecimal<12, 2>, _> = wa.div_round(wb);
            assert_eq!(
                dd.map(|d| d.raw() as i128),
                wd.map(|w| w.raw()),
                "{a} / {b}"
            );
            let dd: Result<R, _> = da.div(db);
            let wd: Result<WideDecimal<6, 4>, _> = wa.div(wb);
            assert_eq!(
                dd.map(|d| d.raw() as i128),
                wd.map(|w| w.raw()),
                "{a} / {b} as rate"
            );
        }
        let da = M::lit(a);
        assert_eq!(M::try_from(WideDecimal::from(da)), Ok(da));
    }
    assert_eq!(
        Decimal::<18, 0>::try_from(WideDecimal::<18, 0>::MAX).map(Decimal::raw),
        Ok(10i64.pow(18) - 1)
    );
}

#[test]
fn const_and_operators() {
    const FEE: Near = Near::lit("0.000000000000000000000001");
    const ONE: Near = Near::lit("1");
    let mut x = ONE;
    x -= FEE;
    x += FEE + FEE;
    assert_eq!(x, ONE + FEE);
    assert_eq!(-x, Near::ZERO - x);
    assert_eq!((x * 3).raw(), 3 * (10i128.pow(24) + 1));
    assert_eq!([ONE, FEE, FEE].iter().sum::<Near>(), ONE + FEE * 2);
    assert!((-ONE).is_negative());
    assert_eq!((-ONE).abs(), ONE);
    let r = std::panic::catch_unwind(|| Max::MAX + Max::DELTA).unwrap_err();
    assert!(r.downcast_ref::<String>().unwrap().contains("in `+`"));
}
