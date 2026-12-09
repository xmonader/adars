use std::collections::VecDeque;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use adars::{Protected, RangedI32, subtype};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Day {
    Mon,
    Sat,
    Sun,
}

subtype! {
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub subtype Weekend is Day where |d| matches!(d, Day::Sat | Day::Sun);

    #[derive(Debug, Clone, Copy)]
    subtype Even is RangedI32<-100, 100> where |v| v.get() % 2 == 0;

    #[derive(Debug)]
    subtype Sorted is Vec<i32> where |v| v.windows(2).all(|w| w[0] <= w[1]);
}

#[test]
fn predicates() {
    assert_eq!(*Weekend::new(Day::Sat).unwrap(), Day::Sat);
    let err = Weekend::new(Day::Mon).unwrap_err();
    assert_eq!(err.value, Day::Mon);
    assert_eq!(
        err.to_string(),
        "Mon fails the predicate of subtype Weekend"
    );
    assert!(Weekend::predicate(&Day::Sun));

    assert!(Even::new(RangedI32::lit::<4>()).is_ok());
    assert!(Even::try_from(RangedI32::lit::<5>()).is_err());

    let s = Sorted::new(vec![1, 2, 2, 9]).unwrap();
    assert_eq!(s.len(), 4);
    let v: Vec<i32> = s.into();
    assert_eq!(v, [1, 2, 2, 9]);
    assert!(Sorted::new(vec![3, 1]).is_err());
}

#[test]
fn bounded_buffer_across_threads() {
    const CAP: usize = 3;
    const N: u64 = 2_000;
    let buf = Arc::new(Protected::new(VecDeque::<u64>::new()));

    let producers: Vec<_> = (0..4)
        .map(|_| {
            let buf = buf.clone();
            thread::spawn(move || {
                for i in 1..=N {
                    buf.entry(|q| q.len() < CAP, |q| q.push_back(i));
                }
            })
        })
        .collect();

    let mut total = 0;
    for _ in 0..4 * N {
        total += buf.entry(
            |q| !q.is_empty(),
            |q| {
                assert!(q.len() <= CAP, "barrier let the buffer overflow");
                q.pop_front().unwrap()
            },
        );
    }
    for p in producers {
        p.join().unwrap();
    }
    assert_eq!(total, 4 * N * (N + 1) / 2);
    assert!(buf.function(|q| q.is_empty()));
}

#[test]
fn timed_and_conditional_entry_calls() {
    let counter = Arc::new(Protected::new(0u32));

    assert_eq!(counter.try_entry(|c| *c > 0, |c| *c), None);

    let start = Instant::now();
    assert_eq!(
        counter.entry_timeout(Duration::from_millis(30), |c| *c > 0, |c| *c),
        None
    );
    assert!(start.elapsed() >= Duration::from_millis(30));

    let setter = {
        let counter = counter.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(20));
            counter.procedure(|c| *c = 7);
        })
    };
    let got = counter.entry_until(
        Instant::now() + Duration::from_secs(5),
        |c| *c > 0,
        |c| {
            *c += 1;
            *c
        },
    );
    setter.join().unwrap();
    assert_eq!(got, Some(8));
    assert_eq!(counter.try_entry(|c| *c > 0, |c| *c), Some(8));
}

#[test]
fn panics_poison_rather_than_hide_corruption() {
    let p = Arc::new(Protected::new(1));
    let p2 = p.clone();
    let _ = thread::spawn(move || p2.procedure(|_| panic!("boom"))).join();
    let again = thread::spawn(move || p.function(|v| *v)).join();
    assert!(again.is_err());
}
