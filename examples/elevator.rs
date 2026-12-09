//! An elevator controller using every part of adars:
//!
//! - `Floor` is a ranged type, and pending calls are an array indexed by floor.
//! - The car's state machine has contracts and a type invariant.
//! - Callers and the car share a protected object; the car blocks on an
//!   entry until a call is pending.
//! - The car publishes a status register with a checked bit layout.
//! - Energy is counted in exact decimal kWh, and a modular trip counter
//!   wraps around.
//!
//! Run with `cargo run --example elevator`.

use std::sync::Arc;
use std::thread;

use adars::{
    BitField, DArray, Decimal, Discrete, ModU8, Protected, RangedI8, invariant, layout, post, pre,
};

type Floor = RangedI8<-2, 10>; // two basement levels, ground, ten floors
const FLOORS: usize = 13;

type Kwh = Decimal<9, 3>;
const KWH_PER_FLOOR: Kwh = Kwh::lit("0.045");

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

struct Car {
    floor: Floor,
    direction: Direction,
    door_open: bool,
    trips: ModU8<256>,
    energy: Kwh,
}

#[invariant(!(self.door_open && self.direction != Direction::Idle))]
impl Car {
    pub fn new() -> Self {
        Car {
            floor: Floor::lit::<0>(),
            direction: Direction::Idle,
            door_open: false,
            trips: ModU8::ZERO,
            energy: Kwh::ZERO,
        }
    }

    /// Ride to `target` with the door closed.
    #[pre(!self.door_open, "never move with the door open")]
    #[post(self.floor == target)]
    #[post(self.energy >= old(self.energy))]
    pub fn ride_to(&mut self, target: Floor) {
        let floors = (target - self.floor).unsigned_abs() as i64;
        self.direction = match target.cmp(&self.floor) {
            std::cmp::Ordering::Greater => Direction::Up,
            std::cmp::Ordering::Less => Direction::Down,
            std::cmp::Ordering::Equal => Direction::Idle,
        };
        println!(
            "  moving {:?} {floors} floor(s) to {target}",
            self.direction
        );
        self.floor = target;
        self.energy += KWH_PER_FLOOR * floors;
        self.trips += 1;
        self.direction = Direction::Idle;
    }

    #[post(self.door_open)]
    pub fn open_door(&mut self) {
        self.door_open = true;
    }

    #[post(!self.door_open)]
    pub fn close_door(&mut self) {
        self.door_open = false;
    }

    pub fn status(&self) -> StatusRegister {
        StatusRegister {
            floor_code: adars::RangedU8::new(self.floor.index() as u8).unwrap(),
            direction: self.direction,
            door_open: self.door_open,
            trips: self.trips,
        }
    }
}

/// What callers and the car share.
struct Calls {
    pending: DArray<Floor, bool, FLOORS>,
    shutting_down: bool,
}

fn main() {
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

    let mut car = Car::new();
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

        car.ride_to(target);
        car.open_door();
        let reg = car.status();
        let raw = reg.to_bits();
        assert_eq!(StatusRegister::from_bits(raw), Ok(reg));
        println!(
            "at floor {target:>3}  door open  status={raw:#06x}  trips={}  energy={} kWh",
            car.trips, car.energy
        );
        car.close_door();
    }
    panel.join().unwrap();

    println!(
        "served every call; floors visited: {}",
        Floor::range().len()
    );
    println!("total energy: {} kWh", car.energy);

    // An invalid register from the bus is rejected, not trusted.
    let corrupt = 0b0000_0000_0011_1111; // floor code 15 and direction 3
    println!(
        "corrupt register: {:?}",
        StatusRegister::from_bits(corrupt).unwrap_err().to_string()
    );
}
