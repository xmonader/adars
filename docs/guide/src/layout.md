# Representation clauses

Hardware registers, network headers and file formats pack several small
values into one word. This chapter covers `#[layout(uN)]`, which declares
where each field of a struct lives in that word, and the `BitField` trait
that decides which types can be stored there. Decoding checks every field,
so a bit pattern that means nothing never turns into a value.

## The problem: shifts and masks that accept anything

A status byte holds a mode in bits 0 to 2, a ready flag in bit 3 and a
priority from 1 to 9 in bits 4 to 7. The usual Rust decoder looks like
this, and it compiles and runs:

```rust
#[derive(Debug, PartialEq)]
enum Mode { Idle, Run, Sleep }

#[derive(Debug, PartialEq)]
struct Status { mode: Mode, ready: bool, prio: u8 }

fn decode(raw: u8) -> Status {
    Status {
        mode: match raw & 0b111 {
            1 => Mode::Run,
            4 => Mode::Sleep,
            _ => Mode::Idle,               // 0, but also 2, 3, 5, 6, 7
        },
        ready: raw & 0b1000 != 0,
        prio: raw >> 4,                    // 0 and 10..=15 are not priorities
    }
}

fn encode(s: &Status) -> u8 {
    let mode = match s.mode { Mode::Idle => 0, Mode::Run => 1, Mode::Sleep => 4 };
    mode | (s.ready as u8) << 3 | s.prio << 4
}

// A device that sends mode code 2 and priority 0 is simply misread.
let s = decode(0b0000_0_010);
assert_eq!(s, Status { mode: Mode::Idle, ready: false, prio: 0 });

// And a priority of 20 does not fit its field: it is silently truncated,
// so the value that was sent is not the value that comes back.
let sent = Status { mode: Mode::Run, ready: false, prio: 20 };
let back = decode(encode(&sent));
assert_ne!(back, sent);
assert_eq!(back.prio, 4);
```

There are four separate faults here. The `_ => Mode::Idle` arm turns a
corrupt mode into a valid-looking one. Nothing says that `prio` is 1 to 9,
so 0 and 15 pass. Encoding does not check that a value fits, so it spills
into the neighbouring field or gets shifted out (here `20 << 4` loses the
top bit). And the positions `0b111`, `0b1000` and `4` are repeated by hand
in two functions, so a change to one is a silent mismatch with the other.

## The Ada idea

Ada separates what a type *is* from how it is stored. You declare a
record type with typed fields, then a *representation clause* gives each
field a position: `Mode at 0 range 0 .. 2;` means the field `Mode` occupies
bits 0 to 2 of the first storage unit. Enumeration types can have a
representation clause too, which assigns each literal an integer code:
`for Mode use (Idle => 0, Run => 1, Sleep => 4);`.

When the program reads such a record from a device or a file, Ada has the
attribute `X'Valid`, which says whether the bits currently in `X` are a
legal value of its type. A value outside the declared range, or an
enumeration code with no literal, makes `'Valid` false, and you can reject
it before using it.

`adars` keeps both halves. The logical type is a plain Rust struct with
real field types. `#[layout(u8)]` and one `#[bits(..)]` per field attach the
clause, and the generated `from_bits` is the validity check for every field.

## Basics

```rust
use adars::{layout, BitField, RangedU8};

// An enumeration representation clause: the codes are the discriminants.
#[derive(Clone, Copy, Debug, PartialEq, BitField)]
enum Mode { Idle = 0, Run = 1, Sleep = 4 }

#[layout(u8)]
#[derive(Debug, PartialEq)]
struct Status {
    #[bits(0..=2)] mode: Mode,
    #[bits(3)]     ready: bool,
    #[bits(4..=7)] prio: RangedU8<1, 9>,
}

let s = Status { mode: Mode::Sleep, ready: true, prio: RangedU8::lit::<9>() };
assert_eq!(s.to_bits(), 0b1001_1_100);
assert_eq!(Status::from_bits(0b1001_1_100), Ok(s));

// The faults of the hand-written decoder are now errors:
assert!(Status::from_bits(0b0001_0_010).is_err()); // mode code 2
assert!(Status::from_bits(0b0000_0_001).is_err()); // prio 0
assert!(Status::from_bits(0b1111_0_001).is_err()); // prio 15
```

`prio: RangedU8<1, 9>` states the legal range once, in the field's type.
It cannot hold 20, so encoding cannot overflow: the problem is moved to
where you build the value, and `RangedU8::new(20)` is an `Err` there.
Chapter [ranged](ranged.md) covers those types.

Bits are numbered from the least significant: bit 0 is the lowest. This is
Ada's `Low_Order_First` numbering. `#[bits(0..=2)]` is the low three bits.

## Declaring a layout

`#[layout(u8)]` goes on a struct with named fields. The argument is the
storage word, one of `u8`, `u16`, `u32` or `u64`. Every field needs a
`#[bits(..)]` attribute, in one of three forms:

| Attribute | Bits occupied |
|-----------|---------------|
| `#[bits(3)]` | bit 3 only |
| `#[bits(4..=7)]` | bits 4, 5, 6, 7 (inclusive) |
| `#[bits(4..8)]` | bits 4, 5, 6, 7 (exclusive end, like Rust ranges) |

Numbers must be plain integer literals. Fields may be listed in any order,
and the declared order is also the order they are decoded, so a decoding
error always names the first bad field in the struct. Visibility, doc
comments and other attributes on the fields are kept. The macro removes
only `#[bits]`.

```rust
use adars::layout;

#[layout(u16)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Header {
    /// High byte first in the declaration, low bits in the word.
    #[bits(8..=15)] pub kind: u8,
    #[bits(0..=3)]  pub flags: adars::RangedU8<0, 15>,
    #[bits(4..8)]   pub class: adars::RangedU8<0, 15>,
}

let h = Header::from_bits(0x2A35).unwrap();
assert_eq!(h.kind, 0x2A);
assert_eq!(h.class.get(), 3);
assert_eq!(h.flags.get(), 5);
```

Gaps between fields are allowed. They are *reserved* bits: `to_bits` writes
zero there and `from_bits` ignores whatever is there:

```rust
use adars::layout;

#[layout(u32)]
#[derive(Debug, PartialEq)]
struct Wide {
    #[bits(0..=7)]   a: u8,
    #[bits(16..=31)] b: u16,
}

let w = Wide::from_bits(0xBEEF_FF12).unwrap();   // 0xFF in the gap
assert_eq!(w, Wide { a: 0x12, b: 0xBEEF });
assert_eq!(w.to_bits(), 0xBEEF_0012);            // gap is now zero
```

### What the macro generates

Besides the struct itself (with the `#[bits]` attributes removed), you get
an `impl` with five public functions. For `#[layout(u16)]` the storage
word `W` is `u16` and the byte array has 2 elements:

```text
fn to_bits(&self) -> W
fn from_bits(raw: W) -> Result<Self, LayoutError>
fn to_le_bytes(&self) -> [u8; N]
fn to_be_bytes(&self) -> [u8; N]
fn from_le_bytes(bytes: [u8; N]) -> Result<Self, LayoutError>
fn from_be_bytes(bytes: [u8; N]) -> Result<Self, LayoutError>
```

The generated `impl` also carries a documentation table of fields and their
bits, so `cargo doc` shows the register map next to the type.
The struct implements nothing by itself: add `#[derive(..)]` for `Debug`,
`PartialEq`, `Clone` and so on. Put the `#[layout]` attribute above the
derives, as in the examples.

### Byte order

`to_bits` and `from_bits` work on the integer value, so they are the same
on every machine. The byte functions turn it into the wire format. Use
`le` when the device or format is little endian and `be` for network order:

```rust
use adars::layout;

#[layout(u16)]
#[derive(Debug, PartialEq)]
struct Pair {
    #[bits(0..=7)]  lo: u8,
    #[bits(8..=15)] hi: u8,
}

let p = Pair { lo: 0x34, hi: 0x12 };
assert_eq!(p.to_bits(), 0x1234);
assert_eq!(p.to_le_bytes(), [0x34, 0x12]);
assert_eq!(p.to_be_bytes(), [0x12, 0x34]);
assert_eq!(Pair::from_be_bytes([0x12, 0x34]), Ok(Pair { lo: 0x34, hi: 0x12 }));
assert_eq!(Pair::from_le_bytes([0x12, 0x34]).unwrap().lo, 0x12);
```

For a `u8` layout the byte array has one element and both orders agree.

## What can be a field: the `BitField` trait

A field type must implement `BitField`:

```text
pub trait BitField: Copy + Sized {
    const BITS: u32;                       // bits needed for every value
    fn to_raw(self) -> u64;                // right-aligned bits
    fn from_raw(raw: u64) -> Option<Self>; // None if the bits are no value
}
```

`BITS` is how many bits the type needs. `to_raw` gives the value's bits,
right-aligned and using at most `BITS`. `from_raw` is the validity check:
`None` means "these bits are not a value of this type".

| Type | `BITS` | Encoding | `from_raw` fails when |
|------|--------|----------|-----------------------|
| `bool` | 1 | 0 or 1 | never for 1 bit |
| `u8`, `u16`, `u32`, `u64` | width | the number | never at full width |
| `i8`, `i16`, `i32`, `i64` | width | two's complement | never at full width |
| `RangedU8<MIN, MAX>` etc., `MIN >= 0` | `bits_for(MAX)` | the value itself | value outside `MIN..=MAX` |
| `RangedI8<MIN, MAX>` etc., `MIN < 0` | `bits_for_range(MIN, MAX)` | two's complement | value outside `MIN..=MAX` |
| `ModU8<M>` etc. | `bits_for(M - 1)` | the value | value `>= M` |
| enum with `#[derive(BitField)]` | `bits_for(max code)` | the discriminant | no variant has that code |

Ranged unsigned types store the value, not its offset from `MIN`. A
`RangedU8<100, 103>` still takes 7 bits, because 103 needs 7. If you want
the small width, make the range start at zero and add the offset
yourself, or write your own `BitField`.

### The size helpers

`bits_for(max)` is the number of bits needed for the unsigned values
`0..=max`. `bits_for_range(min, max)` is the number needed for `min..=max`:
unsigned when `min >= 0`, otherwise two's complement. Both are `const fn`,
in `adars::layout`, and handy for your own asserts:

```rust
use adars::layout::{bits_for, bits_for_range};
use adars::{BitField, ModU8, RangedI8, RangedU8};

assert_eq!(bits_for(0), 0);
assert_eq!(bits_for(1), 1);
assert_eq!(bits_for(255), 8);
assert_eq!(bits_for(256), 9);

assert_eq!(bits_for_range(0, 3), 2);
assert_eq!(bits_for_range(-1, 0), 1);
assert_eq!(bits_for_range(-8, 7), 4);
assert_eq!(bits_for_range(-128, 127), 8);

assert_eq!(<RangedU8<1, 9>>::BITS, 4);
assert_eq!(<RangedI8<-8, 7>>::BITS, 4);
assert_eq!(<ModU8<16>>::BITS, 4);
assert_eq!(<ModU8<256>>::BITS, 8);

const STATUS_BITS: u32 = bits_for(9) + 1 + 3;
assert_eq!(STATUS_BITS, 8);
```

### Signed fields

Signed primitives use their full width, so an `i8` field must be 8 bits
wide. For a narrower signed field use a signed ranged type: `RangedI8<-8, 7>`
is exactly 4 bits of two's complement.

```rust
use adars::{layout, BitField, RangedI8};

#[layout(u16)]
#[derive(Debug, PartialEq)]
struct Sample {
    #[bits(0..=7)]   full: i8,                // 8 bits: all of i8
    #[bits(8..=11)]  small: RangedI8<-8, 7>,  // 4 bits
    #[bits(12..=15)] delta: RangedI8<-3, 3>,  // 3 bits needed, 4 given
}

let s = Sample {
    full: -2,
    small: RangedI8::lit::<-3>(),
    delta: RangedI8::lit::<-1>(),
};
let raw = s.to_bits();
assert_eq!(raw & 0xFF, 0xFE);          // -2 as 8 bits
assert_eq!((raw >> 8) & 0xF, 0b1101);  // -3 as 4 bits
assert_eq!(Sample::from_bits(raw), Ok(s));

// A delta field of 0b0100 decodes as -4 in its 3 significant bits, which
// is outside -3..=3.
let bad = Sample::from_bits(0b0100_0000_0000_0000);
assert_eq!(bad.unwrap_err().field, "delta");

// Primitive conversions, outside any layout:
assert_eq!(i8::from_raw(0xFF), Some(-1));
assert_eq!((-1i8).to_raw(), 0xFF);
assert_eq!(i8::from_raw(0x100), None);
```

A field that is wider than its type needs is fine: `delta` gets 4 bits but
needs 3. On decoding, the extra bit must be zero: a raw value
that needs more than `BITS` bits makes `from_raw` return `None`.

### Enums with codes: `#[derive(BitField)]`

The derive turns a fieldless enum into a field type whose codes are its
discriminants. This is the enumeration representation clause. Unlike
`Discrete`, explicit discriminants are exactly what it is for:

```rust
use adars::BitField;

#[derive(Clone, Copy, Debug, PartialEq, BitField)]
enum Mode { Idle = 0, Run = 1, Sleep = 4 }

assert_eq!(Mode::BITS, 3);                 // largest code is 4: 3 bits
assert_eq!(Mode::Sleep.to_raw(), 4);
assert_eq!(Mode::from_raw(1), Some(Mode::Run));
assert_eq!(Mode::from_raw(2), None);       // a gap: no such mode

// Without explicit codes the discriminants count from zero.
#[derive(Clone, Copy, Debug, PartialEq, BitField)]
enum Plain { A, B, C }
assert_eq!(Plain::BITS, 2);
assert_eq!(Plain::from_raw(3), None);
```

The enum must be `Copy`, non-generic and fieldless. The width is what the
largest discriminant needs, so `Sleep = 4` makes it 3 bits and the field
must be at least that wide. Negative codes are stored in two's complement,
in as few bits as the codes need: `Down = -2, Level = 0, Up = 1` is a 2-bit
field, with `Down` as `0b10`.

### Your own `BitField`

Implement the trait for any `Copy` type. Say a temperature is stored with
an offset of 40, so that 0 means -40 degrees:

```rust
use adars::{layout, BitField};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Celsius(i16);                       // valid: -40..=87

impl BitField for Celsius {
    const BITS: u32 = 7;
    fn to_raw(self) -> u64 {
        (self.0 + 40) as u64
    }
    fn from_raw(raw: u64) -> Option<Self> {
        (raw <= 127).then(|| Celsius(raw as i16 - 40))
    }
}

#[layout(u8)]
#[derive(Debug, PartialEq)]
struct Reading {
    #[bits(0..=6)] temp: Celsius,
    #[bits(7)]     alarm: bool,
}

let r = Reading { temp: Celsius(25), alarm: true };
assert_eq!(r.to_bits(), 0b1_1000001);      // 25 + 40 = 65 = 0b1000001
assert_eq!(Reading::from_bits(r.to_bits()), Ok(r));
assert_eq!(Reading::from_bits(0).unwrap().temp, Celsius(-40));
```

Keep `to_raw` within `BITS` bits. The generated encoder masks the value to
the field's width, so excess high bits are dropped, not detected. The
`BITS <= field width` check is made while compiling.

## Reading and writing a register

Decoding returns `Result<Self, LayoutError>`. `LayoutError` is `Copy` and has
three public fields: `record` (the struct's name), `field` (the first field
whose bits were invalid) and `raw` (that field's raw bits). It implements
`Display` and `std::error::Error`:

```rust
use adars::{layout, BitField, LayoutError, RangedU8};

#[derive(Clone, Copy, Debug, PartialEq, BitField)]
enum Mode { Idle = 0, Run = 1, Sleep = 4 }

#[layout(u8)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Status {
    #[bits(0..=2)] mode: Mode,
    #[bits(3)]     ready: bool,
    #[bits(4..=7)] prio: RangedU8<1, 9>,
}

let e = Status::from_bits(0b0001_0_010).unwrap_err();
assert_eq!(e, LayoutError { record: "Status", field: "mode", raw: 2 });
assert_eq!(e.to_string(), "invalid bits 0x2 for field `mode` of `Status`");

// It is an Error, so `?` works with Box<dyn Error>.
fn read(raw: u8) -> Result<Status, Box<dyn std::error::Error>> {
    Ok(Status::from_bits(raw)?)
}
assert!(read(0b0001_0_001).is_ok());
assert!(read(0).is_err());
```

A read-modify-write cycle decodes, edits typed fields, and encodes. Edits
go through types, so you cannot write an out-of-range value:

```rust
use adars::{layout, BitField, RangedU8};

#[derive(Clone, Copy, Debug, PartialEq, BitField)]
enum Mode { Idle = 0, Run = 1, Sleep = 4 }

#[layout(u8)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Status {
    #[bits(0..=2)] mode: Mode,
    #[bits(3)]     ready: bool,
    #[bits(4..=7)] prio: RangedU8<1, 9>,
}

let mut reg: u8 = 0b0011_0_001;           // Run, prio 3
let mut s = Status::from_bits(reg).unwrap();
s.ready = true;
s.prio = RangedU8::new(7).unwrap();       // RangedU8::new(12) would be Err
reg = s.to_bits();
assert_eq!(reg, 0b0111_1_001);
```

If the register has bits outside every field, `to_bits` clears them. When
a hardware register has reserved bits you must preserve, merge:
`(old & !FIELDS_MASK) | s.to_bits()`, with the mask you computed from your
layout.

## What is checked when

### While compiling

- **Fields must fit the word.** A field whose last bit is outside the
  storage word is rejected.
- **Fields must not overlap.** Two fields sharing any bit are rejected,
  naming both.
- **Every field needs a position, in a supported form, and a range that
  is not reversed.**
- **The type must fit its bits.** `<T as BitField>::BITS` must be at most
  the field's width. This is a constant assertion that fails the build.
- **The storage word must be `u8`, `u16`, `u32` or `u64`.**
- **A field type must be `BitField`.** `usize`, `char` and `String`, for
  example, are not; a `RangedUsize` is, because its width comes from its
  range rather than the platform.

Real messages:

```rust,compile_fail
#[adars::layout(u8)]
struct S { #[bits(0..=3)] a: u8, #[bits(3..=4)] b: bool }
```

```text
error: fields `a` and `b` overlap
```

```rust,compile_fail
#[adars::layout(u8)]
struct S { #[bits(7..=8)] a: bool }
```

```text
error: field `a`: bits 7..=8 do not fit in u8
```

```rust,compile_fail
#[adars::layout(u16)]
struct S { #[bits(0..=6)] a: u8 }
```

```text
error[E0080]: evaluation panicked: layout of `S`: field `a` needs more than its 7 bits
```

```rust,compile_fail
#[adars::layout(u8)]
struct S { a: bool }
```

```text
error: field `a` needs a #[bits(..)] position
```

```rust,compile_fail
#[adars::layout(u8)]
struct S { #[bits(5..=2)] a: bool }
```

```text
error: field `a`: bit range is reversed
```

```rust,compile_fail
#[adars::layout(u8)]
struct S { #[bits(0..2)] a: usize }
```

```text
error[E0277]: the trait bound `usize: BitField` is not satisfied
```

An `i8` or `u8` field in fewer than 8 bits fails the width check, which is
why the narrower types are ranged ones:

```rust,compile_fail
#[adars::layout(u8)]
struct S { #[bits(0..2)] a: i8 }
```

```text
error[E0080]: evaluation panicked: layout of `S`: field `a` needs more than its 2 bits
```

### While running

- `from_bits` and the `from_*_bytes` functions return
  `Err(LayoutError)` for the first invalid field. They never panic.
- `to_bits` and the `to_*_bytes` functions cannot fail. Each value was
  valid when it was built, and its bits are masked to the field width.
- Bits not belonging to any field are ignored on decode and written as zero.
- Ranged and modular fields are checked by `from_raw`, so the struct you
  get back always holds in-range values.

### Never

There is no `unsafe` and no allocation. No transmute is used and the struct
does not need `#[repr]` attributes. The struct is an ordinary Rust struct:
its in-memory layout is Rust's own, not the packed layout. The packed form
exists only as the integer that `to_bits` returns. Encoding and decoding
are shifts and masks, one per field, with the width and position as
constants, so the optimiser can fold them.

## Patterns

### A network header decoded safely

The first 32-bit word of an IPv4 header holds the version, header length
(in 32-bit words), DSCP, ECN and total length. On the wire it is big
endian, so the version is in the top bits of the first byte. In integer
terms that is the high bits of the word, which is what `#[bits]` numbers:

```rust
use adars::{layout, RangedU8};

#[layout(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ipv4Word0 {
    #[bits(28..=31)] version: RangedU8<4, 4>,   // only IPv4 is accepted
    #[bits(24..=27)] ihl: RangedU8<5, 15>,      // at least 5 words
    #[bits(18..=23)] dscp: RangedU8<0, 63>,
    #[bits(16..=17)] ecn: RangedU8<0, 3>,
    #[bits(0..=15)]  total_length: u16,
}

let wire = [0x45, 0x00, 0x00, 0x28];
let h = Ipv4Word0::from_be_bytes(wire).unwrap();
assert_eq!(h.version.get(), 4);
assert_eq!(h.ihl.get(), 5);
assert_eq!(h.total_length, 40);
assert_eq!(h.to_be_bytes(), wire);          // round trip

// IPv6 in the same slot, or a header length of 3, is rejected before any
// code looks at the other fields.
let v6 = Ipv4Word0::from_be_bytes([0x60, 0, 0, 0x28]).unwrap_err();
assert_eq!((v6.field, v6.raw), ("version", 6));
let short = Ipv4Word0::from_be_bytes([0x43, 0, 0, 0x28]).unwrap_err();
assert_eq!((short.field, short.raw), ("ihl", 3));
```

Because the field types carry the rules, a caller that has an
`Ipv4Word0` knows `ihl >= 5` and `version == 4` without checking again.
This is a first word only: the rest of the header is more fields in
further layouts. Chain several, one per word, and decode them in order.

### A device status register with two views

A single register read yields a bit pattern; parse it into a struct and
write commands back in the same type. Errors report which field misbehaved,
which is the information a driver wants in its log:

```rust
use adars::{layout, BitField, ModU8, RangedI8, RangedU8};

#[derive(Clone, Copy, Debug, PartialEq, BitField)]
enum Direction { Idle = 0, Up = 1, Down = 2 }

#[layout(u16)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct StatusRegister {
    #[bits(0..=3)]   floor: RangedU8<0, 12>,
    #[bits(4..=5)]   direction: Direction,
    #[bits(6)]       door_open: bool,
    #[bits(8..=15)]  trips: ModU8<256>,
}

#[derive(Debug)]
enum Fault {
    BadRegister(adars::LayoutError),
    DoorOpenWhileMoving,
}

fn poll(read_reg: impl Fn() -> [u8; 2]) -> Result<StatusRegister, Fault> {
    let reg = StatusRegister::from_le_bytes(read_reg()).map_err(Fault::BadRegister)?;
    if reg.door_open && reg.direction != Direction::Idle {
        return Err(Fault::DoorOpenWhileMoving);
    }
    Ok(reg)
}

// Trips 7, door closed, going up, floor 5.
let ok = poll(|| 0x0715u16.to_le_bytes()).unwrap();
assert_eq!(ok.floor.get(), 5);
assert_eq!(ok.direction, Direction::Up);
assert_eq!(ok.trips.get(), 7);

// Direction code 3 does not exist.
match poll(|| 0x0735u16.to_le_bytes()) {
    Err(Fault::BadRegister(e)) => assert_eq!((e.field, e.raw), ("direction", 3)),
    other => panic!("{other:?}"),
}
// Floor 14 is above the top floor.
assert!(matches!(poll(|| 0x070Eu16.to_le_bytes()), Err(Fault::BadRegister(_))));
// Valid bits, impossible state.
assert!(matches!(poll(|| 0x0755u16.to_le_bytes()), Err(Fault::DoorOpenWhileMoving)));
```

The `elevator` example in the repository (`examples/elevator.rs`) uses the
same shape for the car's status register, together with contracts.

### A command byte with a 3-bit field and a reserved gap

When a spec marks bits as reserved, leave them out of the layout. The gap
reads as ignored and writes as zero:

```rust
use adars::{layout, BitField};

#[derive(Clone, Copy, Debug, PartialEq, BitField)]
enum Op { Read = 1, Write = 2, Erase = 5 }

#[layout(u8)]
#[derive(Debug, PartialEq)]
struct Command {
    #[bits(0..=2)] op: Op,
    // bits 3 and 4 reserved
    #[bits(5)]     verify: bool,
    #[bits(6..=7)] bank: adars::RangedU8<0, 2>,
}

let c = Command::from_bits(0b10_1_11_101).unwrap();   // reserved bits set
assert_eq!(c.op, Op::Erase);
assert_eq!(c.to_bits(), 0b10_1_00_101);               // written back as zero
assert!(Command::from_bits(0b11_0_00_001).is_err());  // bank 3 is not valid
```

## Pitfalls and limits

- **Not a packed in-memory type.** The struct's fields have their normal
  sizes. `#[layout]` is a codec between that struct and an integer, not a
  way to make the struct small. Store the `to_bits()` result when memory
  matters.
- **At most 64 bits, one word.** The storage is a single `u8`, `u16`, `u32` or
  `u64`. There are no fields that cross word boundaries and no `u128`.
  Wider formats need one layout per word.
- **No nesting.** A `#[layout]` struct is not itself a `BitField`, so it
  cannot be a field of another one. Flatten the fields into one struct.
- **Fields are named, the struct is not generic.** Tuple structs, unit
  structs and generics are rejected with an error.
- **`#[bits]` takes literals.** `#[bits(OFFSET..=OFFSET + 3)]` or a `const`
  is a compile error, not a computed position.
- **`usize`, `isize`, `char`, `f32` and `f64` are not `BitField`.** Use
  a fixed-width integer, a ranged type, or write your own impl.
- **Full widths for plain integers.** A `u8` field needs at least 8 bits.
  Narrow numeric fields use `RangedU8`, `ModU8` or a signed ranged type.
- **Round trip drops reserved bits.** `from_bits` followed by `to_bits`
  is the identity only if the bits outside the fields were zero.
- **Decode stops at the first bad field.** You see one `LayoutError`, not
  a list of all problems.
- **Own `BitField` impls are trusted.** The `BITS` assertion catches a
  field that is too narrow for `BITS`, but not a `to_raw` that returns more
  bits than `BITS`; the encoder masks those off silently.

## Compared with other crates

These crates cover overlapping ground. The notes are general; check each
crate's documentation for the current feature set.

| Crate | Approach | How it differs from `#[layout]` |
|-------|----------|----------------------------------|
| `modular-bitfield` | `#[bitfield]` turns a struct into packed storage (a byte array) with generated getters and setters, `B1`..`B128` integer types and enum specifiers. | The struct is the packed storage and you use accessors. Here the struct is plain and decoding is one validating step. It supports much wider integers and packed storage, which `adars` does not. |
| `bitfield-struct` | An attribute macro over a primitive integer that generates getters, setters and builders for `#[bits(n)]` fields. | Close in spirit and in the `#[bits]` spelling. It works on the integer itself and is lighter. `adars` checks values against ranged and enum types on the way in. |
| `packed_struct` | Derive for packing a struct into bytes and back, with bit positions, byte order and enum support. | A more general serialiser, including multi-byte structs. `adars` is limited to one word. |
| `bitflags` | Sets of independent boolean flags in an integer. | A different shape: a set, not typed multi-bit fields. Use it when the bits really are an or-able set, and `#[layout]` when they are numbers and codes. |
| `deku` | Declarative reading and writing of binary data, including bit-level fields, from byte streams. | Handles whole formats, lengths and nested structures. `#[layout]` handles one register or word and puts its effort into validity. |

Reach for the others when you need packed storage, wider than 64 bits,
multi-word formats or stream parsing. Reach for `#[layout]` when the
hard part is that the bits you read can be wrong and you want that to be
an `Err` named after the field.

## Cheat sheet

| Ada | adars | Notes |
|-----|-------|-------|
| `for R use record F at 0 range 0 .. 2;` | `#[layout(u8)]` + `#[bits(0..=2)] f: T` | bit 0 is the least significant |
| a single-bit field | `#[bits(3)]` | `bool` or `RangedU8<0, 1>` |
| exclusive form | `#[bits(4..8)]` | same as `4..=7` |
| `for E use (A => 0, B => 4);` | `#[derive(BitField)] enum E { A = 0, B = 4 }` | width from the largest code |
| `X'Valid` | `T::from_bits(raw)` is `Ok` | checks every field |
| `X'Size` | `<T as BitField>::BITS` | per field type |
| the storage word | `u8`, `u16`, `u32`, `u64` | one word |
| encode / decode | `to_bits()` / `from_bits(raw)` | `Result<Self, LayoutError>` |
| `Bit_Order`, wire bytes | `to_le_bytes`, `to_be_bytes`, `from_le_bytes`, `from_be_bytes` | `[u8; width / 8]` |
| why a decode failed | `LayoutError { record, field, raw }` | first bad field |
| bits for a range | `bits_for(max)`, `bits_for_range(min, max)` | `const fn` in `adars::layout` |
| a custom field type | `impl BitField` | `BITS`, `to_raw`, `from_raw` |
