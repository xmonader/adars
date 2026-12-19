//! `prove!`, `Ghost` and `ghost!` with contracts on.
#![cfg(not(feature = "assertion-policy-ignore"))]

use adars::{Ghost, ghost, invariant, post, pre, prove};
use std::panic::catch_unwind;

fn msg(e: Box<dyn std::any::Any + Send>) -> String {
    match e.downcast::<String>() {
        Ok(s) => *s,
        Err(e) => e
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .unwrap_or_default(),
    }
}

#[test]
fn prove_passes_and_fails_with_text() {
    prove!(1 + 1 == 2);
    prove!(true, "fine");
    let x = std::hint::black_box(3);
    let e = catch_unwind(|| prove!(x > 5)).unwrap_err();
    let m = msg(e);
    assert!(m.starts_with("assertion failed in `"), "{m}");
    assert!(m.ends_with(": x > 5"), "{m}");
    let e = catch_unwind(|| prove!(x > 5, "too small")).unwrap_err();
    assert!(msg(e).ends_with(": x > 5 (too small)"));
}

pub struct Counter {
    n: u32,
    history: Ghost<Vec<u32>>,
}

#[invariant(self.history.get().len() as u32 == self.n)]
impl Counter {
    pub fn new() -> Self {
        Counter {
            n: 0,
            history: Ghost::from_fn(Vec::new),
        }
    }

    #[post(self.history.get().len() == old(self.history.clone()).get().len() + 1)]
    pub fn bump(&mut self) {
        self.n += 1;
        let n = self.n;
        self.history.update(|h| h.push(n));
        ghost! { prove!(self.history.get().last() == Some(&n)); }
    }

    // Breaks the invariant: forgets the ghost.
    pub fn bump_wrong(&mut self) {
        self.n += 1;
    }

    #[pre(!self.history.get().is_empty())]
    pub fn last(&self) -> u32 {
        *self.history.get().last().unwrap()
    }
}

#[test]
fn ghost_in_struct_invariant_and_old() {
    let mut c = Counter::new();
    c.bump();
    c.bump();
    assert_eq!(c.last(), 2);
    assert!(catch_unwind(move || c.bump_wrong()).is_err());
    assert!(catch_unwind(|| Counter::new().last()).is_err());
}

#[test]
fn ghost_api() {
    let mut g = Ghost::new(1u32);
    g.set(5);
    g.update(|v| *v += 1);
    assert_eq!(*g.get(), 6);
    assert_eq!(g.clone(), g);
    assert_eq!(format!("{g:?}"), "Ghost(6)");
    assert_eq!(*Ghost::<u8>::default().get(), 0);
    assert_eq!(g.into_inner(), 6);
    assert_eq!(std::mem::size_of::<Ghost<u64>>(), 8);
}

/// `prove!` must not pick up a user's own `panic!` or `stringify!`.
mod shadowed_std_macros {
    #[allow(unused_macros)]
    macro_rules! panic {
        ($($t:tt)*) => {
            ()
        };
    }
    #[allow(unused_macros)]
    macro_rules! stringify {
        ($($t:tt)*) => {
            "shadowed"
        };
    }

    #[test]
    #[should_panic(expected = "assertion failed in `ghost::shadowed_std_macros`: 1 + 1 == 3")]
    fn prove_uses_core_macros() {
        adars::prove!(1 + 1 == 3);
    }
}
