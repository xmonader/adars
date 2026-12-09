//! Randomized checks against simple reference implementations in `i128` /
//! `u128`. The generator is deterministic, so a failure always reproduces;
//! set `ADARS_PROP_SEED` to explore other inputs.

// Binary literals are grouped by field, not by nibble.
#![allow(clippy::unusual_byte_groupings)]

use adars::{
    BitField, Decimal, DecimalError, Discrete, ModU8, ModU64, RangedI16, RangedU8, layout,
};

const CASES: usize = 20_000;

/// SplitMix64: tiny, fast and good enough for test inputs.
struct Rng(u64);

impl Rng {
    fn new() -> Self {
        let seed = std::env::var("ADARS_PROP_SEED")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0xADA_2026);
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in `lo..=hi`, with extra weight on the ends and zero, where
    /// bugs live.
    fn range(&mut self, lo: i128, hi: i128) -> i128 {
        match self.next() % 16 {
            0 => lo,
            1 => hi,
            2 if lo <= 0 && 0 <= hi => 0,
            _ => lo + (self.next() as u128 % (hi - lo + 1) as u128) as i128,
        }
    }
}

fn div_trunc(n: i128, d: i128) -> i128 {
    n / d
}

fn div_round(n: i128, d: i128) -> i128 {
    let (q, r) = (n / d, n % d);
    if r != 0 && 2 * r.abs() >= d.abs() {
        q + if (n < 0) == (d < 0) { 1 } else { -1 }
    } else {
        q
    }
}

type Money = Decimal<12, 2>;
type Rate = Decimal<6, 4>;
const MONEY_LIMIT: i128 = 1_000_000_000_000;

#[test]
fn decimal_display_parse_round_trip() {
    let mut rng = Rng::new();
    for _ in 0..CASES {
        let raw = rng.range(-(MONEY_LIMIT - 1), MONEY_LIMIT - 1) as i64;
        let m = Money::from_raw(raw).unwrap();
        let text = m.to_string();
        assert_eq!(text.parse::<Money>(), Ok(m), "{text}");
        assert_eq!(m.raw(), raw);
    }
}

#[test]
fn decimal_add_sub_match_reference() {
    let mut rng = Rng::new();
    for _ in 0..CASES {
        let a = rng.range(-(MONEY_LIMIT - 1), MONEY_LIMIT - 1);
        let b = rng.range(-(MONEY_LIMIT - 1), MONEY_LIMIT - 1);
        let (da, db) = (
            Money::from_raw(a as i64).unwrap(),
            Money::from_raw(b as i64).unwrap(),
        );
        for (got, want) in [(da.checked_add(db), a + b), (da.checked_sub(db), a - b)] {
            if want.abs() < MONEY_LIMIT {
                assert_eq!(got.map(Money::raw), Ok(want as i64));
            } else {
                assert_eq!(got, Err(DecimalError::Overflow));
            }
        }
    }
}

#[test]
fn decimal_mul_div_match_reference() {
    let mut rng = Rng::new();
    for _ in 0..CASES {
        let a = rng.range(-(MONEY_LIMIT - 1), MONEY_LIMIT - 1);
        let r = rng.range(-999_999, 999_999);
        let (m, rate) = (
            Money::from_raw(a as i64).unwrap(),
            Rate::from_raw(r as i64).unwrap(),
        );

        // Money(scale 2) * Rate(scale 4) -> Money(scale 2): drop 4 digits.
        for (round, got) in [
            (false, m.mul::<6, 4, 12, 2>(rate)),
            (true, m.mul_round::<6, 4, 12, 2>(rate)),
        ] {
            let want = if round {
                div_round(a * r, 10_000)
            } else {
                div_trunc(a * r, 10_000)
            };
            if want.abs() < MONEY_LIMIT {
                assert_eq!(
                    got.map(Money::raw),
                    Ok(want as i64),
                    "{a} * {r} round={round}"
                );
            } else {
                assert_eq!(got, Err(DecimalError::Overflow));
            }
        }

        // Money / Rate -> Money: raw = a * 10^(4 + 2 - 2) / r.
        let got = m.div::<6, 4, 12, 2>(rate);
        let got_round = m.div_round::<6, 4, 12, 2>(rate);
        if r == 0 {
            assert_eq!(got, Err(DecimalError::DivisionByZero));
            assert_eq!(got_round, Err(DecimalError::DivisionByZero));
            continue;
        }
        for (round, got) in [(false, got), (true, got_round)] {
            let n = a * 10_000;
            let want = if round {
                div_round(n, r)
            } else {
                div_trunc(n, r)
            };
            if want.abs() < MONEY_LIMIT {
                assert_eq!(
                    got.map(Money::raw),
                    Ok(want as i64),
                    "{a} / {r} round={round}"
                );
            } else {
                assert_eq!(got, Err(DecimalError::Overflow));
            }
        }
    }
}

#[test]
fn decimal_scale_conversions_match_reference() {
    let mut rng = Rng::new();
    for _ in 0..CASES {
        let raw = rng.range(-999_999_999, 999_999_999); // Decimal<9, 4>
        let d = Decimal::<9, 4>::from_raw(raw as i64).unwrap();
        // Down to 2 places: drop two digits.
        assert_eq!(
            d.convert::<9, 2>().unwrap().raw() as i128,
            div_trunc(raw, 100)
        );
        assert_eq!(
            d.round::<9, 2>().unwrap().raw() as i128,
            div_round(raw, 100)
        );
        // Up to 6 places: exact, if it fits in 12 digits.
        assert_eq!(d.convert::<12, 6>().unwrap().raw() as i128, raw * 100);
    }
}

fn check_modular<const M: u16>(rng: &mut Rng) {
    let m = M as u128;
    for _ in 0..CASES / 4 {
        let (a, b) = (
            rng.range(0, m as i128 - 1) as u128,
            rng.range(0, m as i128 - 1) as u128,
        );
        let (x, y) = (
            ModU8::<M>::new(a as u8).unwrap(),
            ModU8::<M>::new(b as u8).unwrap(),
        );
        assert_eq!((x + y).get() as u128, (a + b) % m);
        assert_eq!((x - y).get() as u128, (a + m - b) % m);
        assert_eq!((x * y).get() as u128, (a * b) % m);
        assert_eq!((-x).get() as u128, (m - a) % m);
        assert_eq!((!x).get() as u128, m - 1 - a);
        let e = (rng.next() % 40) as u32;
        let mut want = 1 % m;
        for _ in 0..e {
            want = want * a % m;
        }
        assert_eq!(x.pow(e).get() as u128, want);
        match x.inverse() {
            Some(inv) => assert_eq!((x * inv).get() as u128, 1 % m),
            None => assert!((1..m).all(|c| (a * c) % m != 1 % m) || m == 1),
        }
    }
}

#[test]
fn modular_arithmetic_matches_reference() {
    let mut rng = Rng::new();
    check_modular::<1>(&mut rng);
    check_modular::<7>(&mut rng);
    check_modular::<24>(&mut rng);
    check_modular::<200>(&mut rng);
    check_modular::<256>(&mut rng);
}

#[test]
fn wide_modulus_never_overflows() {
    const P: u128 = (1 << 64) - 59; // the largest prime below 2^64
    type F = ModU64<P>;
    let mut rng = Rng::new();
    for _ in 0..CASES {
        let (a, b) = (rng.next() as u128 % P, rng.next() as u128 % P);
        let (x, y) = (F::new(a as u64).unwrap(), F::new(b as u64).unwrap());
        assert_eq!((x + y).get() as u128, (a + b) % P);
        assert_eq!((x - y).get() as u128, (a + P - b) % P);
        assert_eq!((x * y).get() as u128, a * b % P);
        if a != 0 {
            assert_eq!(
                (x * x.inverse().unwrap()).get(),
                1,
                "P is prime: every non-zero value is invertible"
            );
        }
    }
}

type R = RangedI16<-300, 300>;

#[test]
fn ranged_checked_ops_match_reference() {
    let mut rng = Rng::new();
    for _ in 0..CASES {
        let a = rng.range(-300, 300);
        let b = rng.range(i16::MIN as i128, i16::MAX as i128);
        let x = R::new(a as i16).unwrap();
        for (got, want) in [
            (x.checked_add(b as i16), a + b),
            (x.checked_sub(b as i16), a - b),
            (x.checked_mul(b as i16), a * b),
        ] {
            if (-300..=300).contains(&want) {
                assert_eq!(got.map(R::get), Ok(want as i16));
            } else {
                assert_eq!(got.unwrap_err().value, want);
            }
        }
    }
}

#[test]
fn every_ranged_value_round_trips_through_index_and_bits() {
    for v in -300..=300i16 {
        let x = R::new(v).unwrap();
        assert_eq!(R::from_index(x.index()), Some(x));
        assert_eq!(R::from_raw(x.to_raw()), Some(x));
        assert!(x.to_raw() < 1 << R::BITS);
    }
    // Every bit pattern of the field width either decodes to a value that
    // encodes back to it, or is rejected.
    for raw in 0..(1u64 << R::BITS) {
        if let Some(x) = R::from_raw(raw) {
            assert_eq!(x.to_raw(), raw);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, BitField)]
enum Kind {
    A = 1,
    B = 2,
    C = 5,
}

#[layout(u16)]
#[derive(Debug, PartialEq)]
struct Packet {
    #[bits(0..=2)]
    kind: Kind,
    #[bits(3..=6)]
    len: RangedU8<1, 12>,
    #[bits(8..=15)]
    seq: u8,
}

const FIELD_BITS: u16 = 0b1111_1111_0_1111_111;

#[test]
fn layout_decodes_exactly_the_valid_words() {
    // Exhaustive over every 16-bit word.
    let mut valid = 0;
    for raw in 0..=u16::MAX {
        let kind_ok = matches!(raw & 0b111, 1 | 2 | 5);
        let len = (raw >> 3) & 0b1111;
        let len_ok = (1..=12).contains(&len);
        match Packet::from_bits(raw) {
            Ok(p) => {
                assert!(kind_ok && len_ok, "{raw:#06x} accepted");
                assert_eq!(
                    p.to_bits(),
                    raw & FIELD_BITS,
                    "gap bits are dropped, fields kept"
                );
                valid += 1;
            }
            Err(e) => {
                assert!(!(kind_ok && len_ok), "{raw:#06x} rejected: {e}");
                assert_eq!(e.field, if kind_ok { "len" } else { "kind" });
            }
        }
    }
    // 3 kinds × 12 lengths × 256 seq × 2 values of the gap bit.
    assert_eq!(valid, 3 * 12 * 256 * 2);
}
