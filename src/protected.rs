//! Protected objects: Ada's `protected` types with barrier-guarded entries.

use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Shared state reached only through three kinds of protected operation:
///
/// | Ada                               | adars                                  |
/// |-----------------------------------|----------------------------------------|
/// | `function F return R`             | [`function`](Self::function): reads the state |
/// | `procedure P`                     | [`procedure`](Self::procedure): changes the state |
/// | `entry E when Barrier`            | [`entry`](Self::entry): waits for the barrier, then changes the state |
/// | `select E; or delay D; end select`| [`entry_timeout`](Self::entry_timeout)  |
/// | `select E; or delay until T; ...` | [`entry_until`](Self::entry_until)      |
/// | `select E; else ...; end select`  | [`try_entry`](Self::try_entry)          |
///
/// After every procedure and entry body, the barriers of waiting entries are
/// checked again. You never call `notify`, and a waiter never sees a spurious
/// wakeup.
///
/// ```
/// use std::collections::VecDeque;
/// use adars::Protected;
///
/// let buffer = Protected::new(VecDeque::new());
/// buffer.procedure(|q| q.push_back(1));
/// let x = buffer.entry(|q| !q.is_empty(), |q| q.pop_front().unwrap());
/// assert_eq!(x, 1);
/// ```
///
/// # Differences from Ada
///
/// - Functions take the same exclusive lock as procedures. Ada lets
///   functions read concurrently.
/// - Ada's "eggshell" rule, where entries already queued run before new
///   callers, is not enforced. An entry whose barrier opened can lose the
///   lock to a newcomer and then waits again, so liveness holds but
///   ordering is not FIFO.
/// - A panic inside an operation poisons the object, and every later call
///   panics too: a corrupted invariant is never hidden.
pub struct Protected<T> {
    state: Mutex<T>,
    changed: Condvar,
}

impl<T> Protected<T> {
    /// A protected object holding `state`.
    pub const fn new(state: T) -> Self {
        Self {
            state: Mutex::new(state),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, T> {
        self.state
            .lock()
            .expect("protected object poisoned by an earlier panic")
    }

    /// Wakes every waiter when dropped, after the lock is released, even if
    /// the operation panicked. A waiter then sees the poisoned lock and
    /// panics too instead of waiting forever.
    fn notifier(&self) -> Notify<'_> {
        Notify(&self.changed)
    }

    /// A protected function: read the state.
    pub fn function<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        f(&self.lock())
    }

    /// A protected procedure: change the state, then wake waiting entries so
    /// they check their barriers again.
    pub fn procedure<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let _notify = self.notifier();
        let mut guard = self.lock();
        f(&mut guard)
    }

    /// A protected entry: block until `barrier` holds, then run `body` under
    /// the same lock, so the barrier still holds when `body` starts.
    ///
    /// # Panics
    ///
    /// If `barrier` or `body` panics (the object is then poisoned), or if the object is already poisoned.
    pub fn entry<R>(&self, barrier: impl Fn(&T) -> bool, body: impl FnOnce(&mut T) -> R) -> R {
        let _notify = self.notifier();
        let guard = self.lock();
        let mut guard = self
            .changed
            .wait_while(guard, |s| !barrier(s))
            .expect("protected object poisoned by an earlier panic");
        body(&mut guard)
    }

    /// A timed entry call: like [`entry`](Self::entry), but returns `None`
    /// if the barrier is still closed after `timeout`.
    ///
    /// # Panics
    ///
    /// If `barrier` or `body` panics (the object is then poisoned), or if the object is already poisoned.
    pub fn entry_timeout<R>(
        &self,
        timeout: Duration,
        barrier: impl Fn(&T) -> bool,
        body: impl FnOnce(&mut T) -> R,
    ) -> Option<R> {
        let _notify = self.notifier();
        let guard = self.lock();
        let (mut guard, _) = self
            .changed
            .wait_timeout_while(guard, timeout, |s| !barrier(s))
            .expect("protected object poisoned by an earlier panic");
        if !barrier(&guard) {
            return None;
        }
        Some(body(&mut guard))
    }

    /// A timed entry call with an absolute deadline: Ada's `delay until`.
    pub fn entry_until<R>(
        &self,
        deadline: Instant,
        barrier: impl Fn(&T) -> bool,
        body: impl FnOnce(&mut T) -> R,
    ) -> Option<R> {
        let timeout = deadline.saturating_duration_since(Instant::now());
        self.entry_timeout(timeout, barrier, body)
    }

    /// A conditional entry call: run `body` only if `barrier` holds now,
    /// otherwise return `None` at once.
    pub fn try_entry<R>(
        &self,
        barrier: impl Fn(&T) -> bool,
        body: impl FnOnce(&mut T) -> R,
    ) -> Option<R> {
        let _notify = self.notifier();
        let mut guard = self.lock();
        if !barrier(&guard) {
            return None;
        }
        Some(body(&mut guard))
    }

    /// Exclusive access with no locking, given `&mut self`.
    ///
    /// # Panics
    ///
    /// If an earlier operation panicked and poisoned the object.
    pub fn get_mut(&mut self) -> &mut T {
        self.state
            .get_mut()
            .expect("protected object poisoned by an earlier panic")
    }

    /// Take the state out.
    ///
    /// # Panics
    ///
    /// If an earlier operation panicked and poisoned the object.
    pub fn into_inner(self) -> T {
        self.state
            .into_inner()
            .expect("protected object poisoned by an earlier panic")
    }
}

struct Notify<'a>(&'a Condvar);

impl Drop for Notify<'_> {
    fn drop(&mut self) {
        self.0.notify_all();
    }
}

impl<T: Default> Default for Protected<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Protected<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.state.try_lock() {
            Ok(s) => f.debug_tuple("Protected").field(&*s).finish(),
            Err(_) => f.write_str("Protected(<locked>)"),
        }
    }
}
