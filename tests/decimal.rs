use adars::{Decimal, DecimalError};

type Money = Decimal<12, 2>; // delta 0.01 digits 12
type Rate = Decimal<6, 4>; // delta 0.0001 digits 6
type Qty = Decimal<9, 3>;

#[test]
fn exact_decimal_arithmetic() {
    let a = Money::lit("0.10");
    let b = Money::lit("0.20");
    assert_eq!(a + b, Money::lit("0.30")); // no binary rounding
    assert_eq!((a - b).to_string(), "-0.10");
    assert_eq!(Money::lit("19.99") * 3, Money::lit("59.97"));
    assert_eq!(Money::lit("10.00") / 3, Money::lit("3.33")); // truncates
    assert_eq!(Money::lit("-10.00") / 3, Money::lit("-3.33"));
    let total: Money = ["1.25", "2.50", "3.75"]
        .iter()
        .map(|s| s.parse::<Money>().unwrap())
        .sum();
    assert_eq!(total, Money::lit("7.50"));
}

#[test]
fn parsing_is_exact_and_ada_style() {
    assert_eq!(
        Money::parse("1_000_000.5").unwrap().to_string(),
        "1000000.50"
    );
    assert_eq!(Money::parse("+7").unwrap().raw(), 700);
    assert_eq!(Money::parse("-0.05").unwrap().raw(), -5);
    assert_eq!(Money::parse("1.234"), Err(DecimalError::TooPrecise));
    for bad in [
        "", "-", ".5", "5.", "1..2", "1__0", "_1", "1_", "1e3", "abc", "1.2.3",
    ] {
        assert_eq!(Money::parse(bad), Err(DecimalError::Syntax), "{bad:?}");
    }
    assert_eq!(Money::parse("9999999999.99").unwrap(), Money::MAX);
    assert_eq!(Money::parse("10000000000.00"), Err(DecimalError::Overflow));
}

#[test]
fn bounds_and_overflow() {
    assert_eq!(
        Money::MAX.checked_add(Money::DELTA),
        Err(DecimalError::Overflow)
    );
    assert_eq!(
        Money::MIN.checked_sub(Money::DELTA),
        Err(DecimalError::Overflow)
    );
    assert_eq!(Money::DELTA.to_string(), "0.01");
    assert!(std::panic::catch_unwind(|| Money::MAX + Money::DELTA).is_err());
    assert_eq!(Money::from_int(5).unwrap(), Money::lit("5"));
    assert_eq!(Money::from_int(10_000_000_000), Err(DecimalError::Overflow));
    assert_eq!(
        Money::lit("1.00").checked_div_int(0),
        Err(DecimalError::DivisionByZero)
    );
    assert_eq!(Money::lit("-12.99").trunc(), -12);
}

#[test]
fn multiplication_and_division_choose_their_result_type() {
    let price = Money::lit("19.99");
    let vat = Rate::lit("0.2100");
    // 19.99 * 0.21 = 4.1979
    let t: Money = price.mul(vat).unwrap();
    assert_eq!(t, Money::lit("4.19")); // truncated, Ada's default
    let r: Money = price.mul_round(vat).unwrap();
    assert_eq!(r, Money::lit("4.20")); // T'Round
    let exact: Decimal<12, 6> = price.mul(vat).unwrap();
    assert_eq!(exact.to_string(), "4.197900");

    let kg = Qty::lit("2.500");
    let per_kg: Money = price.div(kg).unwrap(); // 7.996
    assert_eq!(per_kg, Money::lit("7.99"));
    let per_kg: Money = price.div_round(kg).unwrap();
    assert_eq!(per_kg, Money::lit("8.00"));
    assert_eq!(
        price.div::<9, 3, 12, 2>(Qty::ZERO),
        Err(DecimalError::DivisionByZero)
    );

    // Half away from zero, both signs.
    let half = Decimal::<4, 3>::lit("0.005");
    assert_eq!(half.round::<4, 2>().unwrap().to_string(), "0.01");
    assert_eq!((-half).round::<4, 2>().unwrap().to_string(), "-0.01");
    assert_eq!((-half).convert::<4, 2>().unwrap().to_string(), "0.00");
    assert_eq!(Money::MAX.convert::<6, 2>(), Err(DecimalError::Overflow));
}

#[test]
fn formatting() {
    let m = Money::lit("-3.5");
    assert_eq!(format!("{m}"), "-3.50");
    assert_eq!(format!("{m:>8}"), "   -3.50");
    assert_eq!(format!("{:+}", Money::lit("3.5")), "+3.50");
    assert_eq!(format!("{m:08}"), "-0003.50");
    assert_eq!(format!("{m:?}"), "Decimal<12, 2>(-3.50)");
    assert_eq!(Decimal::<5, 0>::lit("42").to_string(), "42");
    assert_eq!(Rate::lit("0.0001").to_f64(), 0.0001);
}
