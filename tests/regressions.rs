//! Regression tests for bugs found in review. Each test names the defect it
//! pins down.
#![cfg(not(feature = "assertion-policy-ignore"))]
#![deny(unused_imports, unused_variables)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use adars::{CallError, Hub, Protected, Select, Selected, invariant, post, pre};

fn panic_message(f: impl FnOnce()) -> String {
    let err = catch_unwind(AssertUnwindSafe(f)).expect_err("expected a panic");
    err.downcast_ref::<String>()
        .cloned()
        .or_else(|| err.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default()
}

// ------------------------------------------------------------- contracts

pub fn helper(x: i32) -> i32 {
    x * 2
}

/// `$crate` inside a `macro_rules!`-generated contract function must keep
/// resolving: user tokens are spliced, not printed and re-parsed.
macro_rules! make_doubler {
    ($name:ident) => {
        #[pre(x > 0)]
        #[post(result > x)]
        pub fn $name(x: i32) -> i32 {
            $crate::helper(x)
        }
    };
}
make_doubler!(doubler);

#[test]
fn dollar_crate_in_macro_generated_contract() {
    assert_eq!(doubler(3), 6);
    assert!(
        panic_message(|| {
            doubler(0);
        })
        .contains("precondition failed in `doubler`")
    );
}

/// Hygiene: a local `x` introduced by a macro is not the caller's `x`.
macro_rules! with_hygienic_local {
    ($v:expr) => {{
        #[pre(x >= 0)]
        fn inner(x: i32) -> i32 {
            x
        }
        let x = -1;
        let _ = x;
        inner($v)
    }};
}

#[test]
fn hygiene_is_preserved() {
    assert_eq!(with_hygienic_local!(5), 5);
}

#[pre(x > 0, r"raw {braces} \n stay")]
fn raw_message(x: i32) -> i32 {
    x
}

#[pre(x > 0, "say \"hi\"\tnow")]
fn escaped_message(x: i32) -> i32 {
    x
}

#[test]
fn raw_and_escaped_messages() {
    assert_eq!(raw_message(1) + escaped_message(1), 2);
    let raw = panic_message(|| {
        raw_message(0);
    });
    assert!(raw.ends_with(r"(raw {braces} \n stay)"), "{raw}");
    let esc = panic_message(|| {
        escaped_message(0);
    });
    assert!(esc.ends_with("(say \"hi\"\tnow)"), "{esc}");
}

#[post(result == 1)]
fn inner_attribute_body() -> i32 {
    #![allow(unused_variables)]
    let unused = 5;
    1
}

#[test]
fn post_on_body_with_inner_attribute() {
    assert_eq!(inner_attribute_body(), 1);
}

/// A sibling contract attribute must stay "used": `deny(unused_imports)`
/// at the top of this file fails the build otherwise.
mod sibling_imports {
    use adars::{post, pre};

    #[pre(x < 100)]
    #[post(result > x)]
    pub fn inc(x: u8) -> u8 {
        x + 1
    }
}

#[test]
fn sibling_contract_imports_are_used() {
    assert_eq!(sibling_imports::inc(1), 2);
}

// ------------------------------------------------------------- invariant

pub struct Bag<T> {
    items: Vec<T>,
    cap: usize,
}

pub struct Arr<const N: usize>([u8; N]);

#[derive(Debug)]
pub struct Full;

#[invariant(self.items.len() <= self.cap)]
impl<T> Bag<T> {
    /// `const fn` and `async fn` are left alone (no closure wrapping).
    pub const fn capacity_hint() -> usize {
        4
    }

    pub async fn ping(&self) -> usize {
        self.items.len()
    }

    pub fn new(cap: usize) -> Self {
        Bag {
            items: Vec::new(),
            cap,
        }
    }

    /// Option<Self> constructors are checked.
    pub fn try_new(cap: usize, items: Vec<T>) -> Option<Self> {
        Some(Bag { items, cap })
    }

    /// Result<Self, E> constructors are checked.
    pub fn from_vec(cap: usize, items: Vec<T>) -> Result<Bag<T>, Full> {
        if cap == usize::MAX {
            return Err(Full);
        }
        Ok(Bag { items, cap })
    }

    pub fn push(&mut self, x: T) -> Result<(), Full> {
        if self.items.len() == self.cap {
            return Err(Full);
        }
        self.items.push(x);
        Ok(())
    }

    /// A mutable borrow returned without a literal `&mut`: skipped.
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.items.iter_mut()
    }

    /// A brace group in the return type before the body.
    pub fn arr(&self) -> Arr<{ 1 + 1 }> {
        Arr([0; 2])
    }
}

#[test]
fn invariant_handles_const_async_borrows_and_const_generics() {
    assert_eq!(Bag::<u8>::capacity_hint(), 4);
    let mut b = Bag::new(2);
    b.push(1u8).unwrap();
    for x in b.iter_mut() {
        *x += 1;
    }
    assert_eq!(b.items, [2]);
    assert_eq!(b.arr().0.len(), 2);
    drop(b.ping()); // only needs to compile: the async method is left alone
}

#[test]
fn invariant_checks_option_and_result_constructors() {
    assert!(Bag::try_new(3, vec![1, 2]).is_some());
    let msg = panic_message(|| {
        Bag::try_new(1, vec![1, 2]);
    });
    assert!(msg.contains("violated on exit from `try_new`"), "{msg}");
    assert!(Bag::<u8>::from_vec(usize::MAX, vec![]).is_err());
    let msg = panic_message(|| {
        let _ = Bag::from_vec(0, vec![1]);
    });
    assert!(msg.contains("violated on exit from `from_vec`"), "{msg}");
}

/// The type name must be found past an `Fn() -> u8` bound.
pub struct Wrap<F> {
    f: F,
    limit: u8,
}

#[invariant((self.f)() <= self.limit)]
impl<F: Fn() -> u8> Wrap<F> {
    pub fn make(f: F, limit: u8) -> Wrap<F> {
        Wrap { f, limit }
    }
}

#[test]
fn invariant_type_name_past_fn_bound() {
    assert_eq!((Wrap::make(|| 1, 2).f)(), 1);
    let msg = panic_message(|| {
        Wrap::make(|| 9, 2);
    });
    assert!(msg.contains("type invariant of `Wrap`"), "{msg}");
}

// ------------------------------------------------------------- distinct

adars::distinct! {
    pub type Label is new &'static str;
    #[cfg(any())]
    pub type Gone is new u8;
    pub type r#Raw is new u16;
}

#[test]
fn distinct_with_lifetimes_cfg_and_raw_names() {
    let l = Label("x");
    assert_eq!(l.0, "x");
    let r = Raw(3);
    assert_eq!(r.0, 3);
}

// ------------------------------------------------------------- tasking

/// `try_call` must not block when the server is not waiting on the entry.
#[test]
fn try_call_never_blocks() {
    let hub = Hub::new();
    let e = hub.entry::<u8, u8>();
    let server = thread::spawn(move || {
        let _hub = hub;
        thread::sleep(Duration::from_millis(300));
    });
    let start = Instant::now();
    assert_eq!(e.try_call(1), Err(CallError::NotReady(1)));
    assert!(start.elapsed() < Duration::from_millis(200));
    assert_eq!(e.count(), 0, "a refused call must leave the queue");
    server.join().unwrap();
}

/// Retry a conditional-style call until the server is blocked on the entry.
fn until_ready(mut f: impl FnMut() -> Result<u8, CallError<u8>>) -> u8 {
    let start = Instant::now();
    loop {
        match f() {
            Ok(v) => return v,
            Err(CallError::NotReady(_) | CallError::TimedOut(_))
                if start.elapsed() < Duration::from_secs(10) =>
            {
                thread::sleep(Duration::from_millis(1));
            }
            Err(e) => panic!("unexpected {e:?}"),
        }
    }
}

#[test]
fn conditional_and_zero_timeout_calls_rendezvous_with_a_waiting_server() {
    let hub = Hub::new();
    let e = hub.entry::<u8, u8>();
    let caller = e.clone();
    let server = thread::spawn(move || {
        let _hub = hub;
        for _ in 0..2 {
            e.accept(|x| x + 1);
        }
    });
    assert_eq!(until_ready(|| caller.try_call(1)), 2);
    assert_eq!(until_ready(|| caller.call_timeout(5, Duration::ZERO)), 6);
    server.join().unwrap();
}

#[test]
fn huge_timeouts_mean_no_deadline() {
    let hub = Hub::new();
    let e = hub.entry::<u8, u8>();
    let caller = e.clone();
    let server = thread::spawn(move || {
        let _hub = hub;
        let r = Select::new()
            .accept(&e, |_, x| x * 2)
            .or_delay(Duration::MAX)
            .run();
        assert_eq!(r, Selected::Accepted(0));
    });
    assert_eq!(caller.call_timeout(4, Duration::MAX), Ok(8));
    server.join().unwrap();
}

/// A panic inside a protected operation must wake blocked entries, which
/// then panic instead of waiting forever.
#[test]
fn protected_poison_wakes_waiters() {
    let p = Arc::new(Protected::new(0u32));
    let (tx, rx) = mpsc::channel();
    let waiter = {
        let p = p.clone();
        thread::spawn(move || {
            let r = catch_unwind(AssertUnwindSafe(|| p.entry(|v| *v > 0, |v| *v)));
            tx.send(r.is_err()).unwrap();
        })
    };
    thread::sleep(Duration::from_millis(50));
    let poisoner = {
        let p = p.clone();
        thread::spawn(move || {
            p.procedure(|v| {
                *v = 1;
                panic!("boom");
            })
        })
    };
    assert!(poisoner.join().is_err());
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(5)),
        Ok(true),
        "the waiter hung or did not panic"
    );
    waiter.join().unwrap();
}

/// A refused `try_call` must return at once, not after another caller's
/// accept body finishes. The race (the call queues while the server is
/// waiting, then the server takes a different entry) is hit in some rounds
/// only, so the test runs many.
#[test]
#[cfg_attr(miri, ignore = "timing")]
fn refused_try_call_does_not_wait_for_another_accept_body() {
    use std::sync::Barrier;
    const ROUNDS: usize = 25;
    const BODY: Duration = Duration::from_millis(150);
    let hub = Hub::new();
    let a = hub.entry::<(), ()>();
    let b = hub.entry::<(), ()>();
    let (a2, b2) = (a.clone(), b.clone());
    let server = thread::spawn(move || {
        let _hub = hub;
        let mut b_calls = 0;
        while b_calls < ROUNDS {
            let r = Select::new()
                .accept(&b, |_, ()| thread::sleep(BODY))
                .accept(&a, |_, ()| ())
                .run();
            if r == Selected::Accepted(0) {
                b_calls += 1;
            }
        }
    });
    let mut worst = Duration::ZERO;
    for _ in 0..ROUNDS {
        thread::sleep(Duration::from_millis(10)); // let the server block in select
        let bar = Arc::new(Barrier::new(2));
        let (bb, b3) = (bar.clone(), b2.clone());
        let caller = thread::spawn(move || {
            bb.wait();
            b3.call(()).unwrap();
        });
        bar.wait();
        let t = Instant::now();
        if a2.try_call(()).is_err() {
            worst = worst.max(t.elapsed());
        }
        caller.join().unwrap();
    }
    server.join().unwrap();
    assert!(worst < BODY / 2, "a refused try_call blocked for {worst:?}");
}

// ------------------------------------------------------------- second review

#[derive(Clone, Copy, Debug, PartialEq, adars::BitField)]
enum Cmd {
    A = 1 << 2,
    B = 8,
    C = (16 >> 1) + 1,
}

#[adars::layout(u8)]
#[derive(Debug, PartialEq)]
struct CmdReg {
    #[bits(0..=3)]
    c: Cmd,
}

/// Shift operators in a discriminant must not hide the following variants.
#[test]
fn bitfield_discriminants_with_shifts() {
    use adars::BitField;
    assert_eq!(Cmd::BITS, 4);
    for c in [Cmd::A, Cmd::B, Cmd::C] {
        assert_eq!(Cmd::from_raw(c.to_raw()), Some(c));
        let r = CmdReg { c };
        assert_eq!(CmdReg::from_bits(r.to_bits()), Ok(r));
    }
}

pub struct Split {
    n: u8,
    v: Vec<u8>,
}

#[invariant(self.n < 10)]
impl Split {
    pub fn n(&self) -> u8 {
        self.n
    }
}

/// A second impl block with the same invariant defines its own check.
#[invariant(self.n < 10)]
impl Split {
    pub fn bump(&mut self) {
        self.n += 1;
    }

    /// A std borrowing type written without a lifetime.
    #[allow(unknown_lints, mismatched_lifetime_syntaxes)]
    pub fn values(&mut self) -> std::slice::IterMut<u8> {
        self.v.iter_mut()
    }
}

#[test]
fn invariant_split_across_impl_blocks() {
    let mut s = Split { n: 8, v: vec![1] };
    s.bump();
    assert_eq!(s.n(), 9);
    s.values().for_each(|x| *x += 1);
    assert!(panic_message(|| s.bump()).contains("violated on exit from `bump`"));
}

/// `result` inside a condition passed through a `macro_rules!` fragment.
macro_rules! with_post {
    ($name:ident, $cond:expr) => {
        #[post($cond)]
        fn $name(x: u8) -> u8 {
            x
        }
    };
}
with_post!(positive, result > 0);

#[test]
fn result_from_a_macro_fragment() {
    assert_eq!(positive(3), 3);
    assert!(
        panic_message(|| {
            positive(0);
        })
        .contains("postcondition failed in `positive`: result > 0")
    );
}

/// `skip_missed` is constant time and never overflows.
#[test]
#[cfg_attr(miri, ignore = "timing")]
fn skip_missed_is_fast_and_total() {
    use adars::Periodic;
    let start = Instant::now();
    let mut p = Periodic::starting_at(start, Duration::from_nanos(1));
    thread::sleep(Duration::from_millis(20));
    let t = Instant::now();
    let k = p.skip_missed();
    assert!(
        t.elapsed() < Duration::from_millis(5),
        "took {:?}",
        t.elapsed()
    );
    assert!(k >= 20_000_000, "{k}");
    assert!(p.next_release() <= Instant::now());
    assert!(p.next_release() + Duration::from_nanos(1) > t);

    let mut far = Periodic::starting_at(Instant::now(), Duration::MAX);
    assert_eq!(far.skip_missed(), 0);
}

/// A server whose Hub is dropped elsewhere must not block forever.
#[test]
fn select_after_hub_drop_is_tasking_error() {
    let hub = Hub::new();
    let e = hub.entry::<(), ()>();
    let server = thread::spawn(move || e.accept(|()| ()));
    thread::sleep(Duration::from_millis(20));
    drop(hub);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || tx.send(server.join().is_err()).unwrap());
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(5)),
        Ok(true),
        "the server hung or returned"
    );
}

// ------------------------------------------------------------- 0.1.1

struct Pretty {
    open: bool,
    moving: bool,
    v: Vec<u8>,
}

impl Pretty {
    #[pre(!(self.open && self.moving))]
    fn unary_not(&self) {}

    #[pre(s.parse::<i64>().is_ok() == (s.len() > 1))]
    fn turbofish(&self, s: &str) {
        let _ = s;
    }

    #[pre(self.v.iter().all(|b| *b < 10) && self.v[0..1] == [1] && -x <= 0)]
    fn closures_ranges_negation(&self, x: i32) {
        let _ = x;
    }
}

/// Contract text in panic messages reads as the source was written.
#[test]
fn contract_messages_print_like_source() {
    let p = Pretty {
        open: true,
        moving: true,
        v: vec![1, 20],
    };
    assert!(panic_message(|| p.unary_not()).ends_with("`unary_not`: !(self.open && self.moving)"));
    assert!(
        panic_message(|| p.turbofish("xy")).ends_with("s.parse::<i64>().is_ok() == (s.len() > 1)")
    );
    assert!(
        panic_message(|| p.closures_ranges_negation(1))
            .ends_with("self.v.iter().all(|b| *b < 10) && self.v[0..1] == [1] && -x <= 0")
    );
}

/// Modular values compare with the base type on the right, like ranged
/// ones. (Base on the left is deliberately absent: see the ranged docs.)
#[test]
fn modular_orders_against_the_base_type() {
    use adars::ModU8;
    let h = ModU8::<24>::lit::<7>();
    assert!(h == 7u8 && h < 8u8 && h > 6u8);
    // Adding `impl PartialEq<Ranged..> for i32` would break this inference:
    let total: i32 = 4950;
    assert_eq!(total, (0..100).sum());
}

/// Integer text outside the range is a range error with its value, even
/// beyond the base type.
#[test]
fn parse_out_of_range_reports_the_value() {
    use adars::{ModU8, ParseRangedError, RangedU8};
    for (text, value) in [("300", 300), ("101", 101), ("-5", -5)] {
        match text.parse::<RangedU8<0, 100>>() {
            Err(ParseRangedError::Range(e)) => assert_eq!(e.value, value),
            other => panic!("{text}: {other:?}"),
        }
    }
    assert!(matches!(
        "x".parse::<RangedU8<0, 100>>(),
        Err(ParseRangedError::Int(_))
    ));
    match "300".parse::<ModU8<24>>() {
        Err(ParseRangedError::Range(e)) => assert_eq!((e.value, e.min, e.max), (300, 0, 23)),
        other => panic!("{other:?}"),
    }
    assert_eq!("23".parse::<ModU8<24>>().unwrap(), 23u8);
}

#[test]
fn ranged_checked_div_rem_neg_and_sum() {
    use adars::{RangedI8, RangedU8};
    type Pct = RangedU8<10, 100>;
    let p = Pct::lit::<90>();
    assert_eq!(p.checked_div(3).unwrap(), 30u8);
    assert_eq!(p.checked_div(10).unwrap_err().value, 9);
    assert_eq!(p.checked_rem(7).unwrap_err().value, 6);
    type T = RangedI8<-10, 5>;
    assert_eq!(T::lit::<-5>().checked_neg().unwrap(), 5i8);
    assert_eq!(T::lit::<-10>().checked_neg().unwrap_err().value, 10);
    let total: u8 = [Pct::lit::<60>(), Pct::lit::<50>()].iter().sum();
    assert_eq!(total, 110);
}

#[test]
#[should_panic(expected = "attempt to divide by zero")]
fn ranged_checked_div_by_zero_panics() {
    let _ = adars::RangedU8::<0, 9>::lit::<4>().checked_div(0);
}

#[test]
fn modular_sum_and_product_wrap() {
    use adars::ModU8;
    type H = ModU8<24>;
    let hours = [H::lit::<20>(), H::lit::<5>(), H::lit::<3>()];
    assert_eq!(hours.iter().sum::<H>(), 4u8);
    assert_eq!(hours.into_iter().product::<H>(), (20 * 5 * 3 % 24) as u8);
    assert_eq!(std::iter::empty::<H>().product::<H>(), 1u8);
    assert_eq!(std::iter::empty::<ModU8<1>>().product::<ModU8<1>>(), 0u8);
}

#[test]
fn pointer_sized_ranged_types_are_bit_fields() {
    use adars::{BitField, RangedIsize, RangedUsize};
    type Idx = RangedUsize<0, 1000>;
    type Off = RangedIsize<-8, 7>;
    assert_eq!((Idx::BITS, Off::BITS), (10, 4));
    let i = Idx::new(999).unwrap();
    assert_eq!(Idx::from_raw(i.to_raw()), Some(i));
    let o = Off::new(-8).unwrap();
    assert_eq!(o.to_raw(), 0b1000);
    assert_eq!(Off::from_raw(0b1000), Some(o));
    assert_eq!(Idx::from_raw(1001), None);
}

#[test]
fn decimal_parse_accepts_trailing_zeros_past_scale() {
    use adars::{Decimal, DecimalError};
    type Money = Decimal<12, 2>;
    assert_eq!(Money::parse("1.500").unwrap(), Money::lit("1.50"));
    assert_eq!(Money::parse("-2.5_000").unwrap(), Money::lit("-2.50"));
    assert_eq!(Money::parse("1.501"), Err(DecimalError::TooPrecise));
    assert_eq!(Money::parse("1.5000001"), Err(DecimalError::TooPrecise));
    assert_eq!(
        Decimal::<4, 0>::parse("12.0").unwrap(),
        Decimal::<4, 0>::lit("12")
    );
    assert_eq!(Money::parse("1.50_"), Err(DecimalError::Syntax));
}

#[test]
fn bitfield_enum_with_negative_codes_is_narrow() {
    use adars::BitField;
    #[derive(Clone, Copy, Debug, PartialEq, BitField)]
    #[repr(i8)]
    enum Trim {
        Down = -2,
        Level = 0,
        Up = 1,
    }
    assert_eq!(Trim::BITS, 2);
    assert_eq!(Trim::Down.to_raw(), 0b10);
    assert_eq!(Trim::from_raw(0b10), Some(Trim::Down));
    assert_eq!(Trim::from_raw(0b01), Some(Trim::Up));
    assert_eq!(Trim::from_raw(0b11), None);
    assert_eq!(Trim::from_raw(u64::MAX), None);
}

/// A parameter used only in a contract does not warn when contracts are
/// compiled out (checked by the `assertion-policy-ignore` CI job, which
/// denies warnings).
#[adars::pre(limit > 0)]
fn contract_only_param(x: u32, limit: u32) -> u32 {
    x
}

#[test]
fn contract_only_param_compiles() {
    assert_eq!(contract_only_param(3, 1), 3);
}
