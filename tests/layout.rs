// Binary literals are grouped by field, not by nibble.
#![allow(clippy::unusual_byte_groupings)]

use adars::{BitField, LayoutError, ModU8, RangedI8, RangedU8, layout};

/// Ada: `for Mode use (Idle => 0, Run => 1, Sleep => 4);`
#[derive(Clone, Copy, Debug, PartialEq, BitField)]
#[repr(u8)]
enum Mode {
    Idle = 0,
    Run = 1,
    Sleep = 4,
}

#[derive(Clone, Copy, Debug, PartialEq, BitField)]
enum Plain {
    A,
    B,
    C,
}

#[layout(u16)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Status {
    #[bits(0..=2)]
    mode: Mode,
    #[bits(3)]
    ready: bool,
    #[bits(4..8)]
    prio: RangedU8<1, 9>,
    #[bits(8..=11)]
    offset: RangedI8<-8, 7>,
    #[bits(12..=15)]
    seq: ModU8<16>,
}

#[test]
fn field_widths() {
    assert_eq!(Mode::BITS, 3);
    assert_eq!(Plain::BITS, 2);
    assert_eq!(<RangedU8<1, 9>>::BITS, 4);
    assert_eq!(<RangedI8<-8, 7>>::BITS, 4);
    assert_eq!(<RangedI8<-1, 0>>::BITS, 1);
    assert_eq!(<RangedI8<0, 3>>::BITS, 2);
    assert_eq!(<ModU8<16>>::BITS, 4);
    assert_eq!(<ModU8<256>>::BITS, 8);
    assert_eq!(i8::BITS, 8);
}

#[test]
fn round_trip() {
    let s = Status {
        mode: Mode::Sleep,
        ready: true,
        prio: RangedU8::lit::<9>(),
        offset: RangedI8::lit::<-3>(),
        seq: ModU8::lit::<0xA>(),
    };
    let raw = s.to_bits();
    //            seq   offset prio  r mode
    assert_eq!(raw, 0b1010_1101_1001_1_100);
    assert_eq!(Status::from_bits(raw).unwrap(), s);
    assert_eq!(s.to_be_bytes(), [0b1010_1101, 0b1001_1100]);
    assert_eq!(Status::from_le_bytes(s.to_le_bytes()).unwrap(), s);
}

#[test]
fn invalid_bits_are_rejected() {
    // mode code 2 has no variant
    assert_eq!(
        Status::from_bits(0b0000_0000_0001_0_010),
        Err(LayoutError {
            record: "Status",
            field: "mode",
            raw: 2
        })
    );
    // prio 0 is outside 1..=9
    let e = Status::from_bits(0).unwrap_err();
    assert_eq!((e.field, e.raw), ("prio", 0));
    assert_eq!(
        e.to_string(),
        "invalid bits 0x0 for field `prio` of `Status`"
    );
    // prio 12 is outside 1..=9
    assert_eq!(Status::from_bits(0b1100_0000).unwrap_err().field, "prio");
}

#[test]
fn signed_and_primitive_fields() {
    assert_eq!(i8::from_raw(0xFF), Some(-1));
    assert_eq!((-1i8).to_raw(), 0xFF);
    assert_eq!(i8::from_raw(0x100), None);
    assert_eq!(<RangedI8<-8, 7>>::from_raw(0b1000).unwrap(), -8);
    assert_eq!(u8::from_raw(256), None);
    assert_eq!(bool::from_raw(2), None);
}

#[layout(u32)]
#[derive(Debug, PartialEq)]
struct Wide {
    #[bits(0..=7)]
    a: u8,
    #[bits(16..=31)]
    b: u16,
}

#[test]
fn gaps_are_ignored() {
    let w = Wide::from_bits(0xBEEF_FF12).unwrap();
    assert_eq!(w, Wide { a: 0x12, b: 0xBEEF });
    assert_eq!(w.to_bits(), 0xBEEF_0012);
}
