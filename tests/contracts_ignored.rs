//! With `assertion-policy-ignore` (Ada's `Assertion_Policy (Ignore)`),
//! contracts compile to nothing and a violation goes unnoticed.
#![cfg(feature = "assertion-policy-ignore")]

use adars::{invariant, post, pre};

#[pre(x > 100)]
#[post(result == 0)]
fn identity(x: u32) -> u32 {
    x
}

struct Never;

#[invariant(false)]
impl Never {
    pub fn make() -> Self {
        Never
    }
}

#[test]
fn contracts_are_not_checked() {
    assert_eq!(identity(1), 1);
    let _ = Never::make();
}

#[adars::loops]
fn loops_are_not_checked() -> u32 {
    let mut n = 0;
    while n < 3 {
        adars::loop_invariant!(n > 100);
        adars::loop_variant!(decreases n);
        n += 1;
    }
    n
}

#[test]
fn loop_checks_are_not_checked() {
    assert_eq!(loops_are_not_checked(), 3);
}
