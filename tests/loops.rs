//! Loop invariants and variants.
#![cfg(not(feature = "assertion-policy-ignore"))]

use adars::{loop_invariant, loops};
use std::panic::catch_unwind;

fn panic_msg<R>(f: impl FnOnce() -> R + std::panic::UnwindSafe) -> String {
    let e = catch_unwind(f).err().expect("expected a panic");
    e.downcast_ref::<String>()
        .cloned()
        .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap()
}

#[loops]
fn bsearch(v: &[i32], key: i32) -> Option<usize> {
    let (mut lo, mut hi) = (0, v.len());
    while lo < hi {
        loop_invariant!(lo <= hi && hi <= v.len());
        loop_variant!(decreases hi - lo);
        let mid = lo + (hi - lo) / 2;
        if v[mid] == key {
            return Some(mid);
        } else if v[mid] < key {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    None
}

#[test]
fn binary_search_works() {
    let v = [1, 3, 5, 7, 9, 11];
    assert_eq!(bsearch(&v, 7), Some(3));
    assert_eq!(bsearch(&v, 4), None);
}

#[test]
fn invariant_holds_and_fails() {
    let mut n = 0;
    for i in 0..5 {
        loop_invariant!(n == i * 2, "n tracks i");
        n += 2;
    }
    let m = panic_msg(|| {
        let mut x = 0;
        while x < 5 {
            loop_invariant!(x < 3, "x stays small");
            x += 1;
        }
    });
    assert_eq!(m, "loop invariant failed in `loops`: x < 3 (x stays small)");
}

#[loops]
fn named(limit: u32) {
    let mut x = 0;
    while x < limit {
        loop_invariant!(x < 2);
        x += 1;
    }
}

#[test]
fn attribute_names_function() {
    assert_eq!(
        panic_msg(|| named(5)),
        "loop invariant failed in `named`: x < 2"
    );
}

#[loops]
fn count_down(mut n: u32) -> u32 {
    let mut steps = 0;
    loop {
        loop_variant!(decreases n);
        if n == 0 {
            break steps;
        }
        n -= 1;
        steps += 1;
    }
}

#[loops]
fn count_up(n: u32) -> u32 {
    let mut i = 0;
    for _ in 0..n {
        loop_variant!(increases i);
        i += 1;
    }
    i
}

#[test]
fn variants_make_progress() {
    assert_eq!(count_down(5), 5);
    assert_eq!(count_up(7), 7);
}

#[loops]
fn stuck() {
    let mut n = 3u32;
    while n > 0 {
        loop_variant!(decreases n, "n must shrink");
        if n > 1 {
            n -= 1;
        }
    }
}

#[loops]
fn wrong_way() {
    let mut i = 0;
    while i < 10 {
        loop_variant!(increases 10 - i);
        i += 1;
    }
}

#[test]
fn non_progress_panics() {
    assert_eq!(
        panic_msg(stuck),
        "loop variant failed in `stuck`: n did not strictly decrease (n must shrink)"
    );
    assert_eq!(
        panic_msg(wrong_way),
        "loop variant failed in `wrong_way`: 10 - i did not strictly increase"
    );
}

#[loops]
fn nested(n: u32) -> u32 {
    let mut total = 0;
    let mut i = n;
    'outer: while i > 0 {
        loop_variant!(decreases i);
        let mut j = i;
        loop {
            loop_variant!(decreases j);
            loop_invariant!(j <= i);
            if j == 0 {
                i -= 1;
                continue 'outer;
            }
            if total > 1000 {
                break 'outer;
            }
            j -= 1;
            total += 1;
        }
    }
    total
}

#[test]
fn nested_loops_continue_break() {
    assert_eq!(nested(3), 6);
    assert_eq!(nested(0), 0);
}

#[loops]
fn skip_some(n: u32) -> u32 {
    let mut i = 0;
    let mut kept = 0;
    while i < n {
        i += 1;
        if i % 2 == 0 {
            continue;
        }
        loop_variant!(increases i);
        kept += 1;
    }
    kept
}

#[test]
fn continue_before_variant() {
    assert_eq!(skip_some(9), 5);
}

#[loops]
fn float_measure() -> f64 {
    let mut x = 1.0f64;
    while x > 0.01 {
        loop_variant!(decreases x);
        x /= 2.0;
    }
    x
}

#[test]
fn partial_ord_measure() {
    assert!(float_measure() <= 0.01);
}

#[loops]
fn two_variants() {
    let (mut a, mut b) = (10u32, 0u32);
    while a > 0 {
        loop_variant!(decreases a);
        loop_variant!(increases b);
        a -= 1;
        b += 1;
    }
}

#[test]
fn several_variants_in_one_loop() {
    two_variants();
}

// ------------------------------------------- with the other contracts

/// `#[loops]` outside the contract attributes: they expand first and
/// rewrite the body, and the loops must still be found.
#[loops]
#[adars::pre(n < 100)]
#[adars::post(result == n)]
fn count_outer(n: u32, stuck: bool) -> u32 {
    let mut i = 0;
    while i < n {
        loop_variant!(decreases n - i);
        if !stuck {
            i += 1;
        }
    }
    i
}

/// `#[loops]` inside: it expands first.
#[adars::pre(n < 100)]
#[adars::post(result == n)]
#[loops]
fn count_inner(n: u32, stuck: bool) -> u32 {
    let mut i = 0;
    while i < n {
        loop_variant!(decreases n - i);
        if !stuck {
            i += 1;
        }
    }
    i
}

#[test]
fn loops_compose_with_pre_and_post_in_both_orders() {
    for f in [count_outer, count_inner] {
        assert_eq!(f(5, false), 5);
        assert!(panic_msg(move || f(100, false)).starts_with("precondition failed"));
        assert!(panic_msg(move || f(3, true)).contains("n - i did not strictly decrease"));
    }
}

pub struct Tally {
    total: u64,
    cap: u64,
}

#[adars::invariant(self.total <= self.cap)]
impl Tally {
    pub fn new(cap: u64) -> Self {
        Tally { total: 0, cap }
    }

    /// Adds `1` for each step, up to the cap.
    #[loops]
    pub fn add_steps(&mut self, steps: u64) {
        let mut left = steps;
        while left > 0 && self.total < self.cap {
            loop_invariant!(self.total <= self.cap);
            loop_variant!(decreases left);
            self.total += 1;
            left -= 1;
        }
    }

    /// Breaks the invariant: the check on return must still run.
    #[loops]
    pub fn overfill(&mut self) {
        for _ in 0..=self.cap {
            self.total += 1;
        }
    }
}

#[test]
fn loops_compose_with_invariant() {
    let mut t = Tally::new(3);
    t.add_steps(10);
    assert_eq!(t.total, 3);
    let m = panic_msg(move || Tally::new(2).overfill());
    assert!(m.contains("invariant"), "{m}");
}
