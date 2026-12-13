// Checks are compiled out under the ignore policy; see contracts_ignored.rs.
#![cfg(not(feature = "assertion-policy-ignore"))]

use std::panic::catch_unwind;

use adars::{invariant, post, pre};

/// The panic message of `f`, or `None` if it did not panic.
fn panic_msg(f: impl FnOnce() + std::panic::UnwindSafe) -> Option<String> {
    let err = catch_unwind(f).err()?;
    Some(
        err.downcast_ref::<String>()
            .cloned()
            .or_else(|| err.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default(),
    )
}

#[pre(b != 0, "division by zero")]
#[post(result * b <= a)]
fn div(a: u32, b: u32) -> u32 {
    a / b
}

#[test]
fn pre_and_post_on_free_functions() {
    assert_eq!(div(7, 2), 3);
    let msg = panic_msg(|| {
        div(1, 0);
    })
    .unwrap();
    assert_eq!(
        msg,
        "precondition failed in `div`: b != 0 (division by zero)"
    );
}

#[post(result >= 10, "always at least ten")]
fn buggy(x: u32) -> u32 {
    if x > 5 {
        return x * 2; // early return is still checked
    }
    x
}

#[test]
fn post_checks_early_returns() {
    assert_eq!(buggy(6), 12);
    let msg = panic_msg(|| {
        buggy(3);
    })
    .unwrap();
    assert!(
        msg.starts_with("postcondition failed in `buggy`: result >= 10"),
        "{msg}"
    );
}

#[post(result.as_ref().map_or(true, |n| *n % 2 == 0))]
fn parse_double(s: &str) -> Result<u32, std::num::ParseIntError> {
    let n: u32 = s.parse()?;
    Ok(n * 2)
}

#[test]
fn post_works_with_question_mark() {
    assert_eq!(parse_double("21"), Ok(42));
    assert!(parse_double("x").is_err());
}

struct Stack {
    items: Vec<i32>,
    cap: usize,
}

#[invariant(self.items.len() <= self.cap)]
impl Stack {
    #[pre(cap > 0)]
    pub fn new(cap: usize) -> Self {
        Stack {
            items: Vec::new(),
            cap,
        }
    }

    #[pre(!self.is_full(), "push on a full stack")]
    #[post(self.items.len() == old(self.items.len()) + 1)]
    #[post(self.top() == Some(&x))]
    pub fn push(&mut self, x: i32) {
        self.items.push(x);
    }

    #[pre(!self.items.is_empty())]
    #[post(self.items.len() == old(self.items.len()) - 1)]
    pub fn pop(&mut self) -> i32 {
        self.items.pop().unwrap()
    }

    pub fn top(&self) -> Option<&i32> {
        self.items.last()
    }

    pub fn is_full(&self) -> bool {
        self.items.len() >= self.cap
    }

    /// Returns `&mut`, so the invariant is not checked here.
    pub fn top_mut(&mut self) -> Option<&mut i32> {
        self.items.last_mut()
    }

    /// Private: allowed to break the invariant.
    fn force_push(&mut self, x: i32) {
        self.items.push(x);
    }

    /// Public, and leaves the stack broken: caught on exit.
    pub fn overfill(&mut self) {
        self.force_push(0);
        self.force_push(0);
    }

    /// Consumes `self` and returns `Self`: the result is checked.
    pub fn with_cap(mut self, cap: usize) -> Self {
        self.cap = cap;
        self
    }
}

#[test]
fn invariant_and_method_contracts() {
    let mut s = Stack::new(2);
    s.push(1);
    s.push(2);
    if let Some(t) = s.top_mut() {
        *t = 5;
    }
    assert_eq!(s.pop(), 5);
    s.force_push(9); // private: unchecked
    assert_eq!(s.items, [1, 9]);

    let msg = panic_msg(|| {
        let mut s = Stack::new(2);
        s.push(1);
        s.push(2);
        s.push(3);
    })
    .unwrap();
    assert_eq!(
        msg,
        "precondition failed in `push`: !self.is_full() (push on a full stack)"
    );

    let msg = panic_msg(|| Stack::new(1).overfill()).unwrap();
    assert_eq!(
        msg,
        "type invariant of `Stack` violated on exit from `overfill`: self.items.len() <= self.cap"
    );

    let msg = panic_msg(|| {
        let mut s = Stack::new(3);
        s.push(1);
        s.push(2);
        let _ = s.with_cap(1);
    })
    .unwrap();
    assert!(msg.contains("on exit from `with_cap`"), "{msg}");

    assert!(
        panic_msg(|| {
            Stack::new(0);
        })
        .unwrap()
        .contains("cap > 0")
    );
}

/// The precondition runs before `old(..)` is captured, so a violated
/// precondition is reported instead of an index-out-of-bounds panic.
#[pre(i < v.len())]
#[post(v[i] == old(v[i]) + 1)]
fn bump(v: &mut [u32], i: usize) {
    v[i] += 1;
}

#[test]
fn preconditions_run_before_old_captures() {
    let mut v = vec![1, 2];
    bump(&mut v, 1);
    assert_eq!(v, [1, 3]);
    let msg = panic_msg(|| bump(&mut [0], 5)).unwrap();
    assert!(msg.starts_with("precondition failed in `bump`"), "{msg}");
}

#[pre(!v.is_empty())]
#[post(*result >= 0)]
fn first_mut(v: &mut [i32]) -> &mut i32 {
    &mut v[0]
}

#[post(result.clone().count() == n)]
fn evens(n: usize) -> impl Iterator<Item = usize> + Clone {
    (0..n).map(|x| x * 2)
}

#[pre(xs.len() < 100)]
#[post(result.len() == xs.len())]
fn apply<T, F>(xs: &[T], f: F) -> Vec<T>
where
    F: Fn(&T) -> T,
{
    xs.iter().map(f).collect()
}

#[pre(n < 20)]
const fn factorial(n: u64) -> u64 {
    if n == 0 { 1 } else { n * factorial(n - 1) }
}

#[test]
fn awkward_signatures() {
    let mut v = [1, 2];
    *first_mut(&mut v) = 7;
    assert_eq!(v, [7, 2]);
    assert_eq!(evens(3).collect::<Vec<_>>(), [0, 2, 4]);
    assert_eq!(apply(&[1, 2], |x| x * 10), [10, 20]);
    const F5: u64 = factorial(5);
    assert_eq!(F5, 120);
    assert!(
        panic_msg(|| {
            factorial(25);
        })
        .is_some()
    );
}

fn one() -> u8 {
    1
}

pub struct WithConst {
    v: u32,
}

/// Regression: an associated const with a function-pointer type and a block
/// value is not a method, and must not be parsed as one.
#[invariant(self.v < 100)]
impl WithConst {
    pub const F: fn() -> u8 = { one };

    pub fn bump(&mut self) {
        self.v += 60;
    }
}

#[pre(a > 0 && b > 0)]
fn both(a: u32, b: u32) -> u32 {
    a + b
}

#[test]
fn regressions() {
    let mut w = WithConst { v: 0 };
    w.bump();
    assert_eq!((WithConst::F)(), 1);
    assert!(
        panic_msg(move || w.bump())
            .unwrap()
            .contains("on exit from `bump`")
    );
    // `&&` must survive message cleanup.
    assert_eq!(
        panic_msg(|| {
            both(0, 1);
        })
        .unwrap(),
        "precondition failed in `both`: a > 0 && b > 0"
    );
}

// ------------------------------------------------------------ async #[post]

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    use std::task::{Context, Poll, Waker};
    let mut f = std::pin::pin!(f);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

/// Pending once before it is ready, so the wrapped body really suspends.
async fn yield_once() {
    let mut done = false;
    std::future::poll_fn(|cx| {
        if done {
            std::task::Poll::Ready(())
        } else {
            done = true;
            cx.waker().wake_by_ref();
            std::task::Poll::Pending
        }
    })
    .await
}

#[pre(n < 100)]
#[post(result == n * 2, "doubled")]
async fn double_async(n: u32) -> u32 {
    yield_once().await;
    n * 2
}

#[post(result < 10)]
async fn broken_async(n: u32) -> u32 {
    yield_once().await;
    n
}

#[post(result.is_err() || result.as_ref().is_ok_and(|v| *v > 0))]
async fn parse_async(s: &str) -> Result<u32, std::num::ParseIntError> {
    yield_once().await;
    let v: u32 = s.parse()?;
    if v == 0 {
        return Ok(1);
    }
    Ok(v)
}

async fn unit_async_inner() {}

#[post(*n == old(*n) + 1)]
async fn bump_async(n: &mut u32) {
    unit_async_inner().await;
    *n += 1;
}

struct Counter {
    n: u32,
}

impl Counter {
    #[post(self.n == old(self.n) + by)]
    async fn add(&mut self, by: u32) -> u32 {
        yield_once().await;
        self.n += by;
        self.n
    }
}

#[test]
fn post_on_async_fn() {
    assert_eq!(block_on(double_async(4)), 8);
    assert_eq!(block_on(broken_async(3)), 3);
    let msg = panic_msg(|| {
        block_on(broken_async(12));
    })
    .unwrap();
    assert!(msg.contains("result < 10"), "{msg}");
    assert_eq!(block_on(parse_async("7")), Ok(7));
    assert_eq!(block_on(parse_async("0")), Ok(1));
    assert!(block_on(parse_async("x")).is_err());
    let mut n = 1;
    block_on(bump_async(&mut n));
    assert_eq!(n, 2);
    let mut c = Counter { n: 1 };
    assert_eq!(block_on(c.add(2)), 3);
    assert_eq!(c.n, 3);
    // The future is lazy: nothing is checked until it is polled.
    let fut = double_async(500);
    drop(fut);
    assert!(
        panic_msg(|| {
            block_on(double_async(500));
        })
        .is_some()
    );
}
