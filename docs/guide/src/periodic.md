# Periodic tasks

A control loop, a sampler, a heartbeat and a refresh all want the same
thing: run some work every so often, at a steady rate. This chapter covers
`delay_until`, which sleeps to an absolute time, and `Periodic`, a release
schedule that does not drift.

## The problem in plain Rust

The loop everyone writes first:

```rust
use std::thread;
use std::time::{Duration, Instant};

let period = Duration::from_millis(5);
let work = Duration::from_millis(2);
let start = Instant::now();

for _ in 0..4 {
    thread::sleep(work); // stands in for the real work
    thread::sleep(period);
}

// Each round took work + period, not period.
assert!(start.elapsed() >= 4 * (work + period));
```

`sleep(period)` sleeps for the period *after* the work, so one round is
`work + period`. Four rounds at a "5 ms" rate take at least 28 ms. Worse,
`sleep` returns at least as late as asked and often later, by an amount that
varies with the system. Those errors add up. After a minute, a "100 Hz" loop
may have run 5,500 times instead of 6,000, and the timestamps of its samples
have wandered away from the grid you meant.

The usual repair is to measure the work and sleep for the difference. That
fixes the work term but not the oversleep, and it needs care when the work
takes longer than the period (a negative duration panics in
`Duration` subtraction).

## The Ada idea

Ada has `delay until T;`, which sleeps until an absolute time. A periodic
task keeps the time of its next release in a variable and moves it forward
by exactly the period each round, never by "now plus period":

```ada
Next := Clock;
loop
   Work;
   Next := Next + Period;
   delay until Next;
end loop;
```

Each release is `start + k × period`, whatever the work took and however
late the last wakeup was. A late round does not push the later ones. If the
work overran, `delay until` a time in the past returns at once, so the loop
catches up.

`adars` packages this loop as `Periodic`.

## `delay_until`

```rust
use std::time::{Duration, Instant};
use adars::delay_until;

let deadline = Instant::now() + Duration::from_millis(3);
delay_until(deadline);
assert!(Instant::now() >= deadline);

// A deadline in the past returns at once.
let past = Instant::now();
delay_until(past);
```

`delay_until(deadline)` sleeps until `deadline` and returns at once if it has
passed. It uses the monotonic `Instant`, so wall-clock changes do not move
it. It is the building block of everything below, and it is also useful
alone: to sleep until a moment computed elsewhere, such as a deadline shared
by several steps.

## `Periodic`

A `Periodic` holds the next release time, the period, the index of the next
release and a count of overruns.

```rust
use std::time::{Duration, Instant};
use adars::Periodic;

let first = Instant::now();
let mut every = Periodic::starting_at(first, Duration::from_millis(5));

for _ in 0..4 {
    let tick = every.wait();
    // Releases fall on an exact grid, however the work or the sleeps went.
    assert_eq!(tick.release, first + every.period() * tick.index as u32);
}
assert!(first.elapsed() >= Duration::from_millis(15));
```

### Creating one

| Constructor | First release | Panics |
|-------------|---------------|--------|
| `Periodic::new(period)` | `period` from now | zero period, or a release time that overflows |
| `Periodic::starting_at(first, period)` | at the instant `first` | zero period |

With `new`, the first `wait()` blocks for one period. With
`starting_at(Instant::now(), period)` the first `wait()` returns at once,
which is the usual shape for "do the work, then wait" loops. `starting_at`
is also how you start several loops on the same grid, or start in the future
at a chosen moment.

A zero period is rejected, because it would never wait:

```rust,should_panic
use std::time::Duration;
use adars::Periodic;

let _ = Periodic::new(Duration::ZERO);
```

```text
a periodic schedule needs a non-zero period
```

### Waiting: `wait` and `Tick`

`wait(&mut self)` sleeps until the next release (with `delay_until`) and
returns a `Tick`:

| Field | Meaning |
|-------|---------|
| `index: u64` | release number, counting from 0 |
| `release: Instant` | the scheduled release time, not the time `wait` returned |
| `late_by: Duration` | how late the wakeup was compared with `release`, zero if the loop kept up |

`Tick` is `#[non_exhaustive]`: you read its fields but do not build one.

`wait` then moves the next release forward by exactly one period from the
*previous release*. That is the whole algorithm, and it is why the schedule
cannot drift.

The loop shape is:

```rust
use std::time::{Duration, Instant};
use adars::Periodic;

let mut every = Periodic::starting_at(Instant::now(), Duration::from_millis(4));
let mut samples = Vec::new();
while samples.len() < 5 {
    let tick = every.wait();           // returns at start + k * 4 ms
    samples.push(tick.index * 10);     // the work
}
assert_eq!(samples, [0, 10, 20, 30, 40]);
```

Use `tick.release`, not `Instant::now()`, to timestamp a sample. The release
time is exact; the clock read after the wakeup carries the wakeup's jitter.

### Reading the schedule

| Method | Returns |
|--------|---------|
| `next_release()` | the instant the next `wait` will release at |
| `period()` | the period |
| `overruns()` | how many releases started a full period or more late |

`next_release()` lets you wait for something else only until the next
release, as in the patterns below.

## Overruns

An overrun is a round whose work took so long that the next release was
already in the past. Two things can then happen, and `Periodic` lets you
pick.

**Catch up (the default).** `wait` returns immediately for each missed
release until the loop is back on the grid. No release is skipped, and
every `Tick` reports its lateness in `late_by`. When a release starts a
full period or more late, `overruns()` goes up by one. This is right when
every release matters, such as counting events or integrating over time.

**Skip.** `skip_missed()` drops every missed release except the latest and
returns how many it dropped. The schedule stays on the original grid, and
the indices jump so that `tick.index` still equals the number of periods
since the start. The next `wait` returns at once, for the one release that
is most recent. This is right when only fresh data matters, such as a
display or a controller reading the newest sensor value.

```rust
use std::thread;
use std::time::{Duration, Instant};
use adars::Periodic;

let start = Instant::now();
let period = Duration::from_millis(5);
let mut every = Periodic::starting_at(start, period);

let first = every.wait();
assert_eq!(first.index, 0);

// The work stalls for six periods.
thread::sleep(period * 6);

// Release 1 is long past. Drop the stale ones instead of replaying them.
let skipped = every.skip_missed();
assert!(skipped >= 5);

let tick = every.wait(); // returns at once: the latest missed release
assert_eq!(tick.index, 1 + skipped);
// Still on the original grid.
assert_eq!(tick.release, start + period * (tick.index as u32));
```

`skip_missed` takes constant time however far behind the schedule is, so a
long suspension does not make it spin. It returns 0 and changes nothing when
no whole period was missed.

What `overruns()` counts is releases that started *a full period or more*
late, not every late release. A wakeup 1 ms late on a 10 ms period is not
an overrun.

```rust
use std::thread;
use std::time::{Duration, Instant};
use adars::Periodic;

let period = Duration::from_millis(5);
let mut every = Periodic::starting_at(Instant::now(), period);

every.wait();
thread::sleep(period * 4); // the work takes four periods
let tick = every.wait();   // release 1 was due 3+ periods ago
assert!(tick.late_by >= period * 3);
assert!(every.overruns() >= 1);
```

The examples sleep to *cause* an overrun, and assert only lower bounds that
sleeping guarantees. Real timings are never asserted exactly.

## Patterns

### A control loop with overrun detection

Run a step at a fixed rate and treat a missed deadline as an event to
report. The stalled round below is deliberate.

```rust
use std::thread;
use std::time::{Duration, Instant};
use adars::Periodic;

const STALL_AT: u64 = 2;
let period = Duration::from_millis(4);
let mut every = Periodic::starting_at(Instant::now(), period);
let mut late = Vec::new();

for _ in 0..6 {
    let tick = every.wait();
    if tick.late_by >= period {
        late.push((tick.index, tick.late_by));
        every.skip_missed(); // policy: don't replay stale cycles
    }
    // The control step. One round runs far too long.
    if tick.index == STALL_AT {
        thread::sleep(period * 4);
    }
}

// The round after the stall started at least 3 periods late.
assert!(late.iter().any(|&(index, by)| index > STALL_AT && by >= period * 3));
assert!(every.overruns() >= 1);
```

After the stall, `skip_missed()` runs at the start of the next round, so the
loop does not run several steps back to back to catch up. It is the
controller's choice: skipping suits a controller that reads the latest
sensor, replaying suits an accumulator.

In production, log or count `late_by` (as above) rather than only using
`overruns()`, so you see slow drift before it becomes a full period.

### A loop you can stop at once

A plain `wait` cannot be interrupted, so a loop with a one-second period
takes up to a second to stop. Combine `next_release()` with a timed
protected entry: the entry waits for a stop flag but gives up at the next
release time.

```rust
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use adars::{Periodic, Protected};

let stop = Arc::new(Protected::new(false));

let worker = {
    let stop = stop.clone();
    thread::spawn(move || {
        let mut every = Periodic::starting_at(Instant::now(), Duration::from_millis(2));
        let mut rounds = 0u32;
        loop {
            // Sleep until the next release, or return early if told to stop.
            if stop.entry_until(every.next_release(), |s| *s, |_| ()).is_some() {
                return rounds;
            }
            every.wait(); // the release is due: this returns at once
            rounds += 1;  // the work
        }
    })
};

thread::sleep(Duration::from_millis(10));
stop.procedure(|s| *s = true);
let rounds = worker.join().unwrap();
println!("ran {rounds} rounds");
```

The thread ends soon after `stop` is set, wherever it is in the period. The
number of rounds depends on the scheduler, so the example does not assert on
it. See [Protected objects](protected.md) for the timed entries.

### A server that does periodic work between calls

A task that serves requests and also runs a job on a schedule waits for a
call *until the next release*. The delay branch of a `Select` is exactly
that.

```rust
use std::thread;
use std::time::{Duration, Instant};
use adars::{Hub, Periodic, Select, Selected};

struct Sensor {
    reads: u32,
    running: bool,
}

let hub = Hub::new();
let status = hub.entry::<(), u32>();
let stop = hub.entry::<(), ()>();
let (status_c, stop_c) = (status.clone(), stop.clone());

let server = thread::spawn(move || {
    let _task = hub;
    let mut s = Sensor { reads: 0, running: true };
    let mut every = Periodic::starting_at(Instant::now(), Duration::from_millis(3));
    while s.running {
        let r = Select::with(&mut s)
            .accept(&status, |s, ()| s.reads)
            .accept(&stop, |s, ()| s.running = false)
            .or_until(every.next_release())
            .run();
        if r == Selected::TimedOut {
            every.wait();  // the release is due: returns at once
            s.reads += 1;  // the periodic job
        }
    }
    s.reads
});

thread::sleep(Duration::from_millis(10));
let seen = status_c.call(()).unwrap();
stop_c.call(()).unwrap();
let total = server.join().unwrap();
assert!(total >= seen); // the count only grows
```

A long accept body delays the release. The next `wait` then catches up as
usual, so the job runs late once and returns to the grid.

## Pitfalls and limits

- **The wait is `thread::sleep`.** `Periodic` blocks a thread and does not
  promise real-time behaviour. Wakeups are as accurate as your operating
  system's timers and scheduler, typically within a millisecond or so on a
  normal desktop and worse under load. For hard deadlines you need a
  real-time OS and a real-time design.
- **`late_by` is measured after the wakeup returns,** so it includes the
  scheduling delay. Zero means the loop kept up, not that the wakeup was
  perfect.
- **A long stall replays releases unless you skip.** After a one-minute
  suspension at 100 Hz, plain `wait` returns immediately 6,000 times.
  Call `skip_missed()` when stale releases are useless.
- **The first release of `new` is one period away.** Use `starting_at` with
  `Instant::now()` to run the first round now.
- **`Periodic` is a plain value.** It is `Clone` and `Debug`, but its state
  belongs to one loop. A clone continues independently from the same point.
- **Overflow panics.** A period so long that the next release is not
  representable as an `Instant` panics in `new` and `wait`.
- **`index` is a `u64`.** `skip_missed` saturates it rather than wrapping.
- **Not for sub-millisecond precision** or for tasks that must not be late.
  Measure `late_by` on your target machine to see what you get.

## Compared with other approaches

- **`loop { work(); sleep(period) }`.** Drifts by the work time and the
  oversleep, as shown at the start. Subtracting the work time helps but still
  accumulates oversleep error and breaks when work exceeds the period.
- **Computing the next deadline by hand.** The same as `Periodic`, with
  `Instant` arithmetic and `sleep(deadline - now)` that must not subtract
  below zero. `Periodic` is that loop, with the overrun accounting added.
- **Channels with a timer.** `crossbeam-channel` has `tick(duration)`, a
  receiver that delivers a message at a fixed rate, which you can put into a
  `select!` beside other channels. `Periodic` fits a plain loop, or a
  `Select` through `or_until`. Check the crate's documentation for how it
  treats missed ticks before relying on it.
- **Async `tokio::time::interval`.** An interval has the same
  drift-free design, with `MissedTickBehavior` to choose what happens after
  a stall: `Burst` (catch up, the default), `Delay` (restart the grid from
  now) and `Skip` (continue on the original grid, dropping the missed
  ticks). `Periodic`'s default is like `Burst`, `skip_missed()` is like
  `Skip`, and creating a new `Periodic` is like `Delay`. One difference to
  remember: the first tick of a tokio interval completes immediately, where
  `Periodic::new` waits one period. Tokio's intervals do not block a thread;
  `Periodic` does. Use tokio's in async code.
- **OS timers (timerfd, `setitimer`, RTOS periodic threads).** They can be
  more precise and need no thread to sleep. They are platform specific, and
  `Periodic` is portable and small.

## Cheat sheet

| You want to | Use |
|-------------|-----|
| Sleep until an instant | `delay_until(t)` |
| A schedule whose first release is one period away | `Periodic::new(period)` |
| A schedule starting at a chosen instant (or now) | `Periodic::starting_at(first, period)` |
| Wait for the next release | `every.wait()` returns a `Tick` |
| The scheduled time of the release | `tick.release` |
| Which release it was | `tick.index` |
| How late the wakeup was | `tick.late_by` |
| Skip stale releases after a stall | `every.skip_missed()` returns how many |
| Count badly late releases | `every.overruns()` |
| When the next release is | `every.next_release()` |
| Wait for something, but not past the next release | `entry_until(every.next_release(), ..)` or `Select::..or_until(every.next_release())` |
