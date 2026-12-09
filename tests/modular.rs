use adars::{DArray, Discrete, ModU8, ModU32, ModU64};

type Hour = ModU8<24>;
type Byte = ModU8<256>;

#[test]
fn clock_arithmetic() {
    let h = Hour::lit::<22>();
    assert_eq!(h + Hour::lit::<5>(), 3);
    assert_eq!(h + 50, 0); // 50 is reduced first: 22 + 2 = 24 = 0
    assert_eq!(Hour::lit::<2>() - Hour::lit::<5>(), 21);
    assert_eq!(-Hour::lit::<1>(), 23);
    assert_eq!(-Hour::ZERO, 0);
    assert_eq!(Hour::lit::<7>() * Hour::lit::<7>(), 1); // 49 mod 24
    let mut t = Hour::LAST;
    t += 1;
    assert_eq!(t, 0);
    t -= 1u8;
    assert_eq!(t, Hour::LAST);
}

#[test]
fn construction() {
    assert!(Hour::new(23).is_ok());
    assert!(Hour::new(24).is_err());
    assert_eq!(Hour::modulo(-1), 23);
    assert_eq!(Hour::modulo(1_000_000), (1_000_000 % 24) as u8);
    assert_eq!("7".parse::<Hour>().unwrap(), 7);
    assert!("24".parse::<Hour>().is_err());
    assert_eq!(Hour::MODULUS, 24);
}

#[test]
fn not_and_bitwise() {
    assert_eq!(!Hour::lit::<0>(), 23);
    assert_eq!(!Byte::lit::<0b1010_0000>(), 0b0101_1111);
    // Results of bitwise ops are reduced into the type.
    let a = ModU8::<10>::lit::<9>();
    let b = ModU8::<10>::lit::<6>();
    assert_eq!(a | b, 15 % 10);
    assert_eq!(a & b, 0);
    assert_eq!(a ^ b, 15 % 10);
}

#[test]
fn full_width_and_wide_moduli() {
    assert_eq!(Byte::LAST + 1, 0);
    let big = ModU64::<{ 1u128 << 64 }>::modulo(-1);
    assert_eq!(big.get(), u64::MAX);
    assert_eq!(big * big, 1); // (-1)^2, no overflow in between
    let p = ModU32::<4_294_967_291>::lit::<4_294_967_290>(); // a prime near 2^32
    assert_eq!(p * p, 1);
}

#[test]
fn pow_and_inverse() {
    type F7 = ModU8<7>;
    assert_eq!(F7::lit::<3>().pow(6), 1); // Fermat
    assert_eq!(F7::lit::<3>().pow(0), 1);
    assert_eq!(ModU8::<1>::ZERO.pow(0), 0); // everything is 0 mod 1
    for x in 1..7u8 {
        let x = F7::new(x).unwrap();
        assert_eq!(x * x.inverse().unwrap(), 1);
    }
    assert_eq!(ModU8::<12>::lit::<4>().inverse(), None);
    assert_eq!(ModU8::<12>::lit::<5>().inverse(), Some(ModU8::lit::<5>()));
}

#[test]
fn modular_types_are_discrete() {
    assert_eq!(Hour::COUNT, 24);
    assert_eq!(Hour::range().count(), 24);
    assert_eq!(Hour::LAST.succ(), None); // succ doesn't wrap; arithmetic does
    let mut hits: DArray<Hour, u32, 24> = DArray::default();
    hits[Hour::lit::<9>()] += 1;
    assert_eq!(hits.iter().map(|(_, n)| n).sum::<u32>(), 1);
}
