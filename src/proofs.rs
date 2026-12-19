//! Kani proof harnesses: run with `cargo kani`. Each proves a property for
//! every possible input, not a sample. The randomized tests in
//! `tests/properties.rs` cover the same ground for wider types where full
//! proof is too expensive.

use crate::{BitField, Decimal, Discrete, ModU8, RangedI8, RangedU8};

// ------------------------------------------------------------- ranged

#[kani::proof]
fn ranged_new_accepts_exactly_the_range() {
    let v: i8 = kani::any();
    let r = RangedI8::<-20, 50>::new(v);
    assert_eq!(r.is_ok(), (-20..=50).contains(&v));
    if let Ok(x) = r {
        assert_eq!(x.get(), v);
    }
}

#[kani::proof]
fn ranged_checked_ops_are_exact() {
    let a = RangedI8::<-20, 50>::clamp(kani::any());
    let b: i8 = kani::any();
    let sum = a.get() as i128 + b as i128;
    assert_eq!(a.checked_add(b).is_ok(), (-20..=50).contains(&sum));
    if let Ok(s) = a.checked_add(b) {
        assert_eq!(s.get() as i128, sum);
    }
    let prod = a.get() as i128 * b as i128;
    assert_eq!(a.checked_mul(b).is_ok(), (-20..=50).contains(&prod));
}

#[kani::proof]
fn ranged_index_and_bits_round_trip() {
    let x = RangedI8::<-8, 7>::clamp(kani::any());
    assert!(x.index() < RangedI8::<-8, 7>::COUNT);
    assert_eq!(RangedI8::<-8, 7>::from_index(x.index()), Some(x));
    assert!(x.to_raw() < 1 << RangedI8::<-8, 7>::BITS);
    assert_eq!(RangedI8::<-8, 7>::from_raw(x.to_raw()), Some(x));
}

#[kani::proof]
fn ranged_from_raw_rejects_invalid_patterns() {
    let raw: u64 = kani::any();
    if let Some(x) = RangedU8::<3, 9>::from_raw(raw) {
        assert!((3..=9).contains(&x.get()));
        assert_eq!(x.to_raw(), raw);
    }
}

// ------------------------------------------------------------- modular

#[kani::proof]
fn modular_ops_match_reference() {
    let (a, b): (u8, u8) = (kani::any(), kani::any());
    kani::assume(a < 24 && b < 24);
    let (x, y) = (ModU8::<24>::new(a).unwrap(), ModU8::<24>::new(b).unwrap());
    assert_eq!((x + y).get() as u32, (a as u32 + b as u32) % 24);
    assert_eq!((x - y).get() as u32, (a as u32 + 24 - b as u32) % 24);
    assert_eq!((x * y).get() as u32, (a as u32 * b as u32) % 24);
    assert_eq!((-x + x).get(), 0);
    assert_eq!((!x).get(), 23 - a);
}

#[kani::proof]
fn modular_full_byte_wraps_like_wrapping() {
    let (a, b): (u8, u8) = (kani::any(), kani::any());
    let (x, y) = (ModU8::<256>::new(a).unwrap(), ModU8::<256>::new(b).unwrap());
    assert_eq!((x + y).get(), a.wrapping_add(b));
    assert_eq!((x - y).get(), a.wrapping_sub(b));
    assert_eq!((x * y).get(), a.wrapping_mul(b));
    assert_eq!((!x).get(), !a);
}

#[kani::proof]
#[kani::unwind(16)]
fn modular_inverse_is_correct() {
    let a: u8 = kani::any();
    kani::assume(a < 26);
    let x = ModU8::<26>::new(a).unwrap();
    match x.inverse() {
        Some(inv) => {
            assert_eq!((x * inv).get(), 1);
        }
        // No inverse only when a shares a factor with 26.
        None => {
            assert!(a % 2 == 0 || a % 13 == 0);
        }
    }
}

// ------------------------------------------------------------- decimal

type Small = Decimal<4, 2>; // -99.99 ..= 99.99

#[kani::proof]
fn decimal_add_is_exact_or_overflows() {
    let (a, b): (i64, i64) = (kani::any(), kani::any());
    kani::assume(a.unsigned_abs() < 10_000 && b.unsigned_abs() < 10_000);
    let (x, y) = (Small::from_raw(a).unwrap(), Small::from_raw(b).unwrap());
    match x.checked_add(y) {
        Ok(s) => {
            assert_eq!(s.raw(), a + b);
        }
        Err(_) => {
            assert!((a + b).abs() >= 10_000);
        }
    }
    match x.checked_sub(y) {
        Ok(s) => {
            assert_eq!(s.raw(), a - b);
        }
        Err(_) => {
            assert!((a - b).abs() >= 10_000);
        }
    }
}

#[kani::proof]
fn decimal_mul_truncates_and_rounds_correctly() {
    let (a, b): (i64, i64) = (kani::any(), kani::any());
    kani::assume(a.unsigned_abs() < 10_000 && b.unsigned_abs() < 1_000);
    let x = Small::from_raw(a).unwrap();
    let y = Decimal::<3, 1>::from_raw(b).unwrap(); // -99.9 ..= 99.9
    let exact = a * b; // scale 3
    let t: Decimal<6, 2> = x.mul(y).unwrap();
    assert_eq!(t.raw(), exact / 10); // truncation toward zero
    let r: Decimal<6, 2> = x.mul_round(y).unwrap();
    let diff = r.raw() * 10 - exact;
    assert!(diff.abs() <= 5); // within half a unit...
    if diff.abs() == 5 {
        assert!(r.raw().abs() * 10 > exact.abs()); // ...and ties go away from zero
    }
}

#[kani::proof]
fn decimal_from_raw_enforces_digits() {
    let raw: i64 = kani::any();
    assert_eq!(Small::from_raw(raw).is_ok(), raw.unsigned_abs() < 10_000);
}

// ------------------------------------------------------------- discrete

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, crate::Discrete)]
enum Light {
    Red,
    Amber,
    Green,
}

#[kani::proof]
fn tuple_discrete_round_trips() {
    let i: usize = kani::any();
    type P = (Light, RangedU8<0, 4>);
    match P::from_index(i) {
        Some(p) => {
            assert!(i < P::COUNT);
            assert_eq!(p.index(), i);
        }
        None => {
            assert!(i >= P::COUNT);
        }
    }
}

#[kani::proof]
fn discrete_order_agrees_with_index() {
    let a = RangedI8::<-3, 3>::clamp(kani::any());
    let b = RangedI8::<-3, 3>::clamp(kani::any());
    assert_eq!(a < b, a.index() < b.index());
    let (c, d) = ((a, Light::Amber), (b, Light::Red));
    assert_eq!(c < d, c.index() < d.index());
}

// ------------------------------------------------------------- layout

#[derive(Clone, Copy, Debug, PartialEq, crate::BitField)]
enum Kind {
    A = 1,
    B = 2,
    C = 5,
}

#[crate::layout(u16)]
#[derive(Debug, PartialEq)]
struct Packet {
    #[bits(0..=2)]
    kind: Kind,
    #[bits(3..=6)]
    len: RangedU8<1, 12>,
    #[bits(8..=15)]
    seq: u8,
}

#[kani::proof]
fn layout_round_trips_every_valid_word() {
    let raw: u16 = kani::any();
    if let Ok(p) = Packet::from_bits(raw) {
        assert_eq!(p.to_bits(), raw & 0b1111_1111_0111_1111);
        assert!(matches!(raw & 0b111, 1 | 2 | 5));
    }
}

#[kani::proof]
fn layout_encodes_every_value_decodably() {
    let p = Packet {
        kind: match kani::any::<u8>() % 3 {
            0 => Kind::A,
            1 => Kind::B,
            _ => Kind::C,
        },
        len: RangedU8::clamp(kani::any()),
        seq: kani::any(),
    };
    assert_eq!(Packet::from_bits(p.to_bits()), Ok(p));
}

// ------------------------------------------------------------- contracts
//
// adars contracts also emit Kani function contracts, so a
// `proof_for_contract` harness proves that the postconditions (and type
// invariant) hold for every input satisfying the preconditions. Run with
// `cargo kani -Z function-contracts`.

#[adars::pre(b != 0)]
#[adars::post(result * b <= a)]
#[adars::post(a - result * b < b)]
fn div(a: u32, b: u32) -> u32 {
    a / b
}

#[kani::proof_for_contract(div)]
fn div_meets_its_contract() {
    div(kani::any(), kani::any());
}

struct Account {
    balance: u32,
    limit: u32,
}

#[adars::invariant(self.balance <= self.limit)]
impl Account {
    #[adars::pre(limit > 0)]
    pub fn open(limit: u32) -> Self {
        Account { balance: 0, limit }
    }

    #[adars::pre(self.balance as u64 + amount as u64 <= self.limit as u64)]
    #[adars::post(self.balance == old(self.balance) + amount)]
    #[cfg_attr(kani, kani::modifies(self))]
    pub fn deposit(&mut self, amount: u32) {
        self.balance += amount;
    }

    #[adars::pre(amount <= self.balance)]
    #[adars::post(result == self.balance)]
    #[cfg_attr(kani, kani::modifies(self))]
    pub fn withdraw(&mut self, amount: u32) -> u32 {
        self.balance -= amount;
        self.balance
    }
}

#[kani::proof_for_contract(Account::deposit)]
fn deposit_meets_its_contract() {
    let mut a = Account {
        balance: kani::any(),
        limit: kani::any(),
    };
    a.deposit(kani::any());
}

#[kani::proof_for_contract(Account::withdraw)]
fn withdraw_meets_its_contract() {
    let mut a = Account {
        balance: kani::any(),
        limit: kani::any(),
    };
    a.withdraw(kani::any());
}

#[kani::proof_for_contract(Account::open)]
fn open_establishes_the_invariant() {
    let _ = Account::open(kani::any());
}

// ------------------------------------------------------------- loops
//
// With the `kani-loops` feature, the leading `loop_invariant!` of a `while`
// or `loop` becomes a Kani loop contract, so the loop is proved for any number
// of iterations, not an unrolled bound. Run with
// `cargo kani --features kani-loops -Z function-contracts -Z loop-contracts`.

#[cfg(feature = "kani-loops")]
#[adars::loops]
fn count_to(n: u32) -> u32 {
    let mut i = 0;
    while i < n {
        adars::loop_invariant!(i <= n);
        adars::loop_variant!(decreases n - i);
        i += 1;
    }
    i
}

#[cfg(feature = "kani-loops")]
#[kani::proof]
fn loop_invariant_proves_unbounded_loop() {
    let n: u32 = kani::any();
    assert!(count_to(n) == n);
}

#[cfg(feature = "kani-loops")]
#[adars::loops]
fn sum_loop(n: u32) -> u64 {
    let mut i = 0u32;
    let mut s = 0u64;
    loop {
        adars::loop_invariant!(i <= n && s == i as u64 * 2);
        if i >= n {
            break;
        }
        i += 1;
        s += 2;
    }
    s
}

#[cfg(feature = "kani-loops")]
#[kani::proof]
fn loop_invariant_on_plain_loop() {
    let n: u32 = kani::any();
    assert!(sum_loop(n) == n as u64 * 2);
}

/// A `for` loop is not given a Kani loop contract, so Kani unrolls it and
/// its `loop_variant!` is still checked.
#[cfg(feature = "kani-loops")]
#[adars::loops]
fn countdown_for(n: u8) -> u8 {
    let mut left = n;
    for _ in 0..n {
        adars::loop_variant!(decreases left);
        left -= 1;
    }
    left
}

#[cfg(feature = "kani-loops")]
#[kani::proof]
#[kani::unwind(6)]
fn loop_variant_checked_in_unrolled_for() {
    let n: u8 = kani::any();
    kani::assume(n < 5);
    assert!(countdown_for(n) == 0);
}

// ------------------------------------------------------------- prove!

#[kani::proof]
fn prove_assertions_and_ghost_history() {
    let mut steps: crate::Ghost<u8> = crate::Ghost::new(0);
    let mut n: u8 = kani::any();
    kani::assume(n < 200);
    let before = n;
    crate::ghost! { steps.update(|s| *s += 1); }
    n += 1;
    crate::prove!(n == before + 1, "n counts one step");
    crate::prove!(*steps.get() == 1);
}

// ------------------------------------------------------------- totality
//
// `#[never_panics]` and `#[total]` generate their own harnesses, named
// `__adars_never_panics_<fn>` and `__adars_total_<fn>`.

/// Saturating clamp: no panic for any input.
#[adars::never_panics]
fn clamp_to(x: i32, lo: i32, hi: i32) -> i32 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// With a precondition, in either attribute order.
#[adars::never_panics]
#[adars::pre(b != 0)]
fn div_before(a: u32, b: u32) -> u32 {
    a / b
}

#[adars::pre(b != 0)]
#[adars::never_panics]
fn div_after(a: u32, b: u32) -> u32 {
    a / b
}

/// Terminates: the loop runs at most 8 times.
#[adars::total(unwind = 9)]
fn digit_sum(mut n: u8) -> u32 {
    let mut s = 0u32;
    while n > 0 {
        s += (n % 10) as u32;
        n /= 10;
    }
    s
}

#[derive(kani::Arbitrary)]
struct Counter {
    n: u8,
}

#[adars::invariant(self.n < 200)]
impl Counter {
    #[adars::never_panics(assoc)]
    pub fn new(n: u8) -> Self {
        Counter { n: n % 200 }
    }

    #[adars::never_panics]
    #[adars::pre(self.n < 199)]
    pub fn bump(&mut self) {
        self.n += 1;
    }

    #[adars::total]
    pub fn get(&self) -> u8 {
        self.n
    }
}
