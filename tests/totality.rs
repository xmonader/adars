//! `#[never_panics]` and `#[total]` leave behaviour alone at run time and
//! compose with the other contracts in either order. Their Kani harnesses
//! are exercised by `src/proofs.rs`.

use adars::{invariant, never_panics, post, pre, total};

#[never_panics]
fn clamp_to(x: i32, lo: i32, hi: i32) -> i32 {
    x.clamp(lo, hi)
}

#[never_panics]
#[pre(b != 0)]
fn div_outer(a: u32, b: u32) -> u32 {
    a / b
}

#[pre(b != 0)]
#[never_panics]
fn div_inner(a: u32, b: u32) -> u32 {
    a / b
}

#[total(unwind = 9)]
#[post(result <= 27)]
#[never_panics]
fn digit_sum(mut n: u8) -> u32 {
    let mut s = 0;
    while n > 0 {
        s += (n % 10) as u32;
        n /= 10;
    }
    s
}

#[post(result <= 27)]
#[total(unwind = 9)]
#[adars::never_panics]
fn digit_sum_post_first(n: u8) -> u32 {
    n.to_string().bytes().map(|b| (b - b'0') as u32).sum()
}

/// Promise only: generic functions need `manual`.
#[never_panics(manual)]
fn first_or<T: Copy>(v: &[T], d: T) -> T {
    v.first().copied().unwrap_or(d)
}

#[total(manual)]
async fn later(n: u8) -> u8 {
    n
}

struct Counter {
    n: u8,
}

#[invariant(self.n < 200)]
impl Counter {
    #[never_panics(assoc)]
    pub fn new(n: u8) -> Self {
        Counter { n: n % 200 }
    }

    #[never_panics]
    #[pre(self.n < 199)]
    pub fn bump(&mut self) {
        self.n += 1;
    }

    #[pre(self.n < 199)]
    #[total]
    pub fn bumped(mut self) -> Self {
        self.n += 1;
        self
    }

    #[total]
    pub fn get(&self) -> u8 {
        self.n
    }
}

#[test]
fn behaviour_is_unchanged() {
    assert_eq!(clamp_to(5, 0, 3), 3);
    assert_eq!(clamp_to(-5, 0, 3), 0);
    assert_eq!(div_outer(7, 2), 3);
    assert_eq!(div_inner(7, 2), 3);
    assert_eq!(digit_sum(99), 18);
    assert_eq!(digit_sum_post_first(99), 18);
    assert_eq!(first_or(&[], 4), 4);
    assert_eq!(first_or(&[1, 2], 4), 1);
    let mut c = Counter::new(250);
    assert_eq!(c.get(), 50);
    c.bump();
    assert_eq!(c.bumped().get(), 52);
}

#[cfg(not(feature = "assertion-policy-ignore"))]
fn panic_msg(f: impl FnOnce() + std::panic::UnwindSafe) -> String {
    let err = std::panic::catch_unwind(f).unwrap_err();
    err.downcast_ref::<String>().cloned().unwrap_or_default()
}

#[cfg(not(feature = "assertion-policy-ignore"))]
#[test]
fn other_contracts_still_checked_in_both_orders() {
    for m in [
        panic_msg(|| {
            div_outer(1, 0);
        }),
        panic_msg(|| {
            div_inner(1, 0);
        }),
    ] {
        assert!(m.contains("precondition failed"), "{m}");
    }
    let m = panic_msg(|| {
        let mut c = Counter { n: 199 };
        c.bump();
    });
    assert!(m.contains("precondition failed in `bump`"), "{m}");
}

#[test]
fn async_manual_compiles() {
    drop(later(1));
}
