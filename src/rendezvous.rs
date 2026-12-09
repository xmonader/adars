//! Rendezvous: Ada's task entries, `accept` and selective `select`.
//!
//! A server thread owns a [`Hub`] and creates [`Entry`] handles from it.
//! A caller's [`Entry::call`] blocks until the server accepts the call,
//! runs the accept body with the caller's input, and hands back the result.
//! The server waits on several entries at once with [`Select`], which adds
//! guards (`when`) and `else` / `delay` branches.
//!
//! | Ada                                     | adars                                   |
//! |-----------------------------------------|-----------------------------------------|
//! | `entry Put (X : Item);`                 | `let put = hub.entry::<Item, ()>();`    |
//! | `Server.Put (X);`                       | `put.call(x)`                           |
//! | `accept Put (X : Item) do ... end;`     | `put.accept(\|x\| ...)`                 |
//! | `select when C => accept A ... or accept B ... or delay D; end select;` | `Select::with(&mut s).when(\|s\| c, &a, ..).accept(&b, ..).or_delay(d).run()` |
//! | `select E (X); or delay D; end select;` | `e.call_timeout(x, d)`                  |
//! | `select E (X); else ...; end select;`   | `e.try_call(x)`                         |
//! | `E'Count`                               | `e.count()`                             |
//! | `Tasking_Error` (callee terminated)     | [`CallError::Terminated`]               |
//!
//! Every lock taken here is held only briefly and never while user code
//! runs.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

struct HubState {
    closed: bool,
    /// Entries a server is currently blocked on in a select, so a
    /// conditional call knows whether it would be accepted at once.
    waiting: Vec<usize>,
    next_id: usize,
}

struct Shared {
    state: Mutex<HubState>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, HubState> {
        // User code never runs under this lock, so it cannot be poisoned
        // by user code. Recover anyway rather than cascade a panic.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The server side of a task: creates entries, and terminates the task when
/// dropped. Pending and future calls then fail with
/// [`CallError::Terminated`].
///
/// Move the `Hub` into the server thread. While it is alive the task counts
/// as running, so if the server thread stops accepting but the `Hub` lives
/// on elsewhere, untimed calls wait forever. Ada avoids this because a task
/// and its entries are one object.
pub struct Hub {
    shared: Arc<Shared>,
}

impl Hub {
    /// A new, running task.
    #[must_use]
    pub fn new() -> Self {
        Hub {
            shared: Arc::new(Shared {
                state: Mutex::new(HubState {
                    closed: false,
                    waiting: Vec::new(),
                    next_id: 0,
                }),
                wake: Condvar::new(),
            }),
        }
    }

    /// Declare an entry that takes an `I` and replies with an `O`.
    #[must_use]
    pub fn entry<I, O>(&self) -> Entry<I, O> {
        let mut st = self.shared.lock();
        let id = st.next_id;
        st.next_id += 1;
        Entry {
            shared: self.shared.clone(),
            id,
            queue: Arc::new(Mutex::new(VecDeque::new())),
        }
    }
}

impl Default for Hub {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.wake.notify_all();
    }
}

impl fmt::Debug for Hub {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Hub")
    }
}

enum SlotState<I, O> {
    Queued(I),
    Accepted,
    Done(O),
    Failed,
    Finished,
}

struct Slot<I, O> {
    state: Mutex<SlotState<I, O>>,
}

impl<I, O> Slot<I, O> {
    fn state(&self) -> MutexGuard<'_, SlotState<I, O>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

type Queue<I, O> = Arc<Mutex<VecDeque<Arc<Slot<I, O>>>>>;

/// An entry of a task. Clone it freely and give it to callers.
pub struct Entry<I, O> {
    shared: Arc<Shared>,
    id: usize,
    queue: Queue<I, O>,
}

impl<I, O> Clone for Entry<I, O> {
    fn clone(&self) -> Self {
        Entry {
            shared: self.shared.clone(),
            id: self.id,
            queue: self.queue.clone(),
        }
    }
}

impl<I, O> fmt::Debug for Entry<I, O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry")
            .field("id", &self.id)
            .field("count", &self.count())
            .finish()
    }
}

/// Why an entry call did not take place. The input is handed back.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CallError<I> {
    /// The task has terminated (its [`Hub`] was dropped): Ada's
    /// `Tasking_Error`.
    Terminated(I),
    /// A timed call was not accepted in time.
    TimedOut(I),
    /// A conditional call found the server not waiting on this entry.
    NotReady(I),
}

impl<I> CallError<I> {
    /// The input of the call that did not happen.
    pub fn into_input(self) -> I {
        match self {
            Self::Terminated(i) | Self::TimedOut(i) | Self::NotReady(i) => i,
        }
    }
}

impl<I> fmt::Display for CallError<I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Terminated(_) => "entry call on a terminated task",
            Self::TimedOut(_) => "entry call timed out before being accepted",
            Self::NotReady(_) => "entry call not accepted immediately",
        })
    }
}

impl<I: fmt::Debug> std::error::Error for CallError<I> {}

enum Mode {
    Block,
    Until(Instant),
    Conditional,
}

impl<I, O> Entry<I, O> {
    fn queue(&self) -> MutexGuard<'_, VecDeque<Arc<Slot<I, O>>>> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Number of callers queued on this entry: Ada's `E'Count`.
    #[must_use]
    pub fn count(&self) -> usize {
        let _st = self.shared.lock();
        self.queue().len()
    }

    /// Call the entry and wait for the server to accept it and reply.
    ///
    /// If the accept body panics, the panic propagates to the caller too,
    /// as an exception in an accept body does in Ada.
    ///
    /// # Errors
    ///
    /// [`CallError::Terminated`] with the input if the task's `Hub` is gone.
    ///
    /// # Panics
    ///
    /// If the accept body panics while serving this call.
    pub fn call(&self, input: I) -> Result<O, CallError<I>> {
        self.call_with(input, Mode::Block)
    }

    /// A timed entry call: give up if the call is not *accepted* within
    /// `timeout`. A call already accepted runs to completion.
    ///
    /// # Errors
    ///
    /// [`CallError::TimedOut`] if not accepted in time, [`CallError::Terminated`] if the task's `Hub` is gone; both return the input.
    ///
    /// # Panics
    ///
    /// If the accept body panics while serving this call.
    pub fn call_timeout(&self, input: I, timeout: Duration) -> Result<O, CallError<I>> {
        // A timeout too large to represent means no deadline.
        match Instant::now().checked_add(timeout) {
            Some(deadline) => self.call_with(input, Mode::Until(deadline)),
            None => self.call_with(input, Mode::Block),
        }
    }

    /// A timed entry call with an absolute deadline.
    ///
    /// # Errors
    ///
    /// As [`call_timeout`](Self::call_timeout).
    ///
    /// # Panics
    ///
    /// If the accept body panics while serving this call.
    pub fn call_until(&self, input: I, deadline: Instant) -> Result<O, CallError<I>> {
        self.call_with(input, Mode::Until(deadline))
    }

    /// A conditional entry call: only if the server is waiting on this entry
    /// right now. Otherwise the input comes back as `NotReady`.
    ///
    /// # Errors
    ///
    /// [`CallError::NotReady`] if the task is not waiting to accept this entry now, [`CallError::Terminated`] if its `Hub` is gone; both return the input.
    ///
    /// # Panics
    ///
    /// If the accept body panics while serving this call.
    pub fn try_call(&self, input: I) -> Result<O, CallError<I>> {
        self.call_with(input, Mode::Conditional)
    }

    fn call_with(&self, input: I, mode: Mode) -> Result<O, CallError<I>> {
        let mut st = self.shared.lock();
        if st.closed {
            return Err(CallError::Terminated(input));
        }
        if matches!(mode, Mode::Conditional) && !st.waiting.contains(&self.id) {
            return Err(CallError::NotReady(input));
        }
        let slot = Arc::new(Slot {
            state: Mutex::new(SlotState::Queued(input)),
        });
        self.queue().push_back(slot.clone());
        self.shared.wake.notify_all();

        loop {
            {
                let mut s = slot.state();
                match std::mem::replace(&mut *s, SlotState::Finished) {
                    SlotState::Done(out) => return Ok(out),
                    SlotState::Failed => {
                        drop(s);
                        drop(st);
                        panic!("the accept body of this entry call panicked");
                    }
                    SlotState::Queued(input) => {
                        // A conditional call, or a timed call past its deadline,
                        // stays only while the server is blocked on this entry:
                        // the server then takes a queued call in the same
                        // critical section that clears its waiting mark, so once
                        // the mark is gone with the call still queued, the call
                        // was not accepted in time. `call_timeout(_, 0)` thus
                        // behaves like `try_call`, as `or delay 0.0` does in Ada.
                        let must_be_taken_now = match mode {
                            Mode::Conditional => true,
                            Mode::Until(d) => Instant::now() >= d,
                            Mode::Block => false,
                        };
                        if st.closed || (must_be_taken_now && !st.waiting.contains(&self.id)) {
                            self.queue().retain(|q| !Arc::ptr_eq(q, &slot));
                            return Err(match mode {
                                _ if st.closed => CallError::Terminated(input),
                                Mode::Conditional => CallError::NotReady(input),
                                _ => CallError::TimedOut(input),
                            });
                        }
                        *s = SlotState::Queued(input);
                    }
                    other => *s = other,
                }
            }
            let queued = matches!(*slot.state(), SlotState::Queued(_));
            st = match mode {
                Mode::Until(deadline) if queued && Instant::now() < deadline => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    self.shared
                        .wake
                        .wait_timeout(st, left)
                        .unwrap_or_else(|e| e.into_inner())
                        .0
                }
                _ => self.shared.wake.wait(st).unwrap_or_else(|e| e.into_inner()),
            };
        }
    }

    /// Server side: wait for one call, run `body` on its input and reply:
    /// Ada's `accept E (X) do ... end E;`.
    pub fn accept(&self, body: impl FnOnce(I) -> O) {
        Select::new().accept(self, |_, input| body(input)).run();
    }
}

/// Marks a slot `Failed` if the accept body unwinds, so the caller is
/// released instead of waiting forever.
struct Completion<'s, I, O> {
    shared: &'s Shared,
    slot: Arc<Slot<I, O>>,
    done: bool,
}

impl<I, O> Completion<'_, I, O> {
    fn finish(mut self, out: O) {
        let _st = self.shared.lock();
        *self.slot.state() = SlotState::Done(out);
        self.done = true;
        self.shared.wake.notify_all();
    }
}

impl<I, O> Drop for Completion<'_, I, O> {
    fn drop(&mut self) {
        if !self.done {
            let _st = self.shared.lock();
            *self.slot.state() = SlotState::Failed;
            self.shared.wake.notify_all();
        }
    }
}

/// One `accept` alternative of a select, with its types erased.
trait Alternative<S> {
    fn shared(&self) -> &Arc<Shared>;
    fn id(&self) -> usize;
    fn is_open(&self, state: &S) -> bool;
    /// Under the hub lock: take the first queued caller, if any.
    fn take(&mut self) -> bool;
    /// Without the hub lock: run the body for the taken caller and reply.
    fn serve(&mut self, state: &mut S);
}

struct Accept<'e, I, O, G, F> {
    entry: &'e Entry<I, O>,
    guard: G,
    body: Option<F>,
    taken: Option<(Arc<Slot<I, O>>, I)>,
}

impl<S, I, O, G, F> Alternative<S> for Accept<'_, I, O, G, F>
where
    G: Fn(&S) -> bool,
    F: FnOnce(&mut S, I) -> O,
{
    fn shared(&self) -> &Arc<Shared> {
        &self.entry.shared
    }
    fn id(&self) -> usize {
        self.entry.id
    }
    fn is_open(&self, state: &S) -> bool {
        (self.guard)(state)
    }
    fn take(&mut self) -> bool {
        let Some(slot) = self.entry.queue().pop_front() else {
            return false;
        };
        let input = match std::mem::replace(&mut *slot.state(), SlotState::Accepted) {
            SlotState::Queued(input) => input,
            _ => unreachable!("only queued slots are in an entry queue"),
        };
        self.taken = Some((slot, input));
        true
    }
    fn serve(&mut self, state: &mut S) {
        let (slot, input) = self.taken.take().expect("serve follows a successful take");
        let body = self
            .body
            .take()
            .expect("an alternative is served at most once");
        let completion = Completion {
            shared: &self.entry.shared,
            slot,
            done: false,
        };
        let out = body(state, input);
        completion.finish(out);
    }
}

enum Fallback {
    None,
    Else,
    Until(Instant),
    /// A delay too long to represent: wait without a deadline.
    Forever,
}

enum StateRef<'a, S> {
    Borrowed(&'a mut S),
    Owned(S),
}

/// Which branch of a [`Select`] ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Selected {
    /// The accept alternative with this index (in the order added) served a
    /// call.
    Accepted(usize),
    /// No call was waiting, so the `else` branch was taken.
    Else,
    /// No call arrived before the delay expired.
    TimedOut,
}

/// A selective accept: wait for a call on any of several entries.
///
/// ```
/// use std::thread;
/// use adars::rendezvous::{Hub, Select, Selected};
///
/// let hub = Hub::new();
/// let (put, get) = (hub.entry::<i32, ()>(), hub.entry::<(), i32>());
/// let (p, g) = (put.clone(), get.clone());
/// let server = thread::spawn(move || {
///     let mut buf = Vec::new();
///     for _ in 0..4 {
///         Select::with(&mut buf)
///             .when(|b| b.len() < 2, &put, |b, x| b.push(x))
///             .when(|b| !b.is_empty(), &get, |b, ()| b.remove(0))
///             .run();
///     }
///     drop(hub); // the task terminates
/// });
/// p.call(1).unwrap();
/// p.call(2).unwrap();
/// assert_eq!(g.call(()).unwrap(), 1);
/// assert_eq!(g.call(()).unwrap(), 2);
/// server.join().unwrap();
/// assert!(p.call(3).is_err()); // Tasking_Error: the task is gone
/// ```
///
/// Guards are evaluated once, when `run` starts, as in Ada. If every guard
/// is closed and there is neither `or_else` nor a delay, `run` panics:
/// Ada's `Program_Error`. Bodies receive the state passed to
/// [`Select::with`], so each alternative can update the task's local data.
#[must_use = "a select does nothing until `run` is called"]
pub struct Select<'a, S> {
    state: StateRef<'a, S>,
    alts: Vec<Box<dyn Alternative<S> + 'a>>,
    fallback: Fallback,
}

impl<'a> Select<'a, ()> {
    /// A select whose bodies need no shared state.
    pub fn new() -> Self {
        Select {
            state: StateRef::Owned(()),
            alts: Vec::new(),
            fallback: Fallback::None,
        }
    }
}

impl Default for Select<'_, ()> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a, S: 'a> Select<'a, S> {
    /// A select whose guards read, and whose bodies update, `state`.
    pub fn with(state: &'a mut S) -> Self {
        Select {
            state: StateRef::Borrowed(state),
            alts: Vec::new(),
            fallback: Fallback::None,
        }
    }

    /// An open alternative: `or accept E (X) do ... end;`.
    pub fn accept<I: 'a, O: 'a>(
        self,
        entry: &'a Entry<I, O>,
        body: impl FnOnce(&mut S, I) -> O + 'a,
    ) -> Self {
        self.when(|_| true, entry, body)
    }

    /// A guarded alternative: `or when Guard => accept E (X) do ... end;`.
    ///
    /// # Panics
    ///
    /// If `entry` belongs to a different `Hub` than the other alternatives.
    pub fn when<I: 'a, O: 'a>(
        mut self,
        guard: impl Fn(&S) -> bool + 'a,
        entry: &'a Entry<I, O>,
        body: impl FnOnce(&mut S, I) -> O + 'a,
    ) -> Self {
        if let Some(first) = self.alts.first() {
            assert!(
                Arc::ptr_eq(first.shared(), &entry.shared),
                "a select can only accept entries of one task (Hub)"
            );
        }
        self.alts.push(Box::new(Accept {
            entry,
            guard,
            body: Some(body),
            taken: None,
        }));
        self
    }

    /// `else`: take no call unless one is already waiting.
    pub fn or_else(mut self) -> Self {
        self.fallback = Fallback::Else;
        self
    }

    /// `or delay D`: give up after `timeout`.
    pub fn or_delay(mut self, timeout: Duration) -> Self {
        self.fallback = match Instant::now().checked_add(timeout) {
            Some(deadline) => Fallback::Until(deadline),
            None => Fallback::Forever,
        };
        self
    }

    /// `or delay until T`: give up at `deadline`.
    pub fn or_until(mut self, deadline: Instant) -> Self {
        self.fallback = Fallback::Until(deadline);
        self
    }

    /// Wait for a call on an open alternative, serve it, and say which
    /// branch ran.
    ///
    /// # Panics
    ///
    /// With Ada's `Program_Error` if every alternative is closed and there is no `or_else` or delay. A panic in the accepted body propagates here and to the caller.
    /// With `Tasking_Error` if the entries' `Hub` was dropped while this
    /// select waits.
    pub fn run(mut self) -> Selected {
        let state: &mut S = match &mut self.state {
            StateRef::Borrowed(s) => s,
            StateRef::Owned(s) => s,
        };
        let open: Vec<usize> = (0..self.alts.len())
            .filter(|&i| self.alts[i].is_open(state))
            .collect();

        let Some(shared) = self.alts.first().map(|a| a.shared().clone()) else {
            return match self.fallback {
                Fallback::Else => Selected::Else,
                Fallback::Until(deadline) => {
                    crate::periodic::delay_until(deadline);
                    Selected::TimedOut
                }
                Fallback::Forever => loop {
                    std::thread::sleep(Duration::from_secs(3600));
                },
                Fallback::None => {
                    panic!("select with no alternatives and no else or delay (Program_Error)")
                }
            };
        };
        if open.is_empty() && matches!(self.fallback, Fallback::None) {
            panic!(
                "select: every alternative is closed and there is no else or delay (Program_Error)"
            );
        }

        let mut st = shared.lock();
        loop {
            for &i in &open {
                if self.alts[i].take() {
                    drop(st);
                    self.alts[i].serve(state);
                    return Selected::Accepted(i);
                }
            }
            // The Hub is gone (dropped somewhere other than this server):
            // no call can arrive any more. Ada raises Tasking_Error.
            assert!(
                !st.closed,
                "select on entries whose Hub was dropped: the task is terminated (Tasking_Error)"
            );
            let deadline = match self.fallback {
                Fallback::Else => return Selected::Else,
                Fallback::Until(d) if Instant::now() >= d => return Selected::TimedOut,
                Fallback::Until(d) => Some(d),
                Fallback::None | Fallback::Forever => None,
            };
            let ids: Vec<usize> = open.iter().map(|&i| self.alts[i].id()).collect();
            st.waiting.extend(&ids);
            st = match deadline {
                Some(d) => {
                    let left = d.saturating_duration_since(Instant::now());
                    shared
                        .wake
                        .wait_timeout(st, left)
                        .unwrap_or_else(|e| e.into_inner())
                        .0
                }
                None => shared.wake.wait(st).unwrap_or_else(|e| e.into_inner()),
            };
            for id in ids {
                if let Some(p) = st.waiting.iter().position(|&w| w == id) {
                    st.waiting.swap_remove(p);
                }
            }
            // A conditional or expired timed caller stays queued only while
            // the server is marked as waiting. Now that the marks are gone,
            // wake such callers so they withdraw at once, instead of sleeping
            // until some later, unrelated notification (possibly never).
            shared.wake.notify_all();
        }
    }
}
