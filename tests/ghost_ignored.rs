//! Under `assertion-policy-ignore`, ghosts are zero-sized and `prove!` and
//! ghost updates are not evaluated.
#![cfg(feature = "assertion-policy-ignore")]

use adars::{Ghost, ghost, prove};
use std::cell::Cell;

#[test]
fn prove_is_not_evaluated() {
    let hits = Cell::new(0);
    let probe = || {
        hits.set(hits.get() + 1);
        false
    };
    prove!(probe());
    prove!(probe(), "never");
    assert_eq!(hits.get(), 0);
}

#[test]
fn ghost_is_zero_sized_and_inert() {
    assert_eq!(std::mem::size_of::<Ghost<u64>>(), 0);
    let hits = Cell::new(0);
    let mut g = Ghost::from_fn(|| {
        hits.set(1);
        7u64
    });
    g.update(|_| hits.set(2));
    ghost! { hits.set(3); let _ = g.get(); }
    assert_eq!(hits.get(), 0);
    assert_eq!(g, Ghost::default());
}

/// `new` and `set` get their argument evaluated, so it must be dropped,
/// not leaked.
#[test]
fn new_and_set_drop_their_argument() {
    use std::rc::Rc;
    let shared = Rc::new(());
    let mut g = Ghost::new(Rc::clone(&shared));
    assert_eq!(Rc::strong_count(&shared), 1);
    g.set(Rc::clone(&shared));
    assert_eq!(Rc::strong_count(&shared), 1);
}
