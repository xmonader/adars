# Case study: an elevator controller

The other chapters show one feature at a time. This one reads a whole
program, `examples/elevator.rs`, and asks of each feature it uses: what bug
does this prevent here? The program is a small elevator: passengers press
buttons on one thread, a car serves the calls on another, and the car
publishes a status register for the building's bus.

Run it with:

```sh
cargo run --example elevator
```

It prints:

```text
  moving Down 2 floor(s) to -2
at floor  -2  door open  status=0x0140  trips=1  energy=0.090 kWh
  moving Up 2 floor(s) to 0
at floor   0  door open  status=0x0242  trips=2  energy=0.180 kWh
  moving Up 3 floor(s) to 3
at floor   3  door open  status=0x0345  trips=3  energy=0.315 kWh
  moving Up 4 floor(s) to 7
at floor   7  door open  status=0x0449  trips=4  energy=0.495 kWh
  moving Up 3 floor(s) to 10
at floor  10  door open  status=0x054c  trips=5  energy=0.630 kWh
served every call; floors visited: 13
total energy: 0.630 kWh
corrupt register: "invalid bits 0xf for field `floor_code` of `StatusRegister`"
```

The calls were pressed in the order 7, -2, 3, 10, 0, 3, and the car served
them lowest floor first and served floor 3 once. Both facts come from the
data structure and are explained below. When the car thread wakes before the
panel thread has pressed every button, the order and the number of trips can
differ from run to run, because the two threads race. The checks do not
depend on it.

## The floors

```rust,ignore
type Floor = RangedI8<-2, 10>; // two basement levels, ground, ten floors
const FLOORS: usize = 13;
```

A floor is an `i8` between -2 and 10. Writing `i8` or `i32` for it would let
the program say "floor 11" or "floor -5", and the first place to notice would
be wherever the number was used last: an index out of bounds, a motor
command to a floor that does not exist.

With `RangedI8<-2, 10>` there are three ways to make a floor, and each is
checked at its own time.

- **A literal is checked while compiling.** The car starts at
  `Floor::lit::<0>()`. A typo is a build error:

  ```rust,compile_fail
  use adars::RangedI8;

  type Floor = RangedI8<-2, 10>;
  let _top_plus_one = Floor::lit::<11>();
  ```

  ```text
  error[E0080]: evaluation panicked: literal out of range
  ```

- **A number from outside is checked when it enters.** The button panel
  turns each raw number into a floor with `Floor::new(f)`, which returns an
  error for an out-of-range value:

  ```rust
  use adars::RangedI8;

  type Floor = RangedI8<-2, 10>;
  assert!(Floor::new(10).is_ok());
  assert!(Floor::new(11).is_err());
  assert!(Floor::new(-3).is_err());
  ```

  The example calls `.expect("button panel only has real floors")`, so a
  bad number would stop the panel thread at the door and nothing wrong
  would reach the car.

- **Everything past that point is a `Floor`.** `ride_to(&mut self, target:
  Floor)` cannot be given an invalid target, so it does not check one.

## The pending calls: an array indexed by floor

```rust,ignore
struct Calls {
    pending: DArray<Floor, bool, FLOORS>,
    shutting_down: bool,
}
```

The usual way to keep one flag per floor is `[bool; 13]` indexed by
`floor + 2`. That offset is the bug: forget the `+ 2` once and the button
for basement level -2 writes to the wrong slot, or panics on an index of
-2 as a `usize`.

`DArray<Floor, bool, 13>` is an array whose index type is `Floor`. You write
`c.pending[floor] = true` and the array finds slot `floor + 2` for you.
There is no way to index it with a plain integer, and the length is tied to
the type. The array is created with `DArray::filled(false)`.

The car finds the next call with `c.pending.iter().find(|(_, p)| **p)`.
`iter()` walks the floors in order from -2 up, which is why the car served -2
before 0, 3, 7 and 10. Pressing floor 3 twice sets the same flag twice, so
it is served once, as the output shows. The data structure removes the
duplicate and fixes the order without code to do either.

## The status register

The car publishes its state to the building as a 16-bit register. Hand-made
register code uses shifts and masks. This one declares the layout:

```rust,ignore
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, adars::Discrete, BitField)]
enum Direction {
    Idle,
    Up,
    Down,
}

/// The status register the car publishes for the building's bus.
#[layout(u16)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct StatusRegister {
    #[bits(0..=3)]
    floor_code: adars::RangedU8<0, 12>,
    #[bits(4..=5)]
    direction: Direction,
    #[bits(6)]
    door_open: bool,
    #[bits(8..=15)]
    trips: ModU8<256>,
}
```

Bits 0 to 3 hold the floor code, 4 and 5 the direction, bit 6 the door and
bits 8 to 15 the trip count. Bit 7 is unused. Each field is a type, not a
number, and that prevents the bugs of the hand-written version:

- **Overlapping or overflowing fields.** The ranges are declared, and the
  macro checks that each value fits its range and that ranges do not
  collide. Moving the door to bit 5 would be a build error, not a register
  that silently reads direction and door as one.
- **Wrong width on write.** `trips` is a `ModU8<256>`, a number that wraps
  at 256, and it exactly fills 8 bits. `floor_code` is a ranged `0..=12`
  that needs 4.
- **Decoding garbage.** `from_bits` returns a `Result`. The enum
  `Direction` has three values in two bits, so the pattern `0b11` is not a
  direction, and the decoder says so rather than picking one.

The last lines of `main` exercise the decoder with a corrupt value:

```rust,ignore
// An invalid register from the bus is rejected, not trusted.
let corrupt = 0b0000_0000_0011_1111; // floor code 15 and direction 3
println!(
    "corrupt register: {:?}",
    StatusRegister::from_bits(corrupt).unwrap_err().to_string()
);
```

```text
corrupt register: "invalid bits 0xf for field `floor_code` of `StatusRegister`"
```

Floor code 15 is not a floor (the range is 0 to 12), so decoding stops at
the first bad field, naming it. A hand-written decoder would have produced a
car at "floor 15" and moved on.

In the loop, the car checks the round trip on every stop:

```rust,ignore
let reg = car.status();
let raw = reg.to_bits();
assert_eq!(StatusRegister::from_bits(raw), Ok(reg));
```

Take the first line of the output, `status=0x0140`. The trip count is `0x01`
in bits 8 to 15, the door bit (bit 6) is `0x40`, and the direction and floor
code are 0: the car is idle by now, at floor -2, whose code is the index 0
within the range. The register stores the floor's *position in the range*
(`floor.index()`, 0 to 12), not the signed floor number, because `-2` does
not fit an unsigned field. That is a choice the type makes visible: to store a
floor number you would have to convert, and the conversion is written once in
`status()`.

## Exact energy, wrapping trips

```rust,ignore
type Kwh = Decimal<9, 3>;
const KWH_PER_FLOOR: Kwh = Kwh::lit("0.045");
```

Energy is a `Decimal<9, 3>`: nine digits with three after the point, held as
an integer count of thousandths. `0.045` is exact in it. In an `f64` it is
not, and the error shows after a few additions:

```rust
use adars::Decimal;

type Kwh = Decimal<9, 3>;

let mut exact = Kwh::ZERO;
let mut float = 0.0f64;
for _ in 0..20 {
    exact += Kwh::lit("0.045");
    float += 0.045;
}
assert_eq!(exact.to_string(), "0.900");
assert_ne!(float, 0.9); // 0.9000000000000002
```

The total in the elevator output, `0.630 kWh` for 14 floors, is the exact
product of 14 and 0.045, with no rounding noise, and the billing code that
reads it can compare totals with `==`. The literal `Kwh::lit("0.045")` is
checked while compiling too: a value with a fourth decimal digit does not
build (`decimal literal has more fractional digits than the type`), since
the type has no place to keep it.

The ride adds `KWH_PER_FLOOR * floors`, where `floors` is an `i64`, to the
total. Energy stays a `Kwh`, and a float cannot be added to it by accident.

The trip counter is a `ModU8<256>`:

```rust,ignore
self.trips += 1;
```

It counts rides and is displayed in an 8-bit field, so wrapping from 255
to 0 is the intended behaviour, not an overflow. With a plain `u8` the same
line panics in debug builds and silently wraps in release builds, so the
behaviour depends on the build profile. With `ModU8<256>` it wraps in every
build, and the type says so:

```rust
use adars::ModU8;

let mut trips = ModU8::<256>::lit::<255>();
trips += 1;
assert_eq!(trips.get(), 0);
```

## The car: contracts and an invariant

```rust,ignore
#[invariant(!(self.door_open && self.direction != Direction::Idle))]
impl Car {
    /// Ride to `target` with the door closed.
    #[pre(!self.door_open, "never move with the door open")]
    #[post(self.floor == target)]
    #[post(self.energy >= old(self.energy))]
    pub fn ride_to(&mut self, target: Floor) { /* ... */ }

    #[post(self.door_open)]
    pub fn open_door(&mut self) { /* ... */ }

    #[post(!self.door_open)]
    pub fn close_door(&mut self) { /* ... */ }
}
```

The worst bug an elevator can have is moving with the door open. Two
statements in the code make that bug loud instead of silent.

- The **type invariant** on the `impl` says a car never has its door open
  while its direction is not `Idle`. It is checked when each `pub` method
  that borrows `self` returns.
- The **precondition** on `ride_to` says the door must be closed on entry.
- The **postconditions** say that the car ended at the target and that the
  energy total never went down. `old(self.energy)` is the value from before
  the call.

Each promise is checked while the program runs. A violation panics at once,
with the function and the condition. Here is a reduced car with the same
promises, and both mistakes:

```rust
use std::panic::catch_unwind;
use adars::{invariant, pre};

struct Car {
    door_open: bool,
    moving: bool,
}

#[invariant(!(self.door_open && self.moving))]
impl Car {
    pub fn new() -> Self {
        Car { door_open: false, moving: false }
    }

    #[pre(!self.door_open, "never move with the door open")]
    pub fn ride(&mut self) {
        self.moving = true;
    }

    pub fn open_door(&mut self) {
        self.door_open = true;
    }
}

// Riding with the door open: the precondition fails at the call.
let result = catch_unwind(|| {
    let mut car = Car::new();
    car.open_door();
    car.ride();
});
assert!(result.is_err());

// Opening the door of a moving car: the invariant fails as open_door returns.
let result = catch_unwind(|| {
    let mut car = Car::new();
    car.ride();
    car.open_door();
});
assert!(result.is_err());
```

The two panic messages are:

```text
precondition failed in `ride`: !self.door_open (never move with the door open)
type invariant of `Car` violated on exit from `open_door`: !(self.door_open &&self.moving)
```

The first points at the caller's mistake. The second points at the method
that left the car in a bad state, not at the next place that trips over it.
Contracts are real checks when you run the program or its tests. If you
need them gone from release builds, the `assertion-policy-ignore` feature
compiles them out. See [Contracts](contracts.md), and [Kani](kani.md) for
proving them for every input.

In the elevator, `ride_to` leaves the direction at `Idle` before it returns,
so the invariant holds even when the method sets `Up` or `Down` on the way.
Private helpers and the middle of a method may break an invariant; only the
exit of a public method is checked.

## The shared queue: a protected object

```rust,ignore
let calls = Arc::new(Protected::new(Calls {
    pending: DArray::filled(false),
    shutting_down: false,
}));

// Passengers press buttons from another thread.
let panel = {
    let calls = calls.clone();
    thread::spawn(move || {
        for f in [7, -2, 3, 10, 0, 3] {
            let floor = Floor::new(f).expect("button panel only has real floors");
            calls.procedure(|c| c.pending[floor] = true);
        }
        calls.procedure(|c| c.shutting_down = true);
    })
};
```

```rust,ignore
loop {
    // Entry: block until a call is pending or we're shutting down.
    let next = calls.entry(
        |c| c.shutting_down || c.pending.iter().any(|(_, p)| *p),
        |c| {
            let (floor, _) = c.pending.iter().find(|(_, p)| **p)?;
            c.pending[floor] = false;
            Some(floor)
        },
    );
    let Some(target) = next else { break };
    // ... ride, open the door, publish the status, close the door ...
}
panel.join().unwrap();
```

The panel and the car share the `Calls` value. The panel writes with
`procedure`. The car reads and takes with `entry`, whose first closure is
the barrier: wait until a call is pending, or until the panel announces
shutdown.

This is where the hand-written version goes wrong. With a `Mutex` and a
`Condvar` you must:

- re-check the condition in a `while` loop, because wakeups can be spurious;
- call `notify` after every button press, and after setting the shutdown
  flag. Forget the second, and a car that is waiting at the end never wakes
  and never exits;
- check the condition and take the call under the same lock, so another
  consumer cannot take the call between the check and the take.

Here the panel never mentions waking, the barrier is re-checked after every
procedure, and the barrier and the body run under one lock hold. If you
added a second car thread, two cars could not take the same call: the body
clears the flag before releasing the lock.

Two details are worth reading closely.

- The barrier includes `c.shutting_down`, so the car wakes for shutdown and
  not only for work. If it only waited for pending calls it would sleep
  forever once the panel finished.
- The body returns `Option<Floor>`. When the car wakes only because of
  shutdown there is no pending call, `find` returns `None` and `?` makes the
  body return `None`, which `let Some(target) = next else { break }` turns
  into leaving the loop. The car drains every pending call before
  it stops: the barrier is true for as long as there is a call, so
  `shutting_down` takes effect only when the queue is empty.

The shutdown is a flag in the state, not a thread kill, so the car always
finishes the ride it started and `panel.join().unwrap()` always returns.

## Bugs and the feature that stops each

| Bug in a plain version | What stops it here |
|------------------------|--------------------|
| Floor 11, or -3, reaches the car | `Floor` is `RangedI8<-2, 10>`: `new` rejects it, `lit` fails to compile |
| Pending-call array indexed with the wrong offset | `DArray<Floor, bool, 13>` takes a `Floor` as its index |
| Same floor served twice, or in an arbitrary order | one flag per floor, scanned in floor order |
| Energy drifts: 0.1 + 0.2 style errors in billing | `Decimal<9, 3>` holds exact thousandths |
| Trip counter overflow differs between debug and release | `ModU8<256>` wraps by definition |
| Register fields overlap or overflow | `#[layout(u16)]` and `#[bits(..)]`, checked when compiling |
| A direction value of 3 decoded as a direction | `from_bits` returns an error naming the field |
| Car moves with the door open | `#[pre]` on `ride_to` and the `#[invariant]` on `Car` |
| Car ends at the wrong floor, or energy goes down | `#[post]` on `ride_to` |
| Lost wakeup: the car sleeps through shutdown | `Protected::entry` re-checks its barrier after every change |
| Spurious wakeup takes a call that is not there | the barrier is tested before the body, under one lock |

## What this example does not use

The elevator leaves out several features that a real controller might use,
and each fits a natural extension.

- **Distinct types** ([Distinct types](distinct.md)). Kilowatt-hours here
  are a plain `Decimal<9, 3>`. If the program also tracked kilowatts or
  cost, giving each its own distinct type would make adding energy to power
  a compile error.
- **Subtypes with predicates** ([Subtypes](subtypes.md)). A `Floor`
  restricted to the floors a particular car serves could be a subtype of the
  full range.
- **Rendezvous** ([Task entries and rendezvous](rendezvous.md)). The panel
  and the car share a protected object, because the panel only records a
  press. If the car were a task that decides when to listen, each button
  would be an entry call, and the car would accept calls with a guard
  such as "only when the door is closed".
- **Periodic tasks** ([Periodic tasks](periodic.md)). A simulation of
  movement that advances every 100 ms would use `Periodic`, so a slow update
  does not make the car's clock drift.

## Try it

Edit `examples/elevator.rs` and break it on purpose. Each change below is
caught by a different feature, and it is a good way to see where.

- Press a floor the building does not have: change a `7` to `11` in the
  panel's list. The panel thread stops at `expect`.
- Delete `car.close_door();` from the loop. The next `ride_to` fails its
  precondition, naming `never move with the door open`.
- Change `#[bits(6)]` on `door_open` to `#[bits(5)]`. The macro rejects
  the layout with `fields `direction` and `door_open` overlap`.
- Remove `c.shutting_down ||` from the barrier. After the last call the car
  waits forever and the program hangs in the car's `entry`. A barrier removes
  the missed-notification bug, but it cannot fix a wrong condition.
