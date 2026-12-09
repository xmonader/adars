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
