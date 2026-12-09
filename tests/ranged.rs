use adars::{ParseRangedError, RangeError, RangedI32, RangedU8, RangedU64};

type Percent = RangedU8<0, 100>;
type Temp = RangedI32<-40, 60>;

#[test]
fn construction_checks_the_range() {
    assert_eq!(Percent::new(100).unwrap(), 100);
    assert_eq!(
        Percent::new(101),
        Err(RangeError {
            value: 101,
            min: 0,
            max: 100
        })
    );
    assert!(Temp::new(-41).is_err());
    assert_eq!(Temp::try_from(-40).unwrap(), Temp::FIRST);
    assert!(Temp::contains(60) && !Temp::contains(61));
    assert_eq!(Temp::clamp(i32::MIN), Temp::FIRST);
}

#[test]
fn arithmetic_is_in_the_base_type() {
    let a = Percent::lit::<90>();
    let b = Percent::lit::<20>();
    let sum: u8 = a + b;
    assert_eq!(sum, 110);
    assert!(Percent::new(sum).is_err());
    assert_eq!(a - b, 70);
    assert_eq!(a + 5, 95);
    assert_eq!(5 + a, 95);
    // Operands with different ranges mix freely.
    let small = RangedU8::<0, 10>::lit::<2>();
    assert_eq!(a * small, 180);
    assert_eq!(a / small, 45);
    assert_eq!(a % Percent::lit::<7>(), 6);
}

#[test]
fn checked_ops_never_overflow() {
    let big = RangedU64::<0, { u64::MAX }>::LAST;
    let err = big.checked_add(1).unwrap_err();
    assert_eq!(err.value, u64::MAX as i128 + 1);
    assert!(big.checked_mul(u64::MAX).is_err());
    let t = Temp::lit::<50>();
    assert_eq!(t.checked_add(10).unwrap(), 60);
    assert!(t.checked_add(11).is_err());
    assert_eq!(t.checked_sub(90).unwrap(), Temp::FIRST);
}

#[test]
fn subtype_conversions() {
    let p = Percent::lit::<42>();
    let byte: RangedU8<0, 255> = p.widen();
    assert_eq!(byte, 42);
    assert_eq!(p.convert::<0, 50>().unwrap(), 42);
    assert!(p.convert::<0, 10>().is_err());
    let raw: u8 = p.into();
    assert_eq!(raw, 42);
}

#[test]
fn image_and_value() {
    let t = Temp::lit::<-7>();
    assert_eq!(t.to_string(), "-7");
    assert_eq!(format!("{t:>4}"), "  -7");
    assert_eq!(format!("{t:?}"), "RangedI32<-40, 60>(-7)");
    assert_eq!("55".parse::<Temp>().unwrap(), 55);
    assert!(matches!(
        "99".parse::<Temp>(),
        Err(ParseRangedError::Range(_))
    ));
    assert!(matches!("x".parse::<Temp>(), Err(ParseRangedError::Int(_))));
}

#[test]
fn comparisons_with_the_base_type() {
    let p = Percent::lit::<50>();
    assert!(p > 10 && p < 51 && p == 50);
    assert!(Percent::lit::<10>() < p);
}
