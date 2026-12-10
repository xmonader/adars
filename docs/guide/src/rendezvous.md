# Task entries and rendezvous

Some state is best owned by one thread that other threads talk to. The
owner decides when to listen, to whom, and what to do with each request.
Ada builds this into the language: a *task* declares *entries*, other tasks
*call* them, and the task *accepts* calls when it is ready. The call and the
accept meet in a *rendezvous*, and the caller gets a reply.

In `adars` the pieces are `Hub` (the task), `Entry<I, O>` (an entry taking
an `I` and replying with an `O`) and `Select` (wait on several entries at
once, with guards, `else` and `delay` branches).

Use this chapter when one thread should own mutable state and serve
several kinds of request. Use [Protected objects](protected.md) when the
state is shared and the callers can do the work themselves.

## The problem in plain Rust

The usual way to talk to a worker thread is a channel of requests, and a
channel per request for the reply:

```rust
use std::sync::mpsc::{channel, Sender};
use std::thread;

enum Request {
    Add(u32, u32, Sender<u32>), // the reply channel travels with the request
    Stop,
}

let (tx, rx) = channel();
let server = thread::spawn(move || {
    for req in rx {
        match req {
            Request::Add(a, b, reply) => {
                let _ = reply.send(a + b);
            }
            Request::Stop => break,
        }
    }
});

let (reply_tx, reply_rx) = channel();
tx.send(Request::Add(1, 2, reply_tx)).unwrap();
assert_eq!(reply_rx.recv().unwrap(), 3);

tx.send(Request::Stop).unwrap();
server.join().unwrap();
```

This works, and it is a fine design for many programs. It has costs that
grow with the server:

- Every request type is a variant of one enum, and every variant that wants
  an answer carries its own reply channel. The caller creates a channel per
  call and unwraps two `Result`s.
- The server cannot say "I will accept `Put` only when the buffer is not
  full". A request is already in the queue. To refuse it for now, the server
  must park it in a second collection and revisit it, which is a hand-built
  version of what you wanted the channel to do.
- The server takes requests in the order they arrived. It cannot prefer one
  kind over another without a second channel and a `select!`-style wait.
- A caller whose server is gone finds out through `send` or `recv` errors,
  and the request is lost, not handed back, unless you recover it from the
  `SendError`.
- "Try, but give up after 50 ms, and get my input back" needs
  `recv_timeout` on the reply channel. If it times out, the request may
  still be in the queue and the server will run it later, so the caller
  gave up on something that still happens.

## The Ada idea

A task declares entries, and an entry looks like a procedure call from the
outside: `Server.Put (Item)`. The caller blocks. The task, when it wants,
executes `accept Put (X : Item) do ... end;`. The body of the `accept` runs
in the task's thread, with the caller's argument, while the caller waits. When
the body ends, the caller resumes with the result, and both continue.

A *selective accept* (`select ... or ... end select`) lets the task wait on
several entries at once. Each alternative can have a *guard*
(`when Not_Full =>`), and the task can add an `else` branch (do not wait) or
a `delay` branch (wait at most so long). Callers can also withdraw: a
*conditional* entry call goes through only if the task is ready now, and a
*timed* call gives up after a delay. A withdrawn call never runs.

Because the caller and the accept body are synchronised, there is no queue
of requests the server has already "received" but not decided about. A call
is either waiting (and can be withdrawn) or being served.

## Basics

Create a `Hub`, declare an entry on it, hand clones of the entry to callers
and move the `Hub` into the server thread.

```rust
use std::thread;
use adars::Hub;

let hub = Hub::new();
let double = hub.entry::<u32, u32>();   // takes a u32, replies with a u32
let caller = double.clone();            // handles are cheap to clone

let server = thread::spawn(move || {
    let _task = hub;                    // the task lives as long as this thread
    for _ in 0..3 {
        double.accept(|x| x * 2);       // accept E (X) do ... end;
    }
});

assert_eq!(caller.call(1), Ok(2));
assert_eq!(caller.call(5), Ok(10));
assert_eq!(caller.call(21), Ok(42));
server.join().unwrap();
```

The three pieces:

- `Hub::new()` makes a running task. `hub.entry::<I, O>()` declares an
  entry. Dropping the `Hub` terminates the task.
- `Entry::call(input)` blocks until the server accepts and replies. It
  returns `Result<O, CallError<I>>`.
- `Entry::accept(body)` is the server side for one entry: block until a call
  arrives, run `body(input)`, and send its return value back.

`I` and `O` can be anything `Send`: tuples for several arguments, `()` for
none, a `Result` for a reply that can fail. An entry's types are its
contract, and the compiler checks every call and accept against them. There
is no enum to match and no wrong-variant branch.

### The Hub belongs to the server thread

Move the `Hub` into the server thread, as above. While the `Hub` is alive
the task counts as running. If the thread that was supposed to serve is gone
but the `Hub` is still kept alive somewhere else, callers wait forever.
Ada's tasks and their entries are one object, so this cannot happen there.
Here it is a convention you keep by moving the `Hub` into the server.

### Calls hand the input back

A call that does not take place returns an error that contains the input:

```rust
use std::time::Duration;
use adars::{CallError, Hub};

let hub = Hub::new();
let e = hub.entry::<String, usize>();

// Nobody is serving, so a conditional call is refused at once.
let err = e.try_call("a".to_string()).unwrap_err();
assert_eq!(err, CallError::NotReady("a".to_string()));

// A timed call gives up after the delay.
let err = e.call_timeout("b".to_string(), Duration::from_millis(5)).unwrap_err();
assert_eq!(err, CallError::TimedOut("b".to_string()));
assert_eq!(err.to_string(), "entry call timed out before being accepted");
assert_eq!(err.into_input(), "b"); // the input is not lost
assert_eq!(e.count(), 0);          // and the withdrawn call left nothing behind

// Once the Hub is dropped, the task is terminated.
drop(hub);
match e.call("c".to_string()) {
    Err(CallError::Terminated(input)) => assert_eq!(input, "c"),
    other => panic!("unexpected {other:?}"),
}
```

`CallError<I>` has three variants, all carrying the input `I`:

| Variant | Meaning | Ada |
|---------|---------|-----|
| `Terminated(I)` | the `Hub` was dropped, before or during the call | `Tasking_Error` |
| `TimedOut(I)` | a timed call was not accepted in time | the `delay` branch ran |
| `NotReady(I)` | a conditional call found the server not waiting | the `else` branch ran |

`CallError::into_input()` returns the input from any variant. The enum is
`#[non_exhaustive]`, so a `match` from outside the crate needs a wildcard
arm. It implements `Display` and `std::error::Error` (when `I: Debug`).

## The four ways to call

| Method | Waits | Withdraws when |
|--------|-------|----------------|
| `call(x)` | until the call is served | never (only `Terminated`) |
| `call_timeout(x, d)` | at most `d` for acceptance | not accepted within `d` |
| `call_until(x, t)` | until instant `t` for acceptance | not accepted by `t` |
| `try_call(x)` | not at all | the server is not waiting on this entry now |

Once the server has *accepted* a call, it runs to completion whatever the
timer says. A timeout limits the wait for the rendezvous to begin, not the
duration of the accept body. If you need a limit on the whole exchange, put
the limit in the server (a short body) and not in the caller.

### Conditional calls need a waiting server

`try_call` succeeds only if the server is blocked in a `select` (or
`accept`) on that entry at that moment. A server that is busy elsewhere
refuses it, even if it would serve the entry a microsecond later. To use it
you typically retry:

```rust
use std::thread;
use adars::{CallError, Hub};

let hub = Hub::new();
let e = hub.entry::<u32, u32>();
let caller = e.clone();

let server = thread::spawn(move || {
    let _task = hub;
    e.accept(|x| x + 1);
});

// Keep trying until the server is blocked on the entry.
let mut input = 41;
let answer = loop {
    match caller.try_call(input) {
        Ok(answer) => break answer,
        Err(CallError::Terminated(_)) => panic!("the server is gone"),
        Err(e) => {
            input = e.into_input();
            thread::yield_now();
        }
    }
};
assert_eq!(answer, 42);
server.join().unwrap();
```

Two consequences of this rule:

- A timed call whose deadline has already passed behaves like `try_call`.
  `call_timeout(x, Duration::ZERO)` is a conditional call, as `delay 0.0`
  is in Ada. It takes effect only if the server is waiting on the entry.
- A conditional call never rendezvous with a server that polls using
  `or_else`. A polling server is never blocked, so it is never "waiting".
  See the next section.

### How many callers are waiting: `count`

`Entry::count()` is Ada's `E'Count`: the number of callers queued on the
entry right now. A call that is being served is not counted. The value is a
snapshot that other threads may change as soon as you read it, so use it for
decisions the caller cannot invalidate (the server is the only one that
removes calls) and for tests.

Calls on one entry queue in the order they arrive, and the server takes the
oldest first:

```rust
use std::thread;
use adars::Hub;

let hub = Hub::new();
let e = hub.entry::<u32, u32>();

// Start three callers, each one queued before the next starts.
let mut callers = Vec::new();
for i in 1..=3 {
    let caller = e.clone();
    callers.push(thread::spawn(move || caller.call(i)));
    while e.count() < i as usize {
        thread::yield_now();
    }
}

// Now serve them. They come out in arrival order.
let mut seen = Vec::new();
for _ in 0..3 {
    e.accept(|x| {
        seen.push(x);
        x * 10
    });
}
assert_eq!(seen, [1, 2, 3]);
for (i, c) in callers.into_iter().enumerate() {
    assert_eq!(c.join().unwrap(), Ok((i as u32 + 1) * 10));
}
```

## Selecting among entries

`Select` is the selective accept. Build it with `Select::new()` (no state)
or `Select::with(&mut state)` (a value your guards read and your bodies
change), add alternatives, then call `run()`. It waits for a call on any
open alternative, serves it, and returns which branch ran.

| Ada | adars |
|-----|-------|
| `select` | `Select::new()` or `Select::with(&mut state)` |
| `accept E (X) do ... end;` | `.accept(&e, \|state, x\| ...)` |
| `when Cond => accept E ...` | `.when(\|state\| cond, &e, \|state, x\| ...)` |
| `else ...` | `.or_else()` |
| `or delay D;` | `.or_delay(d)` |
| `or delay until T;` | `.or_until(t)` |
| `end select;` | `.run()` |

Every body takes the state as its first argument and the caller's input as
its second. With `Select::new()` the state is `()`, so you write
`|_, x| ...`. The body's return value is the reply.

`run()` returns a `Selected`:

| Value | Meaning |
|-------|---------|
| `Selected::Accepted(i)` | alternative number `i`, counting from 0 in the order you added them, served a call |
| `Selected::Else` | no call was waiting, and the `or_else` branch was chosen |
| `Selected::TimedOut` | no call arrived before the delay expired |

Closed alternatives count in the numbering, so `Accepted(1)` always means
the second alternative you wrote, whichever guards were open.

A server with state, several entries and a way to stop:

```rust
use std::collections::HashMap;
use std::thread;
use adars::{CallError, Hub, Select};

struct Store {
    map: HashMap<String, u32>,
    running: bool,
}

let hub = Hub::new();
let put = hub.entry::<(String, u32), Option<u32>>(); // replies with the old value
let get = hub.entry::<String, Option<u32>>();
let stop = hub.entry::<(), usize>();                 // replies with the final size
let (put_c, get_c, stop_c) = (put.clone(), get.clone(), stop.clone());

let server = thread::spawn(move || {
    let _task = hub;
    let mut store = Store { map: HashMap::new(), running: true };
    while store.running {
        Select::with(&mut store)
            .accept(&put, |s, (key, value)| s.map.insert(key, value))
            .accept(&get, |s, key| s.map.get(&key).copied())
            .accept(&stop, |s, ()| {
                s.running = false;
                s.map.len()
            })
            .run();
    }
    store.map.len()
});

assert_eq!(put_c.call(("a".into(), 1)), Ok(None));
assert_eq!(put_c.call(("a".into(), 2)), Ok(Some(1)));
assert_eq!(get_c.call("a".into()), Ok(Some(2)));
assert_eq!(get_c.call("b".into()), Ok(None));
assert_eq!(stop_c.call(()), Ok(1));
assert_eq!(server.join().unwrap(), 1);

// The server returned, so the Hub was dropped with it.
assert_eq!(get_c.call("a".into()), Err(CallError::Terminated("a".into())));
```

Notice what the structure gives you:

- The map is owned by one thread and is a plain `HashMap`. No lock, no
  `Arc`, no `Mutex`.
- Each request kind is a typed entry. `get` takes a `String` and replies
  with an `Option<u32>`, with no enum to unpack.
- The shutdown is a normal entry. The `stop` body clears a flag, the loop
  ends, the thread returns, and dropping the `Hub` makes later calls fail
  with `Terminated`.

### Guards

A guard is a condition on the server's state that must hold for an
alternative to be eligible. This is the feature channels do not give you:
calls to a closed alternative are not taken, and their callers keep waiting
(or time out) without the server buffering anything.

```rust
use std::collections::VecDeque;
use std::thread;
use adars::{Hub, Select};

const CAP: usize = 2;

let hub = Hub::new();
let put = hub.entry::<u32, ()>();
let get = hub.entry::<(), u32>();
let (put_c, get_c) = (put.clone(), get.clone());

let server = thread::spawn(move || {
    let _task = hub;
    let mut buf = VecDeque::new();
    for _ in 0..6 {
        Select::with(&mut buf)
            .when(|b| b.len() < CAP, &put, |b, x| b.push_back(x)) // when not full
            .when(|b| !b.is_empty(), &get, |b, ()| b.pop_front().unwrap())
            .run();
    }
});

let producer = thread::spawn(move || (1..=3).for_each(|i| put_c.call(i).unwrap()));
let got: Vec<u32> = (0..3).map(|_| get_c.call(()).unwrap()).collect();
producer.join().unwrap();
server.join().unwrap();
assert_eq!(got, [1, 2, 3]);
```

The rules for guards, which match Ada:

- **A guard is evaluated once, when `run()` starts.** It is not re-checked
  while `run()` waits. This is safe because the server is the only thread
  that touches its state, and the state changes only inside accept bodies,
  which end the `run()`. The next `run()` evaluates the guards again with
  the new state. Do not make a guard depend on something other threads change
  (a clock, an atomic): it will be read once and then go stale.
- **A closed guard removes the alternative for this `run()`.** Calls to its
  entry stay queued. A conditional call to it gets `NotReady`.
- **If every guard is closed and there is no `or_else` or delay, `run()`
  panics** (Ada's `Program_Error`). Otherwise it would wait forever for
  alternatives that cannot be taken.
- **If some guards are closed and others open, `run()` waits for the open
  ones only.** A closed alternative never wakes the server.
- **A guard sees `&S` and nothing else.** It is `Fn(&S) -> bool`.

You can see "evaluated once" directly:

```rust
use std::cell::Cell;
use std::time::Duration;
use adars::{Hub, Select, Selected};

let hub = Hub::new();
let e = hub.entry::<u32, ()>();
let evaluations = Cell::new(0);
let mut total = 0u32;

let r = Select::with(&mut total)
    .when(
        |_| {
            evaluations.set(evaluations.get() + 1);
            true
        },
        &e,
        |t, x| *t += x,
    )
    .or_delay(Duration::from_millis(5))
    .run();

assert_eq!(r, Selected::TimedOut);
assert_eq!(evaluations.get(), 1); // not once per wakeup, not once per poll
```

When every alternative is closed, the panic message names the problem:

```rust,should_panic
use adars::{Hub, Select};

let hub = Hub::new();
let e = hub.entry::<u32, ()>();
let mut buf: Vec<u32> = Vec::new();

// The guard is false and there is no else or delay.
Select::with(&mut buf).when(|b| !b.is_empty(), &e, |b, x| b.push(x)).run();
```

```text
select: every alternative is closed and there is no else or delay (Program_Error)
```

### Which alternative wins

If calls are waiting on several open entries at once, `Select` serves the
first one in the order you added the alternatives. Within one entry, the
oldest caller goes first. So the order of your `.accept` calls is a
priority list:

```rust
use std::thread;
use adars::{Hub, Select, Selected};

let hub = Hub::new();
let a = hub.entry::<(), &'static str>();
let b = hub.entry::<(), &'static str>();

// b is called first, then a.
let cb = { let b = b.clone(); thread::spawn(move || b.call(())) };
while b.count() < 1 { thread::yield_now(); }
let ca = { let a = a.clone(); thread::spawn(move || a.call(())) };
while a.count() < 1 { thread::yield_now(); }

// Both are waiting. The alternative added first wins, not the older caller.
let first = Select::new().accept(&a, |_, ()| "a").accept(&b, |_, ()| "b").run();
assert_eq!(first, Selected::Accepted(0));
let second = Select::new().accept(&a, |_, ()| "a").accept(&b, |_, ()| "b").run();
assert_eq!(second, Selected::Accepted(1));

assert_eq!(ca.join().unwrap(), Ok("a"));
assert_eq!(cb.join().unwrap(), Ok("b"));
```

A side effect is that a constantly busy first entry can starve the later
ones. If that matters, rotate the order of the alternatives between runs, or
put the low-volume entries first.

All alternatives of one `Select` must belong to the same `Hub`. Mixing
entries from two hubs panics when you add the second one, with `a select
can only accept entries of one task (Hub)`.

### Else and delay branches

Without `else` or `delay`, `run()` waits for a call as long as it takes. Two
branches change that. Each `Select` has at most one fallback; the last one
you set wins.

- `or_else()` takes a call only if one is already queued, and otherwise
  returns `Selected::Else` at once. It never blocks, so the server is never
  marked as waiting. Callers that used `call` and are already queued are
  taken. Callers that use `try_call` are refused, because the server is not
  waiting.
- `or_delay(d)` and `or_until(t)` wait for a call until the delay or the
  instant, and then return `Selected::TimedOut`. While waiting, the server
  is marked as waiting, so `try_call` callers get through.

```rust
use std::time::Duration;
use adars::{Hub, Select, Selected};

let hub = Hub::new();
let e = hub.entry::<u32, u32>();

// Nothing queued: else wins immediately.
let r = Select::new().accept(&e, |_, x| x).or_else().run();
assert_eq!(r, Selected::Else);

// Nothing arrives within 5 ms.
let r = Select::new().accept(&e, |_, x| x).or_delay(Duration::from_millis(5)).run();
assert_eq!(r, Selected::TimedOut);
```

A delay branch is how a server does periodic housekeeping while it is idle:

```rust
use std::thread;
use std::time::Duration;
use adars::{Hub, Select, Selected};

struct Gauge {
    level: u32,
    idle_rounds: u32,
    open: bool,
}

let hub = Hub::new();
let add = hub.entry::<u32, u32>();
let close = hub.entry::<(), u32>();
let (add_c, close_c) = (add.clone(), close.clone());

let server = thread::spawn(move || {
    let _task = hub;
    let mut g = Gauge { level: 0, idle_rounds: 0, open: true };
    while g.open {
        let r = Select::with(&mut g)
            .accept(&add, |g, n| { g.level += n; g.level })
            .accept(&close, |g, ()| { g.open = false; g.level })
            .or_delay(Duration::from_millis(1))
            .run();
        if r == Selected::TimedOut {
            g.idle_rounds += 1; // housekeeping would go here
        }
    }
    g.idle_rounds
});

assert_eq!(add_c.call(2), Ok(2));
assert_eq!(add_c.call(3), Ok(5));
assert_eq!(close_c.call(()), Ok(5));
let idle = server.join().unwrap();
println!("the server was idle for {idle} rounds");
```

The idle count depends on scheduling, so the example does not assert on it.

An empty `Select` (no alternatives) with `or_delay` simply sleeps, and with
`or_else` returns `Else`. With neither, it panics.

## What happens when

### The caller blocks, the server's body runs

A call proceeds in these steps, all under the control of the hub:

1. The call is queued on its entry, and the server is woken.
2. The server takes the oldest queued call from an open entry and runs the
   accept body in the server thread. No hub lock is held while your body
   runs, and the caller is parked.
3. When the body returns, its value is handed to the caller, which wakes and
   returns `Ok(value)`.

### Withdrawal

A conditional or timed call stays queued only while it can still be
accepted in time:

- `try_call` checks at once. If the server is not blocked on this entry, it
  returns `NotReady` and nothing is queued.
- A timed call is queued. If the deadline passes before the server takes
  it, the call is removed from the queue and returns `TimedOut`. After the
  withdrawal, the server can never run that call.
- A call that the server has already taken is not withdrawn. It runs to the
  end.

A refused call returns promptly. It does not wait for another caller's
accept body to finish; the server wakes the withdrawing callers as soon as
it leaves its blocking wait.

### Termination

Dropping the `Hub` closes the task:

- Callers queued at that moment wake up and get `Terminated(input)`.
- Later calls get `Terminated(input)` at once, whatever the call form.
- A call that was already being served finishes normally.
- A `Select` (or `accept`) that is blocked on entries of a dropped `Hub`
  panics with `Tasking_Error`. This happens when the `Hub` was dropped
  somewhere other than the server thread, which breaks the convention above.

```rust
use std::thread;
use adars::{CallError, Hub};

let hub = Hub::new();
let e = hub.entry::<u32, ()>();

let waiter = {
    let e = e.clone();
    thread::spawn(move || e.call(7))
};
while e.count() < 1 {
    thread::yield_now();
}

drop(hub); // the pending caller is released, with its input
assert_eq!(waiter.join().unwrap(), Err(CallError::Terminated(7)));
```

The panic from a `Select` on a dead task:

```rust,should_panic
use adars::{Hub, Select};

let hub = Hub::new();
let e = hub.entry::<u32, ()>();
drop(hub);
Select::new().accept(&e, |_, _| ()).run();
```

```text
select on entries whose Hub was dropped: the task is terminated (Tasking_Error)
```

### A panic in an accept body

If an accept body panics, both sides see it:

- The caller being served panics too, with the message `the accept body of
  this entry call panicked`. This is Ada's rule that an exception in an
  `accept` is raised in the caller as well.
- The panic continues to unwind through `Select::run` in the server thread,
  which ends the server if you do not catch it. Dropping the server's `Hub`
  then terminates the task for everyone else.

```rust
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::thread;
use adars::Hub;

let hub = Hub::new();
let divide = hub.entry::<u32, u32>();

let server = {
    let divide = divide.clone();
    thread::spawn(move || {
        let _task = hub;
        divide.accept(|x| {
            assert!(x != 0, "division by zero");
            100 / x
        });
    })
};

let result = catch_unwind(AssertUnwindSafe(|| divide.call(0)));
assert!(result.is_err());      // the caller panicked as well
assert!(server.join().is_err()); // and so did the server
```

If you would rather keep the server alive and report the failure, make the
reply a `Result` and return the error from the body, so nothing panics:

```rust
use std::thread;
use adars::Hub;

let hub = Hub::new();
let divide = hub.entry::<u32, Result<u32, &'static str>>();
let caller = divide.clone();

let server = thread::spawn(move || {
    let _task = hub;
    for _ in 0..2 {
        divide.accept(|x| 100u32.checked_div(x).ok_or("division by zero"));
    }
});

assert_eq!(caller.call(0), Ok(Err("division by zero")));
assert_eq!(caller.call(4), Ok(Ok(25)));
server.join().unwrap();
```

### Ordering and fairness

What the code guarantees:

- Calls to one entry are queued first-in first-out, and the server takes
  the oldest one.
- Among several open entries with waiting callers, the alternative added
  first to the `Select` is served.
- A call is served by exactly one accept, or withdrawn, or terminated. It
  is never run twice and never lost.
- Accept bodies run one at a time in the server thread.

What it does not promise: the order in which threads that call at nearly the
same moment reach the queue (that is up to the scheduler), or any fairness
between entries beyond the textual priority above.

## Patterns

### Server with several entries and a stop entry

The key-value server in the section on selecting is the general shape: a
`Select` in a `while running` loop, one entry per operation, and one `stop`
entry whose body clears the flag. The thread returns the final state, which
the owner collects with `join`.

### Semaphore server

Guards turn a counter into a semaphore. Acquire is accepted only when a
permit is free, so callers wait in the entry queue, in arrival order.

```rust
use std::thread;
use adars::{Hub, Select};

struct Permits {
    free: u32,
    running: bool,
}

let hub = Hub::new();
let acquire = hub.entry::<(), ()>();
let release = hub.entry::<(), ()>();
let stop = hub.entry::<(), u32>();
let (acq, rel, stop_c) = (acquire.clone(), release.clone(), stop.clone());

let server = thread::spawn(move || {
    let _task = hub;
    let mut p = Permits { free: 2, running: true };
    while p.running {
        Select::with(&mut p)
            .when(|p| p.free > 0, &acquire, |p, ()| p.free -= 1)
            .accept(&release, |p, ()| p.free += 1)
            .accept(&stop, |p, ()| {
                p.running = false;
                p.free
            })
            .run();
    }
});

let workers: Vec<_> = (0..5)
    .map(|_| {
        let (acq, rel) = (acq.clone(), rel.clone());
        thread::spawn(move || {
            acq.call(()).unwrap();   // at most two workers are past this line
            // ... use the resource ...
            rel.call(()).unwrap();
        })
    })
    .collect();
for w in workers {
    w.join().unwrap();
}
assert_eq!(stop_c.call(()), Ok(2)); // every permit came back
server.join().unwrap();
```

`release` has no guard, so a worker can always give a permit back, even
while `acquire` is closed. That is what makes the semaphore deadlock-free
here. If you guarded `release` too, the server could end up with every
guard closed.

### A timeout-protected client

A client that must not hang calls with a timeout and gets its input back
when the server is not ready. It can then retry, give up, or try a
different server.

```rust
use std::sync::mpsc;
use std::thread;
use std::time::Duration;
use adars::{CallError, Hub};

let hub = Hub::new();
let job = hub.entry::<String, usize>();
let (go_tx, go_rx) = mpsc::channel::<()>();

let server = {
    let job = job.clone();
    thread::spawn(move || {
        let _task = hub;
        go_rx.recv().unwrap(); // not listening until told to
        job.accept(|text| text.len());
    })
};

// The server is not accepting yet, so every attempt times out.
let mut text = String::from("hello");
let mut attempts = 0;
let gave_up = loop {
    match job.call_timeout(text, Duration::from_millis(2)) {
        Ok(_) => unreachable!("the server is not listening"),
        Err(CallError::TimedOut(back)) if attempts < 2 => {
            attempts += 1;
            text = back; // the same String, ready for a retry
        }
        Err(e) => break e.into_input(),
    }
};
assert_eq!(gave_up, "hello");
assert_eq!(job.count(), 0); // none of the withdrawn calls will run later

// Now let the server listen, and call normally.
go_tx.send(()).unwrap();
assert_eq!(job.call(gave_up), Ok(5));
server.join().unwrap();
```

The withdrawn calls are gone. With a channel the same retries would leave
three copies of the request in the queue.

### Request and reply with errors

When a request can fail, make the reply type say so. The caller then has
two distinct failures and they are handled in different places: `CallError`
means the call did not happen, and the reply's own error means it happened
and was refused.

```rust
use std::thread;
use adars::{CallError, Hub, Select};

#[derive(Debug, PartialEq)]
enum Refused { Insufficient { balance: u32 } }

let hub = Hub::new();
let withdraw = hub.entry::<u32, Result<u32, Refused>>();
let quit = hub.entry::<(), ()>();
let (w, q) = (withdraw.clone(), quit.clone());

let server = thread::spawn(move || {
    let _task = hub;
    let mut balance = 100u32;
    let mut open = true;
    while open {
        Select::new()
            .accept(&withdraw, |_, amount| match balance.checked_sub(amount) {
                Some(rest) => { balance = rest; Ok(rest) }
                None => Err(Refused::Insufficient { balance }),
            })
            .accept(&quit, |_, ()| open = false)
            .run();
    }
});

assert_eq!(w.call(30), Ok(Ok(70)));
assert_eq!(w.call(80), Ok(Err(Refused::Insufficient { balance: 70 })));
q.call(()).unwrap();
server.join().unwrap();
assert_eq!(w.call(1), Err(CallError::Terminated(1)));
```

The server state here (`balance`, `open`) is captured by the accept bodies
as ordinary local variables, with `Select::new()`. `Select::with` is for when
guards need to read the state, since guards and bodies cannot both borrow
the same local.

## Pitfalls and limits

- **The `Hub` must live in the server thread.** If it lives elsewhere,
  untimed calls wait forever on a server that has stopped accepting. Move it
  into the thread, or bind it with `let _task = hub;`.
- **A closed guard with no `else` or delay waits for the others.** If you
  rely on a guard to stop a loop, make sure another open alternative can
  still arrive, such as a `stop` entry. When all are closed, `run()` panics.
- **Guards go stale.** They are read once per `run()`. Keep every input to
  a guard in the state you pass to `Select::with`, and change it only in
  accept bodies.
- **Do not call your own entries from an accept body.** A server calling an
  entry of its own task waits for itself and never returns. Likewise, a
  body that waits for a caller which in turn waits for this server is a
  deadlock.
- **Keep bodies short.** Every other caller is waiting, and timed callers
  time out during a long body, because the server cannot accept while it is
  busy.
- **`or_else` makes the server invisible to `try_call`.** Use `or_delay`
  with a short delay if you want conditional callers to succeed.
- **`try_call` is racy by nature.** It says "the server is waiting right
  now". For a call that should succeed soon, use `call_timeout`.
- **A plain `call` cannot be cancelled** from outside. It returns only when
  the call is served or the `Hub` is dropped.
- **No requeue, no abort.** Ada's `requeue` (hand a call to another entry)
  and `abort` have no counterpart.
- **A `Select` cannot wait on anything but entries of one `Hub`.** You
  cannot mix it with a channel receiver or a socket. A server that also
  needs those can poll them between runs with `or_delay`, or you can make
  the other event source call an entry.
- **`count` is a snapshot.**
- **Types must be `Send`.** The input, the reply, and (for a `Select`
  moved across threads) the state.
- **It needs `std`.** The tasking types are behind the default `std`
  feature.

## Compared with other approaches

- **`std::sync::mpsc` and a reply channel.** Simple and flexible for
  streams of messages, as the opening example shows. You write the request
  enum, the reply channels and any parking of requests the server is not
  ready for. A rendezvous entry removes that code, in exchange for a
  fixed call-and-reply shape. It is not a stream: a caller cannot send and
  continue.
- **`crossbeam-channel`.** Its `select!` waits on several channels and takes
  whichever is ready, and its zero-capacity channels make a send complete
  only when a receiver takes the message. Guards are done by building the
  set of receivers you want each time. It does not provide the reply
  or the caller's withdrawal semantics. Use it when you need to mix
  channels with timeouts and many senders, or when you need to wait on
  channels and not entries.
- **Async runtimes.** `tokio::select!` waits on several futures and takes
  the first to complete, with an `if` precondition on branches, and by
  default picks a random ready branch unless you write `biased;`. A request
  and reply is usually an `mpsc` message carrying a `oneshot::Sender`.
  `Select` here blocks an OS thread and picks the first alternative in the
  order you wrote it. If your program is async, stay with the async tools.
- **Actor crates.** Actors (actix and others) give each actor a mailbox and
  typed messages, and often a reply type per message. They process messages
  in mailbox order, so "serve `Get` only when the buffer is not empty" means
  stashing messages yourself or answering with an error. Guards and
  withdrawal are what rendezvous adds. Actor crates add supervision,
  addressing across processes and async handlers, which `adars` does not.
- **`Mutex` + `Condvar` or [`Protected`](protected.md).** If the state is
  just shared data and the callers can do the work, a protected object is
  lighter: no thread, no reply. A server pays off when the work should happen
  on one thread (it owns a resource that is not `Sync`, for instance, or
  must serialise a sequence of steps) or when different callers need
  different entries.

## Cheat sheet

| You want to | Use |
|-------------|-----|
| Create a task | `let hub = Hub::new();` and move it into the server thread |
| Declare an entry | `hub.entry::<In, Out>()` |
| Give callers a handle | `entry.clone()` |
| Call and wait | `entry.call(x)` |
| Give up after a duration | `entry.call_timeout(x, d)` |
| Give up at an instant | `entry.call_until(x, t)` |
| Call only if the server is waiting now | `entry.try_call(x)` |
| Get the input back from a failed call | `err.into_input()` |
| How many callers are queued | `entry.count()` |
| Serve one call on one entry | `entry.accept(\|x\| ...)` |
| Serve any of several entries | `Select::new().accept(&e1, ..).accept(&e2, ..).run()` |
| Serve with state and guards | `Select::with(&mut s).when(\|s\| cond, &e, \|s, x\| ..).run()` |
| Do not wait | `.or_else()` gives `Selected::Else` |
| Wait at most so long | `.or_delay(d)` or `.or_until(t)` gives `Selected::TimedOut` |
| Which branch ran | `Selected::Accepted(i)`, `Else`, `TimedOut` |
| Shut down | a `stop` entry that ends the server loop, then drop the `Hub` |
| A failed call because the task ended | `CallError::Terminated(input)` |
| All guards closed, no fallback | panics (`Program_Error`) |
| Hub dropped under a waiting select | panics (`Tasking_Error`) |

See also [Periodic tasks](periodic.md) for loops that run at a fixed rate.
