//! Randomized stress of the rendezvous under contention. The property: an
//! accept body runs exactly once for every call that returned `Ok`, never for
//! one that returned an error, and every reply goes to its own caller.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use adars::{CallError, Hub, Select, Selected};

/// SplitMix64, seeded per thread, so a failure can be replayed.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Whether the guard stays open in an `or_else` round: alternate.
fn rng_bit(pick: u64) -> bool {
    use std::sync::atomic::AtomicBool;
    static FLIP: AtomicBool = AtomicBool::new(false);
    pick == 1 && FLIP.fetch_xor(true, Ordering::Relaxed)
}

fn seed() -> u64 {
    std::env::var("ADARS_PROP_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0x5EED)
}

#[test]
fn every_ok_ran_once_and_every_error_never_ran() {
    const CALLERS: u64 = 8;
    const CALLS: u64 = if cfg!(miri) { 20 } else { 400 };

    let hub = Hub::new();
    let double = hub.entry::<u64, u64>();
    let echo = hub.entry::<u64, u64>();
    let stop = hub.entry::<(), ()>();
    let ran = Arc::new(AtomicU64::new(0));

    let server = {
        let (double, echo, stop, ran) = (double.clone(), echo.clone(), stop.clone(), ran.clone());
        let base = seed();
        thread::spawn(move || {
            let _hub = hub;
            let mut rng = Rng(base ^ 0xABCD);
            let mut running = true;
            while running {
                // Vary the server's pace and use every kind of select. The
                // guard on `double` closes only when there is an `else`: a
                // select waiting with a closed guard waits for the other
                // entries alone, as in Ada, and could wait forever here.
                let pick = rng.next() % 4;
                let r = &ran;
                let s = Select::with(&mut running)
                    .when(
                        |_| pick != 1 || rng_bit(pick),
                        &double,
                        |_, x| {
                            r.fetch_add(1, Ordering::SeqCst);
                            x * 2
                        },
                    )
                    .accept(&echo, |_, x| {
                        r.fetch_add(1, Ordering::SeqCst);
                        x
                    })
                    .accept(&stop, |running, ()| *running = false);
                let s = match pick {
                    1 => s.or_else(),
                    2 => s.or_delay(Duration::from_micros(rng.next() % 200)),
                    _ => s,
                };
                if matches!(s.run(), Selected::Else | Selected::TimedOut) {
                    thread::yield_now();
                }
            }
        })
    };

    let callers: Vec<_> = (0..CALLERS)
        .map(|t| {
            let (double, echo) = (double.clone(), echo.clone());
            let base = seed();
            thread::spawn(move || {
                let mut rng = Rng(base.wrapping_add(t));
                let mut ok = 0u64;
                for i in 0..CALLS {
                    let x = t * 1_000_000 + i;
                    let (entry, want) = if rng.next() % 2 == 0 {
                        (&double, x * 2)
                    } else {
                        (&echo, x)
                    };
                    let r = match rng.next() % 4 {
                        0 => entry.call(x),
                        1 => entry.try_call(x),
                        2 => entry.call_timeout(x, Duration::from_micros(rng.next() % 300)),
                        _ => entry.call_timeout(x, Duration::ZERO),
                    };
                    match r {
                        Ok(v) => {
                            assert_eq!(v, want, "reply went to the wrong caller");
                            ok += 1;
                        }
                        Err(CallError::NotReady(back) | CallError::TimedOut(back)) => {
                            assert_eq!(back, x)
                        }
                        Err(e) => panic!("unexpected {e:?}"),
                    }
                }
                ok
            })
        })
        .collect();

    let ok: u64 = callers.into_iter().map(|c| c.join().unwrap()).sum();
    stop.call(()).unwrap();
    server.join().unwrap();
    assert_eq!(
        ran.load(Ordering::SeqCst),
        ok,
        "bodies run != successful calls (seed {})",
        seed()
    );
    assert_eq!(
        double.count() + echo.count(),
        0,
        "withdrawn calls left in a queue"
    );
}
