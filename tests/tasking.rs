use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use adars::{CallError, Hub, Periodic, Select, Selected};

/// Ada's classic bounded buffer task: guards keep `put` closed when full
/// and `get` closed when empty.
#[test]
fn bounded_buffer_task_with_guards() {
    const CAP: usize = 2;
    const N: i32 = 500;
    let hub = Hub::new();
    let put = hub.entry::<i32, ()>();
    let get = hub.entry::<(), i32>();
    let stop = hub.entry::<(), ()>();

    let (p, g, s) = (put.clone(), get.clone(), stop.clone());
    let server = thread::spawn(move || {
        let _hub = hub; // the task owns its Hub: dropping it terminates the task
        let mut buf = std::collections::VecDeque::new();
        let mut running = true;
        let mut max_seen = 0;
        while running {
            Select::with(&mut (&mut buf, &mut running))
                .when(|(b, _)| b.len() < CAP, &put, |(b, _), x| b.push_back(x))
                .when(
                    |(b, _)| !b.is_empty(),
                    &get,
                    |(b, _), ()| b.pop_front().unwrap(),
                )
                .accept(&stop, |(_, r), ()| **r = false)
                .run();
            max_seen = max_seen.max(buf.len());
        }
        max_seen
    });

    let producers: Vec<_> = (0..2)
        .map(|_| {
            let p = p.clone();
            thread::spawn(move || (1..=N).for_each(|i| p.call(i).unwrap()))
        })
        .collect();
    let total: i32 = (0..2 * N).map(|_| g.call(()).unwrap()).sum();
    producers.into_iter().for_each(|t| t.join().unwrap());
    s.call(()).unwrap();
    let max_seen = server.join().unwrap();

    assert_eq!(total, 2 * N * (N + 1) / 2);
    assert!(max_seen <= CAP, "guard let the buffer grow to {max_seen}");
    // The server's Hub is gone: Tasking_Error.
    assert_eq!(p.call(7), Err(CallError::Terminated(7)));
}

#[test]
fn accept_returns_the_reply_to_the_caller() {
    let hub = Hub::new();
    let square = hub.entry::<u64, u64>();
    let caller = {
        let square = square.clone();
        thread::spawn(move || (1..=5).map(|x| square.call(x).unwrap()).collect::<Vec<_>>())
    };
    for _ in 0..5 {
        square.accept(|x| x * x);
    }
    assert_eq!(caller.join().unwrap(), [1, 4, 9, 16, 25]);
}

#[test]
fn timed_and_conditional_calls() {
    let hub = Hub::new();
    let e = hub.entry::<&'static str, usize>();

    // Nobody accepts: the timed call gives up and returns the input.
    let start = Instant::now();
    assert_eq!(
        e.call_timeout("late", Duration::from_millis(30)),
        Err(CallError::TimedOut("late"))
    );
    assert!(start.elapsed() >= Duration::from_millis(30));
    assert_eq!(e.count(), 0, "a timed-out call leaves the queue");

    // The server is not waiting: the conditional call is refused at once.
    assert_eq!(e.try_call("now"), Err(CallError::NotReady("now")));

    // Once the server waits on the entry, a conditional call goes through.
    let caller = {
        let e = e.clone();
        thread::spawn(move || {
            loop {
                match e.try_call("hello") {
                    Ok(n) => return n,
                    Err(CallError::NotReady(_)) => thread::sleep(Duration::from_millis(1)),
                    Err(other) => panic!("{other}"),
                }
            }
        })
    };
    let r = Select::new()
        .accept(&e, |_, s: &str| s.len())
        .or_delay(Duration::from_secs(5))
        .run();
    assert_eq!(r, Selected::Accepted(0));
    assert_eq!(caller.join().unwrap(), 5);
}

#[test]
fn else_delay_and_count() {
    let hub = Hub::new();
    let e = hub.entry::<u8, u8>();
    assert_eq!(
        Select::new().accept(&e, |_, x| x).or_else().run(),
        Selected::Else
    );
    let start = Instant::now();
    assert_eq!(
        Select::new()
            .accept(&e, |_, x| x)
            .or_delay(Duration::from_millis(20))
            .run(),
        Selected::TimedOut
    );
    assert!(start.elapsed() >= Duration::from_millis(20));

    let callers: Vec<_> = (0..3)
        .map(|i| {
            let e = e.clone();
            thread::spawn(move || e.call(i).unwrap())
        })
        .collect();
    while e.count() < 3 {
        thread::sleep(Duration::from_millis(1));
    }
    // A waiting caller is served even with `else`.
    for _ in 0..3 {
        assert_eq!(
            Select::new().accept(&e, |_, x| x + 100).or_else().run(),
            Selected::Accepted(0)
        );
    }
    let mut got: Vec<u8> = callers.into_iter().map(|t| t.join().unwrap()).collect();
    got.sort();
    assert_eq!(got, [100, 101, 102]);
}

#[test]
fn terminating_the_task_releases_queued_callers() {
    let hub = Hub::new();
    let e = hub.entry::<u32, ()>();
    let queued = Arc::new(AtomicBool::new(false));
    let caller = {
        let (e, queued) = (e.clone(), queued.clone());
        thread::spawn(move || {
            queued.store(true, Ordering::SeqCst);
            e.call(42)
        })
    };
    while e.count() == 0 {
        thread::sleep(Duration::from_millis(1));
    }
    assert!(queued.load(Ordering::SeqCst));
    drop(hub);
    assert_eq!(caller.join().unwrap(), Err(CallError::Terminated(42)));
}

#[test]
fn a_panicking_accept_body_propagates_to_the_caller() {
    let hub = Hub::new();
    let e = hub.entry::<(), ()>();
    let caller = {
        let e = e.clone();
        thread::spawn(move || e.call(()))
    };
    let server = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        e.accept(|()| panic!("boom"))
    }));
    assert!(server.is_err());
    assert!(
        caller.join().is_err(),
        "the caller must see the failure too"
    );
    // The task is still usable afterwards.
    let ok = {
        let e = e.clone();
        thread::spawn(move || e.call(()))
    };
    e.accept(|()| ());
    assert!(ok.join().unwrap().is_ok());
}

#[test]
#[should_panic(expected = "Program_Error")]
fn all_guards_closed_without_else_is_program_error() {
    let hub = Hub::new();
    let e = hub.entry::<(), ()>();
    Select::new().when(|_| false, &e, |_, ()| ()).run();
}

#[test]
#[should_panic(expected = "one task")]
fn entries_of_two_tasks_cannot_share_a_select() {
    let (a, b) = (Hub::new(), Hub::new());
    let (ea, eb) = (a.entry::<(), ()>(), b.entry::<(), ()>());
    let _ = Select::new()
        .accept(&ea, |_, ()| ())
        .accept(&eb, |_, ()| ());
}

#[test]
fn periodic_releases_do_not_drift() {
    let period = Duration::from_millis(10);
    let first = Instant::now();
    let mut p = Periodic::starting_at(first, period);
    for i in 0..5u32 {
        let tick = p.wait();
        assert_eq!(tick.index, i as u64);
        assert_eq!(tick.release, first + period * i);
        if i == 1 {
            thread::sleep(Duration::from_millis(25)); // one slow iteration
        }
    }
    // The slow iteration delayed tick 2 but did not shift the schedule.
    assert_eq!(p.next_release(), first + period * 5);
    assert!(p.overruns() >= 1);
    let elapsed = first.elapsed();
    assert!(elapsed >= Duration::from_millis(40), "{elapsed:?}");

    thread::sleep(Duration::from_millis(35));
    assert!(p.skip_missed() >= 2);
    assert!(p.next_release() + period > Instant::now());
}
