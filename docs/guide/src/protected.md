# Protected objects

A protected object is shared state that you can only reach through
operations the object itself defines, and whose operations can wait for a
condition to become true. In `adars` it is `Protected<T>`: a value of type
`T` behind a lock, with a built-in way to say "wait until this holds, then
act".

Waiting operations block the calling thread, so they belong on OS
threads, not inside async tasks; see
[Limitations](limitations.md#tasking).

This chapter shows the bug it removes, the basic operations, the timed and
conditional forms, exactly what happens on a panic, and four complete
patterns.

## The problem in plain Rust

Waiting for a condition on shared state in std means a `Mutex`, a `Condvar`
and a loop. Here is a bounded buffer the way it is often written first:

```rust,ignore
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};

struct Buffer {
    items: Mutex<VecDeque<u32>>,
    not_empty: Condvar,
    not_full: Condvar,
}

impl Buffer {
    fn get(&self) -> u32 {
        let mut q = self.items.lock().unwrap();
        if q.is_empty() {                      // bug: `if`, not `while`
            q = self.not_empty.wait(q).unwrap();
        }
        let x = q.pop_front().unwrap();        // may panic: queue still empty
        self.not_full.notify_one();
        x
    }

    fn put(&self, x: u32) {
        let mut q = self.items.lock().unwrap();
        while q.len() >= 4 {
            q = self.not_full.wait(q).unwrap();
        }
        q.push_back(x);
        // bug: forgot self.not_empty.notify_one()
    }
}
```

Two bugs are in this code, and both compile and mostly work.

- `Condvar::wait` can return without anyone notifying it (a spurious
  wakeup), and another consumer can take the item between the notification
  and your wakeup. The condition must be re-checked in a `while` loop, not
  an `if`. The `unwrap` after the `if` then panics on an empty queue.
- `put` forgets to notify. A consumer that went to sleep on an empty buffer
  sleeps until some unrelated call happens to wake it, or forever.

Every new operation also has to remember which condition variable to
signal, and `notify_one` can wake the wrong kind of waiter. Timeouts add
more arithmetic: `wait_timeout` returns early on a wakeup, so you recompute
the time left on each pass of the loop.

## The Ada idea

Ada calls a lock-protected object with operations a *protected object*.
It has three kinds of operation:

- A *function* reads the state.
- A *procedure* changes the state.
- An *entry* changes the state too, but carries a *barrier*, a boolean
  condition. The caller waits until the barrier is true, and the body runs
  in the same locked region, so the barrier still holds when the body
  starts.

After every procedure or entry finishes, the runtime checks the barriers of
the waiting entries again. Nobody writes a wait loop or a notify call, so
nobody can get them wrong.

## Basics

Create the object with `Protected::new` and share it with an `Arc`.

```rust
use std::collections::VecDeque;
use adars::Protected;

let buffer = Protected::new(VecDeque::new());

// A procedure changes the state.
buffer.procedure(|q| q.push_back(1));
buffer.procedure(|q| q.push_back(2));

// A function reads it.
let len = buffer.function(|q| q.len());
assert_eq!(len, 2);

// An entry: (barrier, body). The barrier holds, so this returns at once.
let first = buffer.entry(|q| !q.is_empty(), |q| q.pop_front().unwrap());
assert_eq!(first, 1);
```

The signatures, with `T` the protected state:

| Method | Closure arguments | Returns |
|--------|-------------------|---------|
| `function(f)` | `f: FnOnce(&T) -> R` | `R` |
| `procedure(f)` | `f: FnOnce(&mut T) -> R` | `R` |
| `entry(barrier, body)` | `barrier: Fn(&T) -> bool`, `body: FnOnce(&mut T) -> R` | `R` |
| `entry_timeout(d, barrier, body)` | as `entry`, `d: Duration` | `Option<R>` |
| `entry_until(t, barrier, body)` | as `entry`, `t: Instant` | `Option<R>` |
| `try_entry(barrier, body)` | as `entry` | `Option<R>` |
| `get_mut()` | `&mut self` | `&mut T` |
| `into_inner()` | `self` | `T` |

All operations take `&self` except `get_mut` and `into_inner`, so a
`Protected<T>` in an `Arc` can be used from any thread.

### Functions, procedures and entries

Use the weakest operation that does the job.

- Use `function` to look at the state. The closure gets `&T`, so the
  compiler stops you from changing it.
- Use `procedure` to change the state when no condition is needed, such as
  setting a flag or pushing to an unbounded queue.
- Use `entry` when the operation is only valid once the state satisfies a
  condition.

Closures can return values of any type, so a procedure can report what it
did:

```rust
use adars::Protected;

let counter = Protected::new(0u32);
let old = counter.procedure(|n| {
    let old = *n;
    *n += 1;
    old
});
assert_eq!(old, 0);
assert_eq!(counter.function(|n| *n), 1);
```

A function returns by value, so it cannot hand out a reference into the
state. That would let the reference outlive the lock.

```rust,compile_fail
use adars::Protected;

let p = Protected::new(vec![1, 2, 3]);
let first: &i32 = p.function(|v| &v[0]);
```

```text
error: lifetime may not live long enough
```

Return a copy or a computed value instead: `p.function(|v| v[0])`.

One difference from Ada: functions here take the same exclusive lock as
procedures. In Ada, several callers may run functions at the same time.
Here they take turns, so `Protected<T>` is not a readers/writer lock. If
you have many readers and rare writers and the read is slow, a
`std::sync::RwLock` fits better.

### Barriers are checked again after every change

A barrier is a closure `Fn(&T) -> bool`. It runs under the lock, possibly
several times, and its result is only meaningful at that instant. After
every `procedure` and every entry body, all waiting entries are woken and
test their barriers again. If a barrier is still false, the caller goes
back to sleep.

```rust
use std::sync::Arc;
use std::thread;
use adars::Protected;

let flag = Arc::new(Protected::new(false));

let waiter = {
    let flag = flag.clone();
    thread::spawn(move || {
        // Blocks until another thread sets the flag.
        flag.entry(|set| *set, |_| "released")
    })
};

flag.procedure(|set| *set = true);
assert_eq!(waiter.join().unwrap(), "released");
```

It does not matter whether the waiter or the setter runs first. If the flag
is already set when the waiter arrives, the barrier is true on the first
check and the entry returns at once. If the waiter arrived first, the
procedure wakes it. There is no window in which the signal can be lost.

The barrier and the body run under one lock hold. Between "the barrier is
true" and "the body starts" no other thread can change the state, so you
may rely on the barrier inside the body, as the buffer example does when it
calls `pop_front().unwrap()`.

Barriers must be free of side effects and quick. They can run many times
and on wakeups caused by unrelated calls.

### Spurious wakeups are not your problem

`Protected` loops on the barrier internally. Your barrier is simply
re-tested, and the entry returns only when it is true. You never see a
wakeup with a false condition, and you cannot forget the loop.

### Waking is automatic and broad

The wake-up after a change is a `notify_all` on one condition variable. Any
waiter whose barrier became true proceeds; the others sleep again. This is
simple and safe, and it costs a few extra wakeups when many threads wait on
different conditions. If you have thousands of waiters on one object with
different barriers, expect a thundering herd. For the usual handful it does
not matter.

## Timed and conditional entries

The plain `entry` waits as long as it takes. Three variants bound the wait
and return `Option<R>`: `None` means the body did not run.

| Form | Ada | Waits |
|------|-----|-------|
| `entry` | `E;` | until the barrier holds |
| `entry_timeout(d, ..)` | `select E; or delay d; end select;` | at most `d` |
| `entry_until(t, ..)` | `select E; or delay until t; end select;` | until instant `t` |
| `try_entry(..)` | `select E; else ...; end select;` | not at all |

```rust
use std::time::Duration;
use adars::Protected;

let tokens = Protected::new(0u32);

// Conditional: the barrier is false now, so the body does not run.
assert_eq!(tokens.try_entry(|n| *n > 0, |n| { *n -= 1; }), None);

// Timed: nobody adds a token, so this gives up after 5 ms.
let r = tokens.entry_timeout(Duration::from_millis(5), |n| *n > 0, |n| { *n -= 1; });
assert_eq!(r, None);

// With a token present, both succeed.
tokens.procedure(|n| *n += 2);
assert_eq!(tokens.try_entry(|n| *n > 0, |n| { *n -= 1; }), Some(()));
let r = tokens.entry_timeout(Duration::from_millis(5), |n| *n > 0, |n| { *n -= 1; });
assert_eq!(r, Some(()));
assert_eq!(tokens.function(|n| *n), 0);
```

What these forms guarantee:

- A timed call that returns `None` has not run the body and has not
  changed the state. The call is withdrawn. Nothing is queued on the object,
  because there is no queue: a waiting entry is just a thread sleeping on a
  condition variable.
- The barrier is tested one last time after the timeout expires, under the
  lock. If it became true right at the deadline, the body runs and you get
  `Some`. A `None` therefore means the barrier was false at the end of the
  wait, not just that time ran out.
- `entry_until` with a deadline that has already passed behaves like
  `try_entry`: the barrier is tested once.
- `entry_timeout` with a zero duration does the same.
- The timeout is a total. A wakeup that finds the barrier false does not
  restart the clock, and you do not recompute the remaining time yourself.

Because the closures are consumed only if they run, you can retry with fresh
closures after a `None`. Anything the body would have moved is not moved.

An absolute deadline is useful when one budget covers several steps:

```rust
use std::time::{Duration, Instant};
use adars::Protected;

let a = Protected::new(1u32);
let b = Protected::new(0u32);

let deadline = Instant::now() + Duration::from_millis(50);
let from_a = a.entry_until(deadline, |n| *n > 0, |n| std::mem::take(n));
let from_b = b.entry_until(deadline, |n| *n > 0, |n| std::mem::take(n));
assert_eq!(from_a, Some(1));
// b never gets a value, so the shared deadline expires.
assert_eq!(from_b, None);
```

The second call only gets whatever time is left of the 50 ms, or none.

## Owning the state: `get_mut` and `into_inner`

While you hold `&mut Protected<T>` or the `Protected<T>` itself, no other
thread can be using it, so no lock is needed.

```rust
use adars::Protected;

let mut log = Protected::new(Vec::<String>::new());
log.procedure(|v| v.push("started".into()));

// Setup or teardown on one thread: borrow without locking.
log.get_mut().push("configured".into());

// Take the state back out once the work is over.
let lines = log.into_inner();
assert_eq!(lines, ["started", "configured"]);
```

With an `Arc<Protected<T>>`, get the value back with `Arc::try_unwrap` after
joining every thread that holds a clone:

```rust
use std::sync::Arc;
use std::thread;
use adars::Protected;

let total = Arc::new(Protected::new(0u64));
let workers: Vec<_> = (1..=4)
    .map(|i| {
        let total = total.clone();
        thread::spawn(move || total.procedure(|t| *t += i))
    })
    .collect();
for w in workers {
    w.join().unwrap();
}
let total = Arc::try_unwrap(total).expect("all clones are gone").into_inner();
assert_eq!(total, 10);
```

`Protected<T>` also has `Default` (when `T: Default`) and `Debug`. The
`Debug` output shows the state, or `Protected(<locked>)` when another thread
holds the lock at that moment.

## What happens on a panic

If a closure panics inside `procedure`, `entry`, `entry_timeout`,
`entry_until` or `try_entry`, the object is *poisoned*. This is std's
`Mutex` poisoning, and `Protected` does not hide it: every later operation
on the object panics with

```text
protected object poisoned by an earlier panic
```

That includes `function`, `get_mut` and `into_inner`. The reasoning is that
a panic in the middle of a body may have left the state half updated, and an
invariant you cannot trust is worse than a loud failure.

```rust
use std::panic::{catch_unwind, AssertUnwindSafe};
use adars::Protected;

let p = Protected::new(vec![1, 2, 3]);

let r = catch_unwind(AssertUnwindSafe(|| {
    p.procedure(|v| {
        v.clear();
        panic!("half done");
    })
}));
assert!(r.is_err());

// Every later call panics, even a read.
let r = catch_unwind(AssertUnwindSafe(|| p.function(|v| v.len())));
assert!(r.is_err());
```

Threads that are waiting in an entry when the panic happens do not hang.
The lock is released as the panic unwinds, and every waiter is woken. Each
of them finds the object poisoned and panics too, instead of sleeping on a
barrier that can no longer become true. A thread joined on such a waiter
sees `Err` from `join`.

A panic in a *barrier* also poisons the object, because barriers run under
the same lock. Keep barriers to plain comparisons.

A `Protected` has no `clear_poison`. A poisoned object is finished: build a
new one. If your design must survive a panic in a body, validate before
mutating, or run fallible work outside the lock and apply the result with a
short procedure.

## Ordering and fairness

The code guarantees the following, and nothing more.

- Mutual exclusion: operations never overlap.
- A barrier is tested under the lock before its body runs, and the body runs
  under the same hold.
- After a procedure or entry body finishes, every waiter wakes and tests its
  barrier.
- No lost wakeups, no spurious returns.

It does not guarantee first-come, first-served order. Ada's rule that
entries already queued run before new callers (the "eggshell" rule) is not
implemented. A thread whose barrier just opened can lose the lock to a
newcomer and go back to waiting. The object stays live, since someone always
makes progress, but a particular waiter is not promised a turn within any
bound. If you need strict FIFO service, use a channel or the
[rendezvous](rendezvous.md) entries, whose per-entry queues are FIFO.

## Patterns

### Bounded buffer

This is the example from the start of the chapter, with the bugs gone. Two
producers and two consumers share a four-slot buffer.

```rust
use std::collections::VecDeque;
use std::sync::Arc;
use std::thread;
use adars::Protected;

const CAP: usize = 4;
let buf = Arc::new(Protected::new(VecDeque::<u32>::new()));

let producers: Vec<_> = (0..2)
    .map(|p| {
        let buf = buf.clone();
        thread::spawn(move || {
            for i in 0..50 {
                // entry Put when not full
                buf.entry(|q| q.len() < CAP, |q| q.push_back(p * 100 + i));
            }
        })
    })
    .collect();

let consumers: Vec<_> = (0..2)
    .map(|_| {
        let buf = buf.clone();
        thread::spawn(move || {
            let mut sum = 0;
            for _ in 0..50 {
                // entry Get when not empty
                sum += buf.entry(|q| !q.is_empty(), |q| q.pop_front().unwrap());
            }
            sum
        })
    })
    .collect();

for p in producers {
    p.join().unwrap();
}
let total: u32 = consumers.into_iter().map(|c| c.join().unwrap()).sum();
// 0..50 summed, plus 100..150 summed.
assert_eq!(total, 1225 + (100 * 50 + 1225));
assert_eq!(buf.function(|q| q.len()), 0);
```

The producers and consumers each do the same total number of operations, so
every thread finishes. Nothing here signals anything.

### A counting semaphore and a resource pool

A semaphore is a number that entries wait on. A pool is the same idea with
the resources in the state, so taking one hands you a real value.

```rust
use std::sync::Arc;
use std::thread;
use adars::Protected;

#[derive(Debug)]
struct Pool {
    free: Vec<u32>, // ids of idle connections
}

let pool = Arc::new(Protected::new(Pool { free: vec![1, 2] }));

let handles: Vec<_> = (0..6)
    .map(|_| {
        let pool = pool.clone();
        thread::spawn(move || {
            // Wait until a connection is free, and take it.
            let conn = pool.entry(|p| !p.free.is_empty(), |p| p.free.pop().unwrap());
            assert!(conn == 1 || conn == 2);
            // ... use the connection outside the lock ...
            // Give it back; waiting entries re-check their barriers.
            pool.procedure(|p| p.free.push(conn));
        })
    })
    .collect();
for h in handles {
    h.join().unwrap();
}
let mut free = Arc::try_unwrap(pool).unwrap().into_inner().free;
free.sort();
assert_eq!(free, [1, 2]);
```

Use the connection outside the protected call. The lock is held only to
take and return it. A client that cannot wait forever uses
`entry_timeout` and treats `None` as "pool busy".

```rust
use std::time::Duration;
use adars::Protected;

let pool = Protected::new(Vec::<u32>::new()); // empty: nothing is free
let conn = pool.entry_timeout(Duration::from_millis(5), |p| !p.is_empty(), |p| p.pop());
assert_eq!(conn, None); // report "busy" to the caller instead of hanging
```

### Wait until a count reaches N

A one-shot barrier (like `std::sync::Barrier`, but the waiters need no
generation counter) is a counter and an entry whose barrier is `count >= n`.
Because the barrier is only a condition on the state, it can be anything:
this one also lets a late thread through at once.

```rust
use std::sync::Arc;
use std::thread;
use adars::Protected;

const N: u32 = 4;
let arrived = Arc::new(Protected::new(0u32));

let handles: Vec<_> = (0..N)
    .map(|_| {
        let arrived = arrived.clone();
        thread::spawn(move || {
            arrived.procedure(|n| *n += 1);
            // Nobody continues until all N have arrived.
            arrived.entry(|n| *n >= N, |n| *n)
        })
    })
    .collect();

for h in handles {
    assert_eq!(h.join().unwrap(), N);
}
```

### Readers and a writer: wait for a version

A common need is "wait until the state is at least version v". The barrier
compares against the version, and the body copies out what the reader
wants. This is a safe replacement for a hand-written
`while version < v { cv.wait() }`.

```rust
use std::sync::Arc;
use std::thread;
use adars::Protected;

#[derive(Default)]
struct Config {
    version: u32,
    text: String,
}

let cfg = Arc::new(Protected::new(Config::default()));

let reader = {
    let cfg = cfg.clone();
    thread::spawn(move || {
        // Wait for the third revision, then copy it out.
        cfg.entry(|c| c.version >= 3, |c| c.text.clone())
    })
};

for v in 1..=3 {
    cfg.procedure(|c| {
        c.version = v;
        c.text = format!("revision {v}");
    });
}
let seen = reader.join().unwrap();
// The reader ran after version 3 was published, possibly after later ones.
assert!(seen.starts_with("revision "));
```

Here the reader may see revision 3 or any later one. If you need exactly
the state at version 3, keep the history in `T`.

### A stop flag that wakes sleepers

A worker that sleeps between jobs should wake the moment it is told to
stop, not at the end of its sleep. A timed entry whose barrier is the stop
flag does both.

```rust
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use adars::Protected;

let stop = Arc::new(Protected::new(false));

let worker = {
    let stop = stop.clone();
    thread::spawn(move || {
        let mut rounds = 0u32;
        // Each round "sleeps" up to 2 ms, and ends the loop early on stop.
        while stop
            .entry_timeout(Duration::from_millis(2), |s| *s, |_| ())
            .is_none()
        {
            rounds += 1;
        }
        rounds
    })
};

thread::sleep(Duration::from_millis(10));
stop.procedure(|s| *s = true);
let rounds = worker.join().unwrap();
println!("worker ran {rounds} rounds before stopping");
```

The worker's loop ends in a bounded time after `stop` is set, whatever the
timing. The number of rounds depends on the scheduler, so the example does
not assert on it.

## Pitfalls and limits

- **Do not block inside a body or barrier.** They run with the lock held.
  Sleeping, doing I/O, calling `join`, or calling an operation on the *same*
  object stalls every other caller. Calling a protected operation on the
  same object from inside its own closure deadlocks or panics (it is a
  re-lock of a `std` mutex). Copy out what you need
  and do slow work after the call returns.
- **Do not take two protected objects in opposite orders.** Nesting is
  allowed (a body may call another object), but two threads nesting in
  opposite orders deadlock like any two mutexes. Keep one order, or avoid
  nesting.
- **A barrier must depend only on the state.** It sees `&T` and nothing
  else. If it reads a clock or another object, a change there will not wake
  the waiter.
- **Barriers need a change to be re-checked.** A waiter wakes only after a
  procedure or entry body on this object. If the state changes by another
  route (an atomic outside the object), the waiter will not notice. Put
  every input to a barrier inside `T`.
- **No cancellation of a plain `entry`.** A thread blocked in `entry` stays
  blocked until the barrier holds or the object is poisoned. Give the
  barrier a shutdown condition (`|s| s.stopping || ...`) or use
  `entry_timeout`.
- **Poisoning is permanent.** See above. Test your bodies, and prefer
  validating before mutating.
- **Reads are exclusive.** Many slow readers contend. See the note on
  functions.
- **Wake-ups are broadcast.** Plenty of waiters on different barriers mean
  plenty of re-checks.
- **No FIFO guarantee.** See above.
- **It needs `std`.** `Protected` is behind the default `std` feature.

## Compared with other approaches

- **`Mutex` + `Condvar`.** `Protected` is a `Mutex` and a `Condvar` with
  the loop and the notification written once. Use them directly when you
  need several condition variables to avoid broadcast wakeups, or
  `notify_one` for a hand-off. `Condvar::wait_while` and `wait_timeout_while`
  exist in std and remove the spurious-wakeup loop, but you must still call
  `notify_*` after every change that could open a barrier.
- **`RwLock`.** Many readers can hold it at once, which `Protected` does not
  do. It has no waiting-for-a-condition feature, so you still need a
  `Condvar` (with a `Mutex`) for that.
- **`std::sync::Barrier`.** A reusable rendezvous of N threads, with a
  leader flag. The counter pattern above is not reusable by itself, but it
  can wait on any condition, not only "N have arrived".
- **`parking_lot`.** Its `Mutex` and `Condvar` are smaller and faster and
  its mutexes do not poison. Its condition variables still have the same
  manual protocol of waiting in a loop and notifying. `Protected` is about
  removing that protocol, not about speed.
- **Channels (`std::sync::mpsc`, `crossbeam-channel`).** A channel moves
  messages and is the right tool when work flows one way from producers to
  consumers. Shared state with conditions on it (a pool, a counter, a
  flag, a map plus "wait until key exists") does not fit a message
  stream well. A bounded channel is the bounded buffer above.
- **Async runtimes.** `tokio::sync::Notify`, `Semaphore` and
  `watch` serve the same needs for futures. `Protected` blocks an OS thread
  and must not be used across `.await`.

## Cheat sheet

| You want to | Use |
|-------------|-----|
| Read the state | `p.function(\|s\| ...)` |
| Change the state | `p.procedure(\|s\| ...)` |
| Wait for a condition, then change the state | `p.entry(\|s\| cond, \|s\| ...)` |
| Wait at most a duration | `p.entry_timeout(d, barrier, body)` |
| Wait until an instant | `p.entry_until(t, barrier, body)` |
| Act only if the condition holds now | `p.try_entry(barrier, body)` |
| Access without locking (you own it) | `p.get_mut()` |
| Take the state out | `p.into_inner()` |
| Share across threads | `Arc<Protected<T>>` |

The related chapters are [Task entries and rendezvous](rendezvous.md) for a
server that owns its state and [Periodic tasks](periodic.md) for fixed-rate
loops.
